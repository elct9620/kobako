//! The guest's WASI context for one instance: an empty stdin and a
//! capture for each output, or a process's host pipes, the ambient
//! authority the instance's purpose grants, a preopen for each outermost
//! Mount an invocation was handed, and the preview2 resources it holds, with
//! the network its network Grants open.

use wasmtime_wasi::p1::WasiP1Ctx;
use wasmtime_wasi::WasiCtxBuilder;

use crate::ambient::{self, Clocks};
use crate::config::Config;
use crate::preview1::descriptors::{Descriptors, FileRef};
use crate::preview2;
use crate::preview2::io::{SharedFile, Stream};
use kobako_runtime::error::{InvokeError, Trap};
use kobako_runtime::snapshot::Capture;
use std::sync::Arc;

use kobako_runtime::cred::Cred;
use kobako_runtime::egress::EntryError;
use kobako_runtime::filesystem::{
    create_pipe_files, host_pipe_reader, host_pipe_writer, PipeInodeInfo,
};
use kobako_runtime::grant::Grant;
use kobako_runtime::net::{
    setup_net, sys_connect, ConnectionBudget, Exchange, HttpError, L7Proxy, LookupError,
    NameLookup, Nameserver, Namespace, OpenConnections, OutgoingRequest, ProtoOps,
};
use kobako_runtime::profile::Profile;
use kobako_runtime::security::{prepare_creds, restrict_self, WalkGuard};
use kobako_runtime::vfs::{File, OpenFiles};
use kobako_runtime::Errno;
use kobako_runtime::{ChildPipes, PROGRAM_NAME};
use std::net::SocketAddr;

/// A run of the guest as a process: its arguments, and the streams it
/// stands on.
pub(crate) struct Process {
    pub(crate) argv: Vec<String>,
    pub(crate) pipes: ChildPipes,
}

/// What an instance's standard streams and arguments start as.
enum Streams {
    /// Descriptor 0 reads these bytes, both outputs are captured, and no
    /// argument is given.
    Captured(Vec<u8>),
    Process(Process),
}

/// One instance's WASI context: who its calls are made for, each encoding's
/// table, the clocks its waits pass on, and the capture pipes stdout and
/// stderr write into, so the captures are read back from the same owner that
/// wired them.
pub(crate) struct Wasi {
    ctx: WasiP1Ctx,
    /// Who the guest's calls are made for, through either encoding, as a
    /// task holds its `cred`, and the isolation it runs under.
    cred: Arc<Cred>,
    /// What every call through a descriptor asks first, so a Policy judges
    /// the path it stands at.
    walk_guard: WalkGuard,
    descriptors: Descriptors,
    table: preview2::Table,
    /// The network namespace the Invocation's Grants make, as a task reaches
    /// its own through `nsproxy->net_ns`, where every socket, lookup, and
    /// request is made; none without an egress Grant.
    net_ns: Option<NetNs>,
    /// The connections the Invocation holds open, charged as a task's pids
    /// cgroup charges it, apart from its namespace.
    open_connections: Arc<OpenConnections>,
    /// The connections the Invocation may still make.
    connection_budget: Arc<ConnectionBudget>,
    clocks: Clocks,
    stdout: Arc<PipeInodeInfo>,
    stderr: Arc<PipeInodeInfo>,
}

impl Wasi {
    /// An invocation's context, granting the profile the Sandbox requested
    /// and presenting each of the invocation's outermost Mounts as a preopen,
    /// from descriptor 3 in order. An egress entry whose endpoints the ruleset
    /// refuses answers `InvokeError::Entry`, the Host App's argument, and a
    /// nested Mount Linux's `mount` would refuse answers `InvokeError::Setup`,
    /// as a container fails to start. Descriptor 0 reads nothing, and both
    /// outputs are captured, unless `process` runs the guest as a process:
    /// then its arguments reach `args_get`, and each stream it gives stands
    /// on that host pipe.
    pub(crate) fn for_invocation(
        config: &Config,
        grants: &[Grant],
        process: Option<Process>,
    ) -> Result<Self, InvokeError> {
        let mut wasi = Self::new(
            process.map_or(Streams::Captured(Vec::new()), Streams::Process),
            config.limits.stdout_limit,
            config.limits.stderr_limit,
            config.limits.open_file_limit,
            &prepare_creds(&config.security, config.limits.memory_limit),
            config.profile,
            grants,
        )?;
        wasi.net_ns = to_net_ns(grants, config)?;
        wasi.open_connections = OpenConnections::new(config.limits.open_connection_limit);
        wasi.connection_budget = ConnectionBudget::new(config.limits.connection_limit);
        Ok(wasi)
    }

    /// An invocation's context with no grants whose descriptor 0 reads
    /// `stdin`, for comparing a stdin read with wasmtime-wasi's.
    #[cfg(test)]
    pub(crate) fn with_stdin(config: &Config, stdin: Vec<u8>) -> Self {
        Self::new(
            Streams::Captured(stdin),
            config.limits.stdout_limit,
            config.limits.stderr_limit,
            config.limits.open_file_limit,
            &prepare_creds(&config.security, config.limits.memory_limit),
            config.profile,
            &[],
        )
        .expect("a context with no grants builds")
    }

    /// A compile's context, on the hermetic profile whatever the Sandbox
    /// requested: compiling the Snippets needs no ambient authority, so
    /// it is granted none.
    pub(crate) fn for_compile(config: &Config) -> Result<Self, InvokeError> {
        Self::new(
            Streams::Captured(Vec::new()),
            config.limits.stdout_limit,
            config.limits.stderr_limit,
            config.limits.open_file_limit,
            &prepare_creds(&config.security, config.limits.memory_limit),
            Profile::Hermetic,
            &[],
        )
    }

    /// The ABI version probe's context. Instantiating it runs the
    /// artifact's start section, yet reading a version needs no input, no
    /// ambient authority, and no output: the probe takes an empty stdin, the
    /// hermetic profile, and pipes sized to keep nothing.
    pub(crate) fn for_probe() -> Result<Self, InvokeError> {
        Self::new(
            Streams::Captured(Vec::new()),
            Some(0),
            Some(0),
            None,
            &prepare_creds(&[], None),
            Profile::Hermetic,
            &[],
        )
    }

    /// A hermetic context presenting the root of `mounts` as the preopen at
    /// descriptor 3, at most `open_file_limit` files open, so a test
    /// reaches preview1's calls as an invocation does.
    #[cfg(test)]
    pub(crate) fn with_mounts(
        mounts: Vec<kobako_runtime::mount::Mount>,
        open_file_limit: Option<usize>,
    ) -> Result<Self, InvokeError> {
        let grants = mounts.into_iter().map(Grant::Mount).collect::<Vec<_>>();
        Self::new(
            Streams::Captured(Vec::new()),
            None,
            None,
            open_file_limit,
            &prepare_creds(&[], None),
            Profile::Hermetic,
            &grants,
        )
    }

    /// An uncapped output channel has no ceiling on the host: a guest
    /// rewriting one buffer grows the pipe, not its own memory.
    fn new(
        streams: Streams,
        stdout_limit: Option<usize>,
        stderr_limit: Option<usize>,
        open_file_limit: Option<usize>,
        opener: &Cred,
        profile: Profile,
        grants: &[Grant],
    ) -> Result<Self, InvokeError> {
        // The guest sees entries as its profile allows, through whichever
        // encoding asks.
        let opener = opener.with_profile(profile);
        let stdout = PipeInodeInfo::new(Capture::pipe_capacity_of(stdout_limit));
        let stderr = PipeInodeInfo::new(Capture::pipe_capacity_of(stderr_limit));

        // stdio lives in kobako's descriptor table, which answers every
        // call that reads a descriptor (`crate::preview1`); the builder
        // keeps only what the remaining imports read. preview2's resource
        // table holds every file, the descriptors' included, and counts each
        // against the open files.
        let mut table = preview2::Table::new(OpenFiles::new(open_file_limit));
        let mounts = grants
            .iter()
            .filter_map(|grant| match grant {
                Grant::Mount(mount) => Some(mount),
                _ => None,
            })
            .collect::<Vec<_>>();
        // The opener Cred opens each preopen's root before any Policy judges
        // it, as a Landlock sandboxer opens what it keeps and then calls
        // `landlock_restrict_self`, so a Policy judges only what the guest
        // asks for; the guest's Cred, with the hooks `restrict_self` adds,
        // decides what each walk reaches from there.
        let cred = restrict_self(&opener, grants)?;
        let (stdin, argv, pipes) = match streams {
            Streams::Captured(stdin) => (stdin, None, ChildPipes::default()),
            Streams::Process(Process { argv, pipes }) => (Vec::new(), Some(argv), pipes),
        };
        let to_trap = |err: std::io::Error| Trap::Other(format!("a host pipe did not open: {err}"));
        let stdin_file = match pipes.stdin {
            Some(reader) => host_pipe_reader(reader, &opener).map_err(to_trap)?,
            None => create_pipe_files(&PipeInodeInfo::from_bytes(stdin), &opener).0,
        };
        let output_file =
            |given: Option<std::io::PipeWriter>, capture: &Arc<PipeInodeInfo>| match given {
                Some(writer) => host_pipe_writer(writer, &opener).map_err(to_trap),
                None => Ok(create_pipe_files(capture, &opener).1),
            };
        let descriptors = Descriptors::new(
            stdin_file,
            output_file(pipes.stdout, &stdout)?,
            output_file(pipes.stderr, &stderr)?,
            &mut table,
            (&opener, &cred),
        )
        .map_err(|err| Trap::Other(format!("a Mount's root did not open: {err:?}")))?;
        let walk_guard = WalkGuard::new(mounts);

        let mut builder = WasiCtxBuilder::new();
        if let Some(argv) = argv {
            builder.arg(PROGRAM_NAME);
            builder.args(&argv);
        }
        // The profile decides the ambient authority granted: the hermetic
        // profile denies the preview1 time and entropy imports (see
        // `ambient`), the permissive one wires the live clocks that the
        // guest's waits read too, and the OS's entropy on each draw. Ambient
        // filesystem, environment, and network stay absent on both; the
        // builder grants none unless asked. The exhaustive match makes a
        // future profile a compile error here, not authority granted
        // silently.
        let clocks = match profile {
            Profile::Hermetic => {
                builder.wall_clock(ambient::FrozenWallClock);
                builder.monotonic_clock(ambient::FrozenMonotonicClock);
                builder.secure_random(ambient::deterministic_rng());
                Clocks::Frozen
            }
            Profile::Permissive => {
                let monotonic = ambient::LiveMonotonicClock::new();
                let wall = ambient::LiveWallClock;
                builder.monotonic_clock(monotonic);
                builder.wall_clock(wall);
                builder.secure_random(ambient::host_rng());
                Clocks::Live { monotonic, wall }
            }
        };

        Ok(Self {
            ctx: builder.build_p1(),
            cred,
            walk_guard,
            descriptors,
            table,
            net_ns: None,
            open_connections: OpenConnections::new(None),
            connection_budget: ConnectionBudget::new(None),
            clocks,
            stdout,
            stderr,
        })
    }

    pub(crate) fn ctx_mut(&mut self) -> &mut WasiP1Ctx {
        &mut self.ctx
    }

    pub(crate) fn cred(&self) -> &Arc<Cred> {
        &self.cred
    }

    pub(crate) fn walk_guard(&self) -> &WalkGuard {
        &self.walk_guard
    }

    pub(crate) fn profile(&self) -> Profile {
        self.cred.profile()
    }

    pub(crate) fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    pub(crate) fn table(&self) -> &preview2::Table {
        &self.table
    }

    pub(crate) fn table_mut(&mut self) -> &mut preview2::Table {
        &mut self.table
    }

    /// The network namespace the Invocation's Grants make; none without an
    /// egress Grant.
    pub(crate) fn net_ns(&self) -> Option<&NetNs> {
        self.net_ns.as_ref()
    }

    /// The network namespace a socket, a lookup, or a request is made in,
    /// which its call checked was there.
    pub(crate) fn joined_net_ns(&self) -> &NetNs {
        self.net_ns
            .as_ref()
            .expect("a socket, a lookup, or a request is only made with a network")
    }

    /// Connect `sock` to `addr` as the guest, charging the Invocation's
    /// connections.
    pub(crate) fn connect(
        &self,
        sock: &dyn ProtoOps,
        addr: Option<SocketAddr>,
    ) -> Result<(), Errno> {
        sys_connect(
            &self.joined_net_ns().namespace,
            &self.cred,
            sock,
            addr,
            &self.open_connections,
            &self.connection_budget,
        )
    }

    /// Ask the nameserver for `name`, charging the Invocation's connections.
    pub(crate) fn resolve(&self, name: &str) -> Result<Arc<NameLookup>, LookupError> {
        self.joined_net_ns().nameserver.resolve(
            name,
            &self.open_connections,
            &self.connection_budget,
        )
    }

    /// Send `request` through the L7 proxy as the guest, charging the
    /// Invocation's connections.
    pub(crate) fn send(&self, request: OutgoingRequest) -> Result<Arc<Exchange>, HttpError> {
        self.joined_net_ns().l7_proxy.send(
            &self.cred,
            request,
            &self.open_connections,
            &self.connection_budget,
        )
    }

    pub(crate) fn descriptors_mut(&mut self) -> &mut Descriptors {
        &mut self.descriptors
    }

    /// The file `fd` stands for.
    pub(crate) fn file(&self, fd: u32) -> Option<FileRef<'_>> {
        self.descriptors.file(fd, &self.table)
    }

    /// The pipe's end a standard stream's `fd` stands over, shared with its
    /// stream.
    pub(crate) fn stream_file(&self, fd: u32) -> Option<SharedFile> {
        self.descriptors.stream_file(fd, &self.table)
    }

    /// The Open File of the guest's root, where it has one.
    pub(crate) fn root(&self) -> Option<SharedFile> {
        self.descriptors.root(&self.table)
    }

    /// The stream a standard stream's `fd` stands over.
    pub(crate) fn standard_stream(&self, fd: u32) -> Option<Stream> {
        self.descriptors.standard_stream(fd, &self.table)
    }

    /// Open `file` under the lowest free descriptor, for a test.
    #[cfg(test)]
    pub(crate) fn push_file(&mut self, file: File) -> Option<u32> {
        self.descriptors.push_file(file, &mut self.table)
    }

    /// Take `fd` out of the descriptor table: the file to close, if any.
    pub(crate) fn take(&mut self, fd: u32) -> Option<Option<File>> {
        self.descriptors.take(fd, &mut self.table)
    }

    pub(crate) fn clocks(&self) -> Clocks {
        self.clocks
    }

    pub(crate) fn stdout_bytes(&self) -> Vec<u8> {
        self.stdout.contents()
    }

    pub(crate) fn stderr_bytes(&self) -> Vec<u8> {
        self.stderr.contents()
    }
}

/// One Invocation's network namespace, as `nsproxy->net_ns` names a task's:
/// the namespace its sockets live in, with the nameserver and the L7 proxy
/// that run there, as Linux keeps each pernet subsystem's state with its
/// `struct net`.
pub(crate) struct NetNs {
    pub(crate) namespace: Arc<Namespace>,
    pub(crate) nameserver: Arc<Nameserver>,
    pub(crate) l7_proxy: L7Proxy,
}

/// The network namespace an invocation's Grants make, one for every entry
/// with its nameserver and L7 proxy, dialing through `config`'s stack and
/// asking its resolver. No egress Grant makes none.
fn to_net_ns(grants: &[Grant], config: &Config) -> Result<Option<NetNs>, EntryError> {
    let entries = grants
        .iter()
        .filter_map(|grant| match grant {
            Grant::Egress(egress) => Some(egress),
            _ => None,
        })
        .collect::<Vec<_>>();
    if entries.is_empty() {
        return Ok(None);
    }
    let (namespace, nameserver, l7_proxy) =
        setup_net(entries, config.stack.clone(), config.resolver.clone())?;
    Ok(Some(NetNs {
        namespace,
        nameserver,
        l7_proxy,
    }))
}

#[cfg(test)]
mod tests {
    //! Witness what an invocation's context grants on each profile:
    //! `wasi:clocks` / `wasi:random` frozen under `Hermetic` and live
    //! under `Permissive`, and no ambient filesystem, environment, or
    //! socket under either.
    use wasmtime::{AsContextMut, Module, Store};

    use super::*;
    use crate::cache::load_engine;
    use crate::imports;
    use crate::invocation::Invocation;

    /// Preview1 `errno` for a descriptor the context does not hold.
    const ERRNO_BADF: i64 = 8;

    /// Preview1 probe with one export per ambient source: `clock_ns`
    /// reads the realtime clock, `random_word` reads eight entropy bytes,
    /// `environ_count` counts environment variables, and `prestat_errno`
    /// / `accept_errno` ask descriptor 3 for a directory and a
    /// connection. Preview1 numbers preopens from 3, so nothing there
    /// means no directory and no socket was granted.
    const PROBE_WAT: &str = r#"
        (module
          (import "wasi_snapshot_preview1" "clock_time_get"
            (func $clock (param i32 i64 i32) (result i32)))
          (import "wasi_snapshot_preview1" "random_get"
            (func $random (param i32 i32) (result i32)))
          (import "wasi_snapshot_preview1" "environ_sizes_get"
            (func $environ (param i32 i32) (result i32)))
          (import "wasi_snapshot_preview1" "fd_prestat_get"
            (func $prestat (param i32 i32) (result i32)))
          (import "wasi_snapshot_preview1" "sock_accept"
            (func $accept (param i32 i32 i32) (result i32)))
          (memory (export "memory") 1)
          (func (export "clock_ns") (result i64)
            (drop (call $clock (i32.const 0) (i64.const 1) (i32.const 0)))
            (i64.load (i32.const 0)))
          (func (export "random_word") (result i64)
            (drop (call $random (i32.const 8) (i32.const 8)))
            (i64.load (i32.const 8)))
          (func (export "environ_count") (result i64)
            (drop (call $environ (i32.const 16) (i32.const 20)))
            (i64.extend_i32_u (i32.load (i32.const 16))))
          (func (export "prestat_errno") (result i64)
            (i64.extend_i32_u (call $prestat (i32.const 3) (i32.const 24))))
          (func (export "accept_errno") (result i64)
            (i64.extend_i32_u (call $accept (i32.const 3) (i32.const 0) (i32.const 24)))))
    "#;

    /// Instantiate the probe over an invocation's WASI context built at
    /// `profile` and return a reader for its exports.
    fn probe(profile: Profile) -> impl FnMut(&str) -> i64 {
        let engine = load_engine().expect("shared engine must be constructible");
        let config = Config::for_profile(profile);
        let wasi = Wasi::for_invocation(&config, &[], None).expect("WASI context must build");
        let mut store = Store::new(engine, Invocation::new(wasi));
        store.set_epoch_deadline(crate::trap::NO_TIMEOUT_EPOCH_DELTA);

        let linker = imports::linker().expect("host imports must link");
        let module = Module::new(engine, PROBE_WAT).expect("probe module must compile");
        let instance = linker
            .instantiate(&mut store, &module)
            .expect("probe module must instantiate");

        move |name| {
            instance
                .get_typed_func::<(), i64>(store.as_context_mut(), name)
                .expect("probe export must resolve")
                .call(store.as_context_mut(), ())
                .expect("probe export must run")
        }
    }

    /// Assert that the context built at `profile` grants no ambient
    /// directory, environment variable, or socket.
    fn assert_grants_no_ambient_resource(profile: Profile) {
        let mut read = probe(profile);
        assert_eq!(
            read("prestat_errno"),
            ERRNO_BADF,
            "a {profile:?} guest's WASI context must preopen no directory"
        );
        assert_eq!(
            read("environ_count"),
            0,
            "a {profile:?} guest's WASI context must carry no environment variable"
        );
        assert_eq!(
            read("accept_errno"),
            ERRNO_BADF,
            "a {profile:?} guest's WASI context must hold no socket"
        );
    }

    // @behavior RT-047 RT-048
    #[test]
    fn hermetic_denies_ambient_time_and_entropy() {
        let mut read = probe(Profile::Hermetic);
        assert_eq!(
            read("clock_ns"),
            0,
            "a hermetic guest's wasi:clocks must read the Unix epoch, not host time"
        );
        assert_eq!(
            read("random_word"),
            0,
            "a hermetic guest's wasi:random must yield the constant stream, not host entropy"
        );
    }

    // @behavior RT-049 RT-050
    #[test]
    fn permissive_grants_live_ambient_time_and_entropy() {
        let mut read = probe(Profile::Permissive);
        assert!(
            read("clock_ns") > 0,
            "a permissive guest's wasi:clocks must read live host time"
        );
        assert_ne!(
            read("random_word"),
            0,
            "a permissive guest's wasi:random must yield host entropy"
        );
    }

    // A fork copies a thread's generator along with the memory, so a child
    // building its context from one would draw what its parent draws. The
    // test reruns alone first: a fork while other tests hold the VFS's locks
    // could leave the child waiting on one of them.
    // @behavior RT-411
    #[cfg(unix)]
    #[test]
    fn a_forked_childs_permissive_guest_reads_entropy_apart_from_its_parents() {
        const ALONE: &str = "KOBAKO_TEST_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let rerun = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "wasi::tests::a_forked_childs_permissive_guest_reads_entropy_apart_from_its_parents",
                    "--test-threads=1",
                ])
                .env(ALONE, "1")
                .output()
                .expect("the test binary must run again");
            let printed = String::from_utf8_lossy(&rerun.stdout);
            assert!(
                rerun.status.success() && printed.contains("test result: ok. 1 passed"),
                "a forked child's permissive guest must read entropy apart from its parent's, \
                 the rerun alone passing this one test; it printed:\n{printed}{}",
                String::from_utf8_lossy(&rerun.stderr)
            );
            return;
        }
        let draw = || {
            let config = Config::for_profile(Profile::Permissive);
            let mut wasi =
                Wasi::for_invocation(&config, &[], None).expect("WASI context must build");
            wasmtime_wasi::p2::bindings::random::random::Host::get_random_bytes(
                wasmtime_wasi::WasiView::ctx(wasi.ctx_mut()).ctx.random(),
                16,
            )
            .expect("entropy must be drawn")
        };
        draw();
        let mut ends = [0; 2];
        // SAFETY: a pipe into two descriptors this test owns.
        assert_eq!(
            unsafe { libc::pipe(ends.as_mut_ptr()) },
            0,
            "a pipe must open"
        );
        // SAFETY: the child is the only test in its process; it draws,
        // writes, and exits without returning to the harness.
        let child = unsafe { libc::fork() };
        if child == 0 {
            let code = match std::panic::catch_unwind(draw) {
                // SAFETY: writing bytes this child owns to its pipe.
                Ok(bytes) => unsafe {
                    i32::from(libc::write(ends[1], bytes.as_ptr().cast(), bytes.len()) != 16)
                },
                Err(_) => 1,
            };
            // SAFETY: the child ends here.
            unsafe { libc::_exit(code) };
        }
        let parent = draw();
        let mut drawn = [0u8; 16];
        let mut status = 0;
        // SAFETY: reading into a buffer this test owns, then reaping the child.
        let read = unsafe {
            libc::close(ends[1]);
            let read = libc::read(ends[0], drawn.as_mut_ptr().cast(), drawn.len());
            libc::close(ends[0]);
            libc::waitpid(child, &mut status, 0);
            read
        };
        assert_eq!(
            (
                read,
                libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0
            ),
            (16, true),
            "a forked child must build a permissive context and draw its entropy"
        );
        assert_ne!(
            drawn.as_slice(),
            parent.as_slice(),
            "a forked child's permissive guest must read entropy apart from its parent's"
        );
    }

    // @behavior RT-067
    #[test]
    fn hermetic_grants_no_ambient_resource() {
        assert_grants_no_ambient_resource(Profile::Hermetic);
    }

    // @behavior RT-067
    #[test]
    fn permissive_grants_no_ambient_resource() {
        assert_grants_no_ambient_resource(Profile::Permissive);
    }
}
