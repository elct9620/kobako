//! The wasmtime driver: everything needed to run one guest invocation,
//! expressed purely in contract and wasmtime types.
//!
//! A `Driver` is the engine half of a kobako host — the pre-linked
//! `Template` plus the per-Driver caps — and implements the contract
//! `Runtime` trait over it. It is free of any frontend type; a frontend
//! only shuttles its host-language values across the contract boundary.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use wasmtime::{AsContextMut, ResourceLimiter, Store as WtStore};
use wasmtime_wasi::I32Exit;

use crate::cache::load_engine;
use crate::config::Config;
use crate::exports::{self, ComponentExports, Exports, ModuleExports};
use crate::guest::ModuleGuest;
use crate::instance_pre::{self, Template};
use crate::invocation::Invocation;
use crate::wasi::{Process, Wasi};
use crate::{canonical, component, limiter, trap};
use kobako_runtime::dispatch::DispatchHandler;
use kobako_runtime::endpoint;
use kobako_runtime::error::{InvokeError, SetupError, Trap};
use kobako_runtime::grant::{Grant, GrantKind};
use kobako_runtime::profile::Profile;
use kobako_runtime::runtime::{Entry, Runtime as ContractRuntime};
use kobako_runtime::sched::{self, Pauses};
use kobako_runtime::snapshot::{
    self, exit_sandbox_guest_span, Capture, Completion, Snapshot, Usage,
};
use kobako_runtime::trace::{Recorder, Span, SpanId, INSTANTIATE_SPAN, SANDBOX_GUEST_SPAN};
use kobako_transport::envelope::Preamble;

/// The GC heap a Store makes before its memory budget opens.
const GC_HEAP_PAGE: u64 = 64 * 1024;

/// How a downcall ended: the call's own fault, or the answer it returned,
/// read as bytes or refused.
type Answered = wasmtime::Result<Result<Vec<u8>, Trap>>;

/// The wasmtime execution unit behind one sandbox runtime.
pub struct Driver {
    // Pre-linked instantiation template (import wiring, type checks,
    // and the ABI version check done once in
    // `instance_pre::load_template`). Every invocation
    // instantiates a fresh instance from it and discards the whole
    // Store afterwards — the per-invocation instance discipline.
    template: Template,
    // Every cap forwarded from the Sandbox; see `Config`.
    config: Config,
}

impl Driver {
    /// Load the Guest Binary at `path`, a core module or a component, and
    /// verify its ABI version. The Engine is shared by the process and what
    /// it compiled cached per path; neither leaves the driver.
    pub fn from_file(path: &Path, config: Config) -> Result<Self, SetupError> {
        Ok(Self {
            template: instance_pre::load_template(path, config.limits.setup_timeout)?,
            config,
        })
    }

    /// The memory budget opens with the Store, so instantiating the guest and
    /// writing its request count against it as the export call does. The GC
    /// heap's first page is made before the budget opens, a fixed cost like
    /// what the guest binary declares, so a run that filled its budget can
    /// still raise and rescue. A host with no thread or memory for it stops
    /// the run before the guest starts, as instantiating does.
    fn store(&self, wasi: Wasi) -> Result<WtStore<Invocation>, Trap> {
        let engine = load_engine().map_err(|err| Trap::Other(err.to_string()))?;
        let mut store = Invocation::new(wasi)
            .into_store(engine)
            .map_err(|err| Trap::Other(format!("failed to create the Sandbox's store: {err}")))?;
        store.limiter(|state: &mut Invocation| -> &mut dyn ResourceLimiter { state.limiter_mut() });
        store
            .gc_heap_grow(GC_HEAP_PAGE)
            .map_err(|err| Trap::Other(format!("failed to create the Sandbox's GC heap: {err}")))?;
        let declared_size = limiter::declared_size_of(self.template.resources_required());
        store.data().memory_budget().arm(declared_size);
        trap::arm_ticks(&mut store);
        Ok(store)
    }

    /// Run `run` on `store` as the run the caps bound: its deadline and cpu
    /// timeout count from where its wall clock starts, so instantiating the
    /// guest and writing its request count against them as the export call
    /// does, and its tracepoints write to `recorder`. What the run paused for
    /// comes back beside its answer.
    fn run_under_caps<T>(
        &self,
        store: &mut WtStore<Invocation>,
        recorder: Option<Arc<dyn Recorder>>,
        run: impl FnOnce(&mut WtStore<Invocation>) -> T,
    ) -> (T, Pauses) {
        let limits = &self.config.limits;
        let deadline = limits.timeout.map(|limit| Instant::now() + limit);
        sched::run_task(deadline, limits.cpu_timeout, recorder, || {
            store.data_mut().start_wall_clock();
            run(store)
        })
    }

    /// Instantiate the guest in `store`, hand it `request`, and call the
    /// downcall, answering the call's own fault, or its answer read as bytes
    /// or refused. A fault before the call starts is the outer `Err`. Disarm
    /// runs whether the call returns or traps, so the `wall_time` bracket and
    /// the memory budget always close.
    ///
    /// A core module's request is written into its memory before the call
    /// and its answer read out after; a component's cross inside the call,
    /// as wasmtime lowers and lifts them.
    ///
    /// `recorder` closes `instantiate` as the call starts and opens the call as
    /// `sandbox:guest`, handed back for its caller to close once it knows how
    /// the run ended.
    fn downcall(
        &self,
        store: &mut WtStore<Invocation>,
        request: &[u8],
        recorder: Option<(&Arc<dyn Recorder>, Option<SpanId>)>,
    ) -> Result<(Answered, Option<Span>), InvokeError> {
        // Failing to instantiate is an engine fault — a `Trap` — unlike the
        // construction-time probe, whose failure is a `SetupError`.
        let not_instantiated = |e: wasmtime::Error| {
            trap::to_trap(&e).in_step("failed to instantiate the Sandbox runtime")
        };
        let enter_guest = || {
            recorder.and_then(|(recorder, instantiate)| {
                if let Some(instantiate) = instantiate {
                    recorder.exit(instantiate, &[]);
                }
                Span::enter(SANDBOX_GUEST_SPAN, &[])
            })
        };
        match &self.template {
            Template::Module(pre) => {
                let instance = pre
                    .instantiate(store.as_context_mut())
                    .map_err(not_instantiated)?;
                let exports = ModuleExports::resolve(&instance, store.as_context_mut());
                store
                    .data_mut()
                    .set_exports(Exports::Module(exports.clone()));
                let downcall = exports::require(exports.downcall.as_ref())?;
                let (ptr, len) = canonical::write_request(&mut guest_of(store), request)?;
                let guest = enter_guest();
                let result = downcall.call(store.as_context_mut(), (ptr, len));
                disarm_caps(store);
                let answer = result.map(|ret| canonical::read_result(&mut guest_of(store), ret));
                Ok((answer, guest))
            }
            Template::Component(pre) => {
                let instance = pre
                    .instantiate(store.as_context_mut())
                    .map_err(not_instantiated)?;
                let exports = ComponentExports::resolve(&instance, store.as_context_mut());
                store
                    .data_mut()
                    .set_exports(Exports::Component(exports.clone()));
                let downcall = exports::require(exports.downcall.as_ref())?;
                let guest = enter_guest();
                let result = component::call_downcall(downcall, store.as_context_mut(), request);
                disarm_caps(store);
                let answer =
                    result.map(|read| read.map_err(|err| Trap::Other(err.reason("result"))));
                Ok((answer, guest))
            }
        }
    }

    /// Built the same for every `completion`: captures and usage must
    /// survive a trap just as they do an outcome.
    fn snapshot(
        &self,
        store: &WtStore<Invocation>,
        completion: Completion,
        pauses: Pauses,
    ) -> Snapshot {
        let data = store.data();
        Snapshot::new(
            completion,
            Capture::new(data.wasi().stdout_bytes(), self.config.limits.stdout_limit),
            Capture::new(data.wasi().stderr_bytes(), self.config.limits.stderr_limit),
            Usage::new(data.wall_time(), data.memory_budget().peak(), pauses),
        )
    }
}

impl ContractRuntime for Driver {
    /// A fault before the export call is the `Err`; once the call
    /// starts, every fault folds into the Snapshot's `Completion` so
    /// captures and usage survive it. Either way a trap of the run's own
    /// steps is attributed to the memory budget here, so none of them
    /// attributes it; the endpoint attributes a yield's trap where the
    /// service meets it, before the run settles. The handler is only borrowed (see the
    /// trait's safety contract).
    fn invoke(
        &self,
        entry: Entry<'_>,
        preamble: &Preamble,
        handler: Option<Arc<dyn DispatchHandler>>,
        grants: &[Grant],
        recorder: Option<Arc<dyn Recorder>>,
    ) -> Result<Snapshot, InvokeError> {
        let recorder = recorder.as_ref();
        let instantiate = recorder.and_then(|recorder| recorder.enter(INSTANTIATE_SPAN, None, &[]));
        let preamble = endpoint::preamble_bytes(preamble)?;
        let mut entry = entry;
        let process = match &mut entry {
            Entry::Main { argv, pipes } => Some(Process {
                argv: std::mem::take(argv),
                pipes: std::mem::take(pipes),
            }),
            Entry::Eval { .. } | Entry::Run { .. } => None,
        };
        let wasi = Wasi::for_invocation(&self.config, grants, process)?;
        let mut store = self.store(wasi)?;
        store.data_mut().set_preamble(preamble);
        if let Some(handler) = handler {
            store.data_mut().bind_on_dispatch(handler);
        }
        let verb = entry.verb();
        let request = endpoint::request_of(&entry)?;
        let (outcome, pauses) = self.run_under_caps(&mut store, recorder.cloned(), |store| {
            self.downcall(
                store,
                &request,
                recorder.map(|recorder| (recorder, instantiate)),
            )
        });
        let (result, guest) = outcome.map_err(|err| match err {
            InvokeError::Trap(cause) => InvokeError::Trap(snapshot::attributed_trap(
                cause,
                store.data().memory_budget(),
            )),
            other => other,
        })?;
        // WASI's `proc_exit` ends the process rather than faulting it.
        let exit = result
            .as_ref()
            .err()
            .and_then(|e| e.downcast_ref::<I32Exit>())
            .map(|exit| exit.0);
        let read = match result {
            Ok(answer) => answer.and_then(|bytes| endpoint::read_outcome(&bytes)),
            Err(e) => Err(trap::to_trap(&e)),
        };
        let budget = store.data().memory_budget();
        let completion = match (exit, read) {
            (Some(status), _) => Completion::Exit(status),
            (None, Ok(outcome)) => snapshot::completion_of(outcome, budget),
            (None, Err(cause)) => Completion::Trap(snapshot::attributed_trap(cause, budget)),
        };
        if let Some(guest) = guest {
            exit_sandbox_guest_span(guest, &completion, verb);
        }
        Ok(self.snapshot(&store, completion, pauses))
    }

    /// Exactly the profile `Config` requested. `Hermetic` freezes ambient time
    /// and entropy; both profiles wire no ambient filesystem, environment, or network,
    /// and the linker adds only the kobako ABI's `upcall` and `preamble`
    /// beyond that WASI surface.
    fn profile(&self) -> Profile {
        self.config.profile
    }

    /// An outermost Mount becomes a preopen of kobako's own descriptor table,
    /// which answers every preview1 call beneath it; the egress entries become one
    /// network the preview2 sockets reach.
    fn supports(&self, kind: GrantKind) -> bool {
        matches!(kind, GrantKind::Mount | GrantKind::Egress)
    }

    /// Bounded by the same caps as an invocation, on an instance of its
    /// own that no script ever runs on, so what it answers carries
    /// nothing a script could have written.
    fn compile(&self, preamble: &Preamble) -> Option<Vec<Vec<u8>>> {
        let bytes = endpoint::preamble_bytes(preamble).ok()?;
        let request = endpoint::compile_request().ok()?;
        let wasi = Wasi::for_compile(&self.config).ok()?;
        let mut store = self.store(wasi).ok()?;
        store.data_mut().set_preamble(bytes);
        let (outcome, _) = self.run_under_caps(&mut store, None, |store| {
            self.downcall(store, &request, None)
        });
        let (answer, _) = outcome.ok()?;
        let bytes = answer.ok()?.ok()?;
        let reply = endpoint::read_compile_reply(&bytes).ok()?;
        endpoint::compiled_bytecodes(preamble, reply)
    }
}

/// The instance the runtime's host ABI endpoint drives, through `store`.
fn guest_of(store: &mut WtStore<Invocation>) -> ModuleGuest<'_> {
    ModuleGuest(store.as_context_mut())
}

fn disarm_caps(store: &mut WtStore<Invocation>) {
    store.data_mut().stop_wall_clock();
    store.data().memory_budget().disarm();
}
