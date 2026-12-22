//! The Sandbox: one guest, its Services, and the invocation verbs.
//!
//! The Rust counterpart of `Kobako::Sandbox`: registrations and
//! preloads fill the Catalog until the first invocation seals it, then
//! `eval`, `run`, and `open` execute on a fresh guest instance and settle
//! into an `Execution` — the per-invocation record carrying the decoded value
//! (or a guest failure's taxonomy `Error`), the output captures, and
//! usage. Per-invocation state — the capability-Handle table and the
//! observables — lives on that returned `Execution`, not on the reused
//! Sandbox, so nothing an invocation produces outlives it on `self`.

#[cfg(feature = "wasmtime")]
use std::path::Path;
use std::sync::{Arc, Mutex};

use kobako_runtime::profile::Profile;
use kobako_runtime::runtime::{Entry, Runtime, SealedPreamble};
use kobako_runtime::snapshot::{Completion, Snapshot, completion_exit_of};
use kobako_runtime::trace::{EXCEPTION, Key, ROOT_SPAN, Recorder, Trace, TraceBuffer, Value};
use kobako_transport::envelope::name::is_constant_name;
#[cfg(feature = "wasmtime")]
use kobako_wasmtime::{Config, Driver};

use crate::catalog::Catalog;
use crate::dispatch::CatalogHandler;
use crate::error::{ArgumentKind, Error, SetupError, exception_of_trap};
use crate::execution::{Execution, Verb, classify};
use crate::extension::{Extension, Extensions, unresolved};
use crate::handles::HandleTable;
use crate::payload::RunPayload;
use crate::receiver::Receiver;
use kobako_runtime::egress::{self, Egress};
use kobako_runtime::filesystem::Filesystem;
use kobako_runtime::grant::{Grant, GrantKind};
use kobako_runtime::mount::{Access, Mount, MountRequest};
use kobako_runtime::policy::Policy;

mod context;
mod options;
mod process;

pub use context::Context;
pub use options::Options;
pub use process::{Child, Command, ExitStatus, Stdio};

use context::{Overrides, collect_overrides};

/// The registration tables' seal-once lifecycle: open for setup, then
/// immutable from the first invocation on.
enum Registry {
    Open(Catalog),
    Sealed(Arc<Catalog>),
}

impl Registry {
    fn open_mut(&mut self) -> Result<&mut Catalog, Error> {
        match self {
            Registry::Open(catalog) => Ok(catalog),
            Registry::Sealed(_) => Err(Error::Sealed(
                "registrations must happen before the first invocation",
            )),
        }
    }

    /// Every seal answers the one sealed catalog; the second value is true
    /// for the seal that closed it, the one invocation that compiles it.
    fn seal(&mut self) -> (Arc<Catalog>, bool) {
        let closed = match self {
            Registry::Open(open) => {
                *self = Registry::Sealed(Arc::new(std::mem::take(open)));
                true
            }
            Registry::Sealed(_) => false,
        };
        match self {
            Registry::Sealed(catalog) => (catalog.clone(), closed),
            Registry::Open(_) => unreachable!("seal above pinned the sealed state"),
        }
    }
}

/// One guest sandbox: construction loads the Guest Binary and each
/// `eval`, `run`, or `open` invokes it, each settling into an `Execution`.
/// The reused Sandbox holds only sealed config — no per-invocation
/// state — so it is the config tier and the `Execution` is the result.
pub struct Sandbox {
    // Held behind the contract rather than as the bundled driver, so an
    // engine the caller brought carries this whole tier unchanged —
    // nothing above this field names a wasm engine. Shared, so a process
    // `open` starts runs on a thread that outlives the borrow of `self`.
    runtime: Arc<dyn Runtime + Send + Sync>,
    // Behind a `Mutex` so the first invocation can seal it through
    // `&self`: setup verbs reach it with `get_mut` (they hold `&mut self`,
    // before the Sandbox is shared), the seal locks it. `Send + Sync`, so
    // an `Arc<Sandbox>` drives concurrent `&self` invocations.
    registry: Mutex<Registry>,
    extensions: Extensions,
    // The share of runs recorded, from 0 to 1.
    sample_rate: f64,
    // Whether a recorded run keeps its content.
    trace_content: bool,
}

impl Sandbox {
    /// Load a Guest Binary under the given caps, on the bundled wasmtime
    /// engine. Fails with `Error::Setup` when the artifact is absent or
    /// unusable, or when the engine's declared profile falls below the
    /// requested floor.
    ///
    /// Behind the default `wasmtime` feature — a host that brings its own
    /// engine turns it off and reaches `with_runtime` instead.
    #[cfg(feature = "wasmtime")]
    pub fn new(wasm_path: impl AsRef<Path>, options: Options) -> Result<Self, Error> {
        // Taken apart whole, so an option added later fails to build here
        // until it reaches the engine.
        let Options {
            limits,
            profile,
            stack,
            resolver,
            sample_rate,
            trace_content,
        } = options;
        limits
            .check()
            .map_err(|zero| Error::argument(ArgumentKind::Cap, zero.to_string()))?;
        if !(0.0..=1.0).contains(&sample_rate) {
            return Err(Error::argument(
                ArgumentKind::SampleRate,
                format!("sample_rate must be between 0 and 1, got {sample_rate}"),
            ));
        }
        let mut config = Config::default();
        config.limits = limits;
        config.profile = profile;
        config.stack = stack;
        config.resolver = resolver;
        let driver = Driver::from_file(wasm_path.as_ref(), config).map_err(Error::Setup)?;
        let mut sandbox = Sandbox::with_runtime(driver, profile)?;
        sandbox.sample_rate = sample_rate;
        sandbox.trace_content = trace_content;
        Ok(sandbox)
    }

    /// Drive a guest through an engine of the caller's own, which carries its
    /// own artifact and caps. Every run is recorded.
    ///
    /// `profile` is the floor the engine's declaration must meet: a stricter
    /// profile constructs, a weaker one fails with `Error::Setup` rather than
    /// running untrusted code under less isolation than the host asked for.
    pub fn with_runtime(
        runtime: impl Runtime + Send + Sync + 'static,
        profile: Profile,
    ) -> Result<Self, Error> {
        let declaration = runtime.profile();
        if declaration < profile {
            return Err(Error::Setup(SetupError::Dead(format!(
                "runtime declares the {declaration:?} isolation profile, \
                 below the requested {profile:?} floor"
            ))));
        }
        Ok(Sandbox {
            runtime: Arc::new(runtime),
            registry: Mutex::new(Registry::Open(Catalog::default())),
            extensions: Extensions::default(),
            sample_rate: 1.0,
            trace_content: false,
        })
    }

    /// Bind a host object as the Service reachable at `path` — a
    /// constant path of one or more `::`-separated segments
    /// (`"MyService::KV"` or a top-level `"Clock"`). A path already bound,
    /// one that would sit inside another, or one under the reserved
    /// `Kobako` namespace is refused. Refused once sealed.
    pub fn bind(&mut self, path: &str, object: Arc<dyn Receiver>) -> Result<(), Error> {
        open_catalog(&mut self.registry)?.bind(path, object)
    }

    /// Declare a Service at `path` with no object, for an override to fill
    /// per invocation. The guest sees the constant either way; a call to an
    /// unfilled one fails as a guest `ServiceError`. Refused once sealed.
    pub fn bind_fillable(&mut self, path: &str) -> Result<(), Error> {
        open_catalog(&mut self.registry)?.bind(path, unresolved())
    }

    /// Mount the Filesystem instance `filesystem` at the absolute guest path
    /// `at`, where the guest's `File` reaches it with `access`; a write
    /// beneath a read-only mount fails as `Errno::EROFS` in the guest. One
    /// instance mounted twice is shared, as a bind mount is. A path may sit
    /// beneath another Mount, standing where Linux's `mount` would place it,
    /// and a run fails where Linux would refuse it. A malformed or duplicate
    /// path is refused, and so is a runtime that presents no filesystem to the
    /// guest. Refused once sealed.
    pub fn mount(
        &mut self,
        at: &str,
        filesystem: Arc<Filesystem>,
        access: Access,
    ) -> Result<(), Error> {
        self.register_mount(Mount::new(at, filesystem, access)?)
    }

    /// `mount`, with a `policy` judging each open and each change `access`
    /// allows; a refusal fails that call as `Errno::EACCES` in the guest and
    /// leaves the script running.
    pub fn mount_with_policy(
        &mut self,
        at: &str,
        filesystem: Arc<Filesystem>,
        access: Access,
        policy: Arc<dyn for<'a> Policy<MountRequest<'a>>>,
    ) -> Result<(), Error> {
        self.register_mount(Mount::new(at, filesystem, access)?.with_policy(policy))
    }

    fn register_mount(&mut self, mount: Mount) -> Result<(), Error> {
        let catalog = open_catalog(&mut self.registry)?;
        if !self.runtime.supports(GrantKind::Mount) {
            return Err(Error::Setup(SetupError::Intact(
                "this Sandbox's runtime presents no Mount to the guest".to_string(),
            )));
        }
        catalog.grants.mount(mount)
    }

    /// Give the guest the egress entry `entry` under `name`; what it lets the
    /// guest reach is its endpoints, read afresh for each invocation. An empty
    /// or duplicate name is refused, and so is a runtime that presents no
    /// network to the guest. Refused once sealed. An endpoint the ruleset
    /// refuses, such as a wildcard leading to private addresses, fails the
    /// invocation that compiles it with `Error::Argument`.
    pub fn egress(&mut self, name: &str, entry: Arc<dyn egress::Entry>) -> Result<(), Error> {
        let egress = Egress::new(name, entry)?;
        let catalog = open_catalog(&mut self.registry)?;
        if !self.runtime.supports(GrantKind::Egress) {
            return Err(Error::Setup(SetupError::Intact(
                "this Sandbox's runtime presents no network to the guest".to_string(),
            )));
        }
        catalog.grants.egress(egress)
    }

    /// Give the guest under `name` the entry `build` writes, as `egress`
    /// gives one. An entry of one's own takes a builder's additions through
    /// `egress(name, Arc::new(Builder::new(entry)))`.
    pub fn egress_with(
        &mut self,
        name: &str,
        build: impl FnOnce(&mut egress::Builder),
    ) -> Result<(), Error> {
        let mut builder = egress::Builder::default();
        build(&mut builder);
        self.egress(name, Arc::new(builder))
    }

    /// Install an Extension — a guest idiom (`source`) paired with an
    /// optional host backend. A `PerInvocation` provider is resolved fresh
    /// at every invocation. Refused once sealed; an Extension whose
    /// `depends_on` names one that was not installed fails the first
    /// invocation.
    pub fn install(&mut self, extension: Arc<dyn Extension>) -> Result<(), Error> {
        let catalog = open_catalog(&mut self.registry)?;
        self.extensions.install(catalog, extension)
    }

    /// Register a source snippet for per-invocation replay under its
    /// canonical backtrace name. Refused once sealed, on a
    /// non-constant name, or on a duplicate name.
    pub fn preload(&mut self, name: &str, source: &str) -> Result<(), Error> {
        open_catalog(&mut self.registry)?
            .snippets
            .register_source(name, source)
    }

    /// Register precompiled RITE bytecode for per-invocation replay.
    /// The bytes stay opaque host-side; the guest validates them at
    /// first replay. Refused once sealed.
    pub fn preload_binary(&mut self, bytecode: impl Into<Vec<u8>>) -> Result<(), Error> {
        open_catalog(&mut self.registry)?
            .snippets
            .register_binary(bytecode.into());
        Ok(())
    }

    /// Set the flag `name` to `value` for every invocation; an empty
    /// `value` is a plain switch. A Guest Binary that does not recognise it
    /// answers each invocation's `Execution::payload` with
    /// `Error::UnsupportedFlag`. Refused once sealed, or for a name already
    /// set.
    pub fn flag(&mut self, name: &str, value: &str) -> Result<(), Error> {
        open_catalog(&mut self.registry)?.flag(name, value, true)
    }

    /// Set a flag a Guest Binary that does not recognise it may skip. Use it
    /// only when a script cannot tell the flag was skipped. Refused once
    /// sealed, or for a name already set.
    pub fn flag_advisory(&mut self, name: &str, value: &str) -> Result<(), Error> {
        open_catalog(&mut self.registry)?.flag(name, value, false)
    }

    /// Run one mruby source on a fresh guest instance and return its
    /// `Execution` — the record of the run. `Ok` means the guest ran (its
    /// last expression, or a guest failure, rides `Execution::payload`); the
    /// outer `Err` means it never started.
    pub fn eval(&self, source: &str) -> Result<Execution, Error> {
        self.eval_with(source, |_| Ok(()))
    }

    /// `eval` with a closure that overrides declared bindings for this
    /// invocation only. An override wins over the path's provider and static
    /// binding; overriding an undeclared path returns `Error::Argument`
    /// before the guest runs.
    pub fn eval_with<F>(&self, source: &str, overrides: F) -> Result<Execution, Error>
    where
        F: FnOnce(&mut Context<'_>) -> Result<(), Error>,
    {
        let (catalog, handles) = self.begin_invocation()?;
        let overrides = collect_overrides(&catalog, overrides)?;
        self.invoke(
            catalog,
            handles,
            Entry::eval(|message| message.extend_from_slice(source.as_bytes())),
            overrides,
        )
    }

    /// Dispatch into a preloaded entrypoint; the guest resolves `target`
    /// as a top-level constant and invokes its `call`.
    ///
    /// The payload names its own schema, so this verb is the same whichever
    /// a Sandbox speaks. A non-constant `target` is refused before the
    /// invocation seals registration.
    pub fn run(&self, target: &str, payload: RunPayload<'_>) -> Result<Execution, Error> {
        self.run_with(target, payload, |_| Ok(()))
    }

    /// `run` with an override closure, under the same rules as `eval_with`.
    pub fn run_with<F>(
        &self,
        target: &str,
        payload: RunPayload<'_>,
        overrides: F,
    ) -> Result<Execution, Error>
    where
        F: FnOnce(&mut Context<'_>) -> Result<(), Error>,
    {
        if !is_constant_name(target) {
            return Err(Error::argument(
                ArgumentKind::Name,
                format!("entrypoint must be a Ruby constant name (got {target:?})"),
            ));
        }
        let (catalog, handles) = self.begin_invocation()?;
        let overrides = collect_overrides(&catalog, overrides)?;
        let mut unwritten = None;
        let entry = Entry::run(target, |message| {
            match payload.write(&handles, std::mem::take(message)) {
                Ok(written) => *message = written,
                Err(err) => unwritten = Some(err),
            }
        })?;
        if let Some(err) = unwritten {
            return Err(err);
        }
        self.invoke(catalog, handles, entry, overrides)
    }

    fn invoke(
        &self,
        catalog: Arc<Catalog>,
        handles: Arc<Mutex<HandleTable>>,
        entry: Entry,
        overrides: Overrides,
    ) -> Result<Execution, Error> {
        self.prepare(catalog, handles, overrides).run(entry)
    }

    /// One owner for the wiring, so a handler, frame, or Grant change cannot
    /// drift between verbs. The resolved Services start with the overrides,
    /// so the handler answers them before this run's provider results.
    fn prepare(
        &self,
        catalog: Arc<Catalog>,
        handles: Arc<Mutex<HandleTable>>,
        overrides: Overrides,
    ) -> Invocation {
        let Overrides {
            mut resolutions,
            grants,
        } = overrides;
        resolutions.extend(self.extensions.resolve());
        Invocation {
            runtime: self.runtime.clone(),
            preamble: catalog.sealed_preamble(),
            grants: catalog.grants.for_invocation(&grants),
            handler: Arc::new(CatalogHandler::new(catalog, handles.clone(), resolutions)),
            handles,
            // Decided once for the whole run, so a run is recorded whole or
            // not at all.
            sampled: draw_sample(self.sample_rate),
            content: self.trace_content,
        }
    }

    /// The seal alone holds the registry lock, so every invocation observes
    /// the same sealed catalog and none waits on the engine's compile: one
    /// that begins while the sealing invocation compiles replays the source.
    /// A Sandbox with an unmet dependency never runs, so it asks for no
    /// compile.
    fn begin_invocation(&self) -> Result<(Arc<Catalog>, Arc<Mutex<HandleTable>>), Error> {
        let dependencies = self.extensions.assert_dependencies();
        let (catalog, closed) = self
            .registry
            .lock()
            .expect("the registry mutex is never poisoned")
            .seal();
        if closed && dependencies.is_ok() {
            catalog.compile(self.runtime.as_ref());
        }
        dependencies?;
        Ok((catalog, Arc::new(Mutex::new(HandleTable::default()))))
    }
}

/// What one run needs, owned whole so the run may go on any thread.
struct Invocation {
    runtime: Arc<dyn Runtime + Send + Sync>,
    preamble: SealedPreamble,
    grants: Vec<Grant>,
    handler: Arc<CatalogHandler>,
    handles: Arc<Mutex<HandleTable>>,
    sampled: bool,
    content: bool,
}

impl Invocation {
    /// Run `entry`; a run that never started drops its trace.
    fn run(self, entry: Entry) -> Result<Execution, Error> {
        let verb = Verb::of(&entry);
        let name = entry.verb();
        let content = self.content;
        let buffer = self
            .sampled
            .then(|| Arc::new(TraceBuffer::new().with_content(content)));
        let root_entry = content.then(|| entry.content());
        let root = buffer
            .as_ref()
            .and_then(|buffer| buffer.enter(ROOT_SPAN, None, root_entry.as_slice()));
        let recorder = buffer.clone().map(|buffer| buffer as Arc<dyn Recorder>);
        let snapshot = self.runtime.invoke(
            entry,
            &self.preamble,
            Some(self.handler),
            &self.grants,
            recorder,
        )?;
        let trace = buffer.map(|buffer| {
            if let Some(root) = root {
                let mut exit = root_exit_of(&snapshot, name);
                if content {
                    exit.extend(snapshot.content());
                }
                buffer.exit(root, &exit);
            }
            buffer.finish()
        });
        Ok(execution(snapshot, self.handles, verb, name, trace))
    }
}

/// Setup runs on `&mut Sandbox`, before it is shared, so it reaches the
/// registry without locking. It takes the field rather than the Sandbox so
/// `install` can hold the open Catalog beside the Extensions.
fn open_catalog(registry: &mut Mutex<Registry>) -> Result<&mut Catalog, Error> {
    registry
        .get_mut()
        .expect("the registry mutex is never poisoned")
        .open_mut()
}

/// The `handles` table rides along so the result's Handles resolve on the
/// Execution, which is also where the payload meets a schema.
fn execution(
    snapshot: Snapshot,
    handles: Arc<Mutex<HandleTable>>,
    verb: Verb,
    name: &str,
    trace: Option<Trace>,
) -> Execution {
    let outcome = match snapshot.completion {
        Completion::Outcome(outcome) => classify(outcome, name),
        Completion::Exit(status) => Err(Error::Exit(status)),
        Completion::Trap(trap) => Err(trap.into()),
    };
    Execution::new(
        verb,
        outcome,
        handles,
        (snapshot.stdout, snapshot.stderr),
        snapshot.usage,
        trace,
    )
}

/// Whether a run is recorded at `rate`. The draw need only spread runs,
/// not be unpredictable, so std's randomly keyed hasher supplies it.
fn draw_sample(rate: f64) -> bool {
    use std::hash::{BuildHasher, RandomState};
    let draw = RandomState::new().hash_one(());
    ((draw >> 11) as f64 / (1u64 << 53) as f64) < rate
}

/// What the root `sandbox:invocation` exit says ended the run `verb` names:
/// the trap, by the `Error` it becomes, or the guest's own failure or exit,
/// as the run raises it; nothing for a run that answered.
fn root_exit_of(snapshot: &Snapshot, verb: &str) -> Vec<(Key, Value)> {
    match &snapshot.completion {
        Completion::Trap(trap) => vec![(EXCEPTION, Value::from(&exception_of_trap(trap)))],
        completion => completion_exit_of(completion, verb).unwrap_or_default(),
    }
}

/// `Arc<Sandbox>` drives concurrent `&self` invocations, which requires
/// `Sandbox: Send + Sync`. Assert it at compile time so a future field that
/// breaks the property fails the build here, not at a distant call site.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Sandbox>();
};

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    // The seal-once lifecycle is pure state and testable without a
    // driver; the invocation path itself is pinned end-to-end by the
    // parity harness against the real guest binary.
    // @behavior S-124
    #[test]
    fn registry_refuses_late_mutation() {
        let mut registry = Registry::Open(Catalog::default());
        assert!(registry.open_mut().is_ok());
        registry.seal();
        assert!(matches!(registry.open_mut(), Err(Error::Sealed(_))));
    }

    // @behavior S-177
    #[test]
    fn registry_seals_once() {
        let mut registry = Registry::Open(Catalog::default());
        let (first, closed_first) = registry.seal();
        let (second, closed_second) = registry.seal();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(
            (closed_first, closed_second),
            (true, false),
            "only the seal that closed the registry may compile its catalog"
        );
    }

    // Pins the literal values rather than a shared constant, so a drift
    // from the Ruby frontend's defaults in either direction fails here.
    // @behavior S-004 S-203 S-205
    #[test]
    fn absent_caps_take_their_spec_defaults() {
        let limits = Options::default().limits;
        assert_eq!(limits.timeout, Some(Duration::from_secs(60)));
        assert_eq!(limits.setup_timeout, Some(Duration::from_secs(10)));
        assert_eq!(limits.memory_limit, Some(4 * 1024 * 1024));
        assert_eq!(limits.stdout_limit, Some(1 << 20));
        assert_eq!(limits.stderr_limit, Some(1 << 20));
        assert_eq!(limits.open_file_limit, Some(16));
        assert_eq!(limits.open_connection_limit, Some(6));
        assert_eq!(limits.connection_limit, Some(50));
    }

    // The check runs before the Guest Binary is read, so no artifact is needed.
    // @behavior RT-058
    #[cfg(feature = "wasmtime")]
    #[test]
    fn a_cap_of_zero_is_refused_as_an_argument() {
        let mut options = Options::default();
        options.limits.memory_limit = Some(0);
        assert!(
            matches!(
                Sandbox::new("no-guest.wasm", options),
                Err(Error::Argument { kind: ArgumentKind::Cap, message }) if message.starts_with("memory_limit must be > 0")
            ),
            "a memory_limit of zero through Sandbox::new must be refused as an argument error naming it"
        );
    }
}
