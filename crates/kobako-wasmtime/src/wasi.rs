//! The guest's WASI context for one instance: an empty stdin and a
//! capture for each output, or a process's host pipes, the ambient
//! authority the instance's purpose grants, the guest's root as its one
//! preopen, and the resources it holds, with the network its network Grants
//! open.

use std::sync::Mutex;

use std::any::Any;

use wasmtime::component::{Resource, ResourceTable};
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

use crate::ambient::{self, Clocks};
use crate::config::Config;
use crate::preview2;
use crate::preview2::filesystem::ListedEntry;
use crate::preview2::io::{InputStream, OutputStream, SharedFile, Stream};
use kobako_runtime::error::{InvokeError, Trap};
use kobako_runtime::snapshot::Capture;

use kobako_runtime::Errno;
use kobako_runtime::cred::Cred;
use kobako_runtime::egress::EntryError;
use kobako_runtime::filesystem::{
    PipeInodeInfo, create_pipe_files, host_pipe_reader, host_pipe_writer,
};
use kobako_runtime::grant::Grant;
use kobako_runtime::net::{
    ConnectionBudget, Exchange, HttpError, L7Proxy, LookupError, NameLookup, Nameserver, Namespace,
    OpenConnections, OutgoingRequest, ProtoOps, setup_net, sys_connect,
};
use kobako_runtime::profile::Profile;
use kobako_runtime::security::{WalkGuard, prepare_creds, restrict_self};
use kobako_runtime::vfs::{File, OpenFiles};
use kobako_runtime::{ChildPipes, PROGRAM_NAME};
use std::net::SocketAddr;
use std::sync::Arc;

/// A run of the guest as a process: its arguments, and the streams it
/// stands on.
pub(crate) struct Process {
    pub(crate) argv: Vec<String>,
    pub(crate) pipes: ChildPipes,
}

/// What an instance's standard streams and arguments start as.
enum Streams {
    /// stdin reads these bytes, both outputs are captured, and no argument
    /// is given.
    Captured(Vec<u8>),
    Process(Process),
}

/// The ambient authority wasmtime-wasi answers for: the arguments, the
/// environment, and the entropy the profile grants. Its resource table holds
/// nothing, as every resource the guest holds lives in kobako's own.
pub(crate) struct AmbientCtx {
    ctx: WasiCtx,
    table: ResourceTable,
}

impl WasiView for AmbientCtx {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.ctx,
            table: &mut self.table,
        }
    }
}

/// What the guest holds before it runs, as a process inherits its open
/// files: the three standard streams and the guest's root, each in the
/// resource table and counted against its open files. The guest is handed
/// only views of them, so none of these handles reaches it.
struct InheritedFiles {
    stdin: Resource<InputStream>,
    stdout: Resource<OutputStream>,
    stderr: Resource<OutputStream>,
    root: Option<Resource<SharedFile>>,
}

impl InheritedFiles {
    /// The streams over `stdin`, `stdout`, and `stderr`, and the guest's root
    /// where `guest` holds one. The root opens as `opener`, the Cred the
    /// Driver prepared, the topmost mount stacked on it for `guest`, as
    /// Linux's `topmost_overmount` answers.
    fn new(
        stdin: File,
        stdout: File,
        stderr: File,
        table: &mut preview2::Table,
        (opener, guest): (&Arc<Cred>, &Arc<Cred>),
    ) -> Result<Self, Errno> {
        let stdin = install_inherited(table, InputStream::new(Stream::from(stdin)))?;
        let stdout = install_inherited(table, OutputStream::new(Stream::from(stdout)))?;
        let stderr = install_inherited(table, OutputStream::new(Stream::from(stderr)))?;
        let root = match guest.root() {
            Some(root) => {
                let root = File::root(&guest.topmost_overmount(&root), opener)?;
                Some(install_inherited(table, Arc::new(Mutex::new(root)))?)
            }
            None => None,
        };
        Ok(Self {
            stdin,
            stdout,
            stderr,
            root,
        })
    }
}

/// The handle `resource`, opened before the guest runs, takes in `table`;
/// refused past the open file limit.
fn install_inherited<T: Any + Send>(
    table: &mut preview2::Table,
    resource: T,
) -> Result<Resource<T>, Errno> {
    let fd = table.reserve_file()?;
    Ok(table.install(fd, resource))
}

/// One instance's WASI context: who its calls are made for, its resource
/// table, the clocks its waits pass on, and the capture pipes stdout and
/// stderr write into, so the captures are read back from the same owner that
/// wired them.
pub(crate) struct Wasi {
    ambient: AmbientCtx,
    /// Who the guest's calls are made for, as a task holds its `cred`, and
    /// the isolation it runs under.
    cred: Arc<Cred>,
    /// What every call through a descriptor asks first, so a Policy judges
    /// the path it stands at.
    walk_guard: WalkGuard,
    inherited_files: InheritedFiles,
    table: preview2::Table,
    /// The entry a listing handed the guest last, until a metadata hash is
    /// asked or a path walked.
    last_entry: Option<ListedEntry>,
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
    /// and presenting the guest's root, where its Mounts make one, as the
    /// preopen `/`. An egress entry whose endpoints the ruleset refuses
    /// answers `InvokeError::Entry`, the Host App's argument, and a nested
    /// Mount Linux's `mount` would refuse answers `InvokeError::Setup`, as a
    /// container fails to start. stdin reads nothing, and both outputs are
    /// captured, unless `process` runs the guest as a process: then its
    /// arguments reach `get-arguments`, and each stream it gives stands on
    /// that host pipe.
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
        // The guest sees entries as its profile allows.
        let opener = opener.with_profile(profile);
        let stdout = PipeInodeInfo::new(Capture::pipe_capacity_of(stdout_limit));
        let stderr = PipeInodeInfo::new(Capture::pipe_capacity_of(stderr_limit));

        // The resource table holds every file the guest holds, the inherited
        // ones included, and counts each against the open files; the builder
        // keeps only the ambient authority wasmtime-wasi answers for.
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
            |pipe: Option<std::io::PipeWriter>, capture: &Arc<PipeInodeInfo>| match pipe {
                Some(writer) => host_pipe_writer(writer, &opener).map_err(to_trap),
                None => Ok(create_pipe_files(capture, &opener).1),
            };
        let inherited_files = InheritedFiles::new(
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
        // profile freezes the clocks and the entropy (see `ambient`), the
        // permissive one reads the live clocks and the OS's entropy on each
        // draw. Ambient filesystem, environment, and network stay absent on
        // both; the builder grants none unless asked. The exhaustive match
        // makes a future profile a compile error here, not authority granted
        // silently.
        let clocks = match profile {
            Profile::Hermetic => {
                builder.secure_random(ambient::deterministic_rng());
                Clocks::Frozen
            }
            Profile::Permissive => {
                builder.secure_random(ambient::host_rng());
                Clocks::Live {
                    monotonic: ambient::LiveMonotonicClock::new(),
                    wall: ambient::LiveWallClock,
                }
            }
        };

        Ok(Self {
            ambient: AmbientCtx {
                ctx: builder.build(),
                table: ResourceTable::new(),
            },
            cred,
            walk_guard,
            inherited_files,
            table,
            last_entry: None,
            net_ns: None,
            open_connections: OpenConnections::new(None),
            connection_budget: ConnectionBudget::new(None),
            clocks,
            stdout,
            stderr,
        })
    }

    pub(crate) fn ambient_mut(&mut self) -> &mut AmbientCtx {
        &mut self.ambient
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

    pub(crate) fn table(&self) -> &preview2::Table {
        &self.table
    }

    pub(crate) fn table_mut(&mut self) -> &mut preview2::Table {
        &mut self.table
    }

    pub(crate) fn set_last_entry(&mut self, entry: ListedEntry) {
        self.last_entry = Some(entry);
    }

    /// The entry a listing handed last, given up as it is read.
    pub(crate) fn take_last_entry(&mut self) -> Option<ListedEntry> {
        self.last_entry.take()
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

    /// The Open File of the guest's root, where it has one, shared with every
    /// view of it the guest is handed.
    pub(crate) fn root(&self) -> Option<SharedFile> {
        self.table
            .get(self.inherited_files.root.as_ref()?)
            .ok()
            .cloned()
    }

    /// The stream standard stream `fd` stands over, 0 to 2, for another view
    /// of it, as `wasi:cli` hands one out.
    pub(crate) fn standard_stream(&self, fd: u32) -> Option<Stream> {
        match fd {
            0 => self
                .table
                .get(&self.inherited_files.stdin)
                .ok()
                .map(|input| &input.stream),
            1 => self
                .table
                .get(&self.inherited_files.stdout)
                .ok()
                .map(|output| &output.stream),
            2 => self
                .table
                .get(&self.inherited_files.stderr)
                .ok()
                .map(|output| &output.stream),
            _ => None,
        }
        .cloned()
    }

    pub(crate) fn clocks(&self) -> Clocks {
        self.clocks
    }

    pub(crate) fn stdout_capture(&self) -> Capture {
        Capture::of(&self.stdout)
    }

    pub(crate) fn stderr_capture(&self) -> Capture {
        Capture::of(&self.stderr)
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
