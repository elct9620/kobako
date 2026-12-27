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
use crate::exports::EntryPoint;
use crate::instance_pre::{self, Template};
use crate::invocation::Invocation;
use crate::wasi::{Process, Wasi};
use crate::{component, limiter, trap};
use kobako_runtime::dispatch::DispatchHandler;
use kobako_runtime::endpoint::{self, INCOMPATIBLE_RUNTIME_MESSAGE};
use kobako_runtime::error::{InvokeError, SetupError, Trap};
use kobako_runtime::grant::{Grant, GrantKind};
use kobako_runtime::profile::Profile;
use kobako_runtime::runtime::{Entry, Runtime as ContractRuntime, SealedPreamble};
use kobako_runtime::sched::{self, Pauses};
use kobako_runtime::snapshot::{self, Completion, Snapshot, Usage, exit_sandbox_guest_span};
use kobako_runtime::trace::{INSTANTIATE_SPAN, Recorder, SANDBOX_GUEST_SPAN, Span, SpanId};
use kobako_transport::envelope::{ErrorRecord, Origin, Outcome, Panic, Preamble, SANDBOX_ERROR};

/// The GC heap a Store makes before its memory budget opens.
const GC_HEAP_PAGE: u64 = 64 * 1024;

/// How entering the guest ended: the call's own fault or exit, or the answer
/// a downcall returned, read as bytes or refused.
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
    /// Load the Guest Binary at `path`, a component or a core module wrapped
    /// into one, and verify its ABI version. The Engine is shared by the process and what
    /// it compiled cached per path; neither leaves the driver. A relative path
    /// names a file of the working directory it is given in, so it is cached
    /// as the absolute path that then stands for it.
    pub fn from_file(path: &Path, config: Config) -> Result<Self, SetupError> {
        // An empty path has no absolute one, and names no file either way.
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        Ok(Self {
            template: instance_pre::load_template(&path, config.limits.setup_timeout)?,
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
        let declared_size =
            limiter::declared_size_of(self.template.pre.component().resources_required());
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

    /// Instantiate the guest in `store` and enter it: by the downcall with
    /// `request`, answering the call's own fault, or its answer read as bytes
    /// or refused; or by a command's `run`, which takes no request and ends in
    /// an exit or a fault. A fault before the call starts is the outer `Err`. Disarm
    /// runs whether the call returns or traps, so the `wall_time` bracket and
    /// the memory budget always close. The request and the answer cross
    /// inside the call, as wasmtime lowers and lifts them.
    ///
    /// `recorder` closes `instantiate` as the call starts and opens the call as
    /// `sandbox:guest`, handed back for its caller to close once it knows how
    /// the run ended.
    fn enter_guest(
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
        let open_guest_span = || {
            recorder.and_then(|(recorder, instantiate)| {
                if let Some(instantiate) = instantiate {
                    recorder.exit(instantiate, &[]);
                }
                Span::enter(SANDBOX_GUEST_SPAN, &[])
            })
        };
        let instance = self
            .template
            .pre
            .instantiate(store.as_context_mut())
            .map_err(not_instantiated)?;
        let entry_point = EntryPoint::resolve(&instance, store.as_context_mut())
            .ok_or_else(|| Trap::Other(INCOMPATIBLE_RUNTIME_MESSAGE.to_string()))?;
        store.data_mut().set_entry_point(entry_point.clone());
        let guest = open_guest_span();
        let result = match entry_point {
            EntryPoint::Downcall(downcall) => {
                component::call_downcall(&downcall, store.as_context_mut(), request)
            }
            EntryPoint::Run(run) => Err(component::call_run(&run, store.as_context_mut())),
        };
        disarm_caps(store);
        let answer = result.map(|read| read.map_err(|err| Trap::Other(err.reason("result"))));
        Ok((answer, guest))
    }

    /// What an invocation answers without starting the guest, for one this
    /// Guest Binary cannot answer itself; `None` where it can.
    fn refusal_of(&self, entry: &Entry, preamble: &SealedPreamble) -> Option<Outcome> {
        if self.template.is_command && !matches!(entry, Entry::Main { .. }) {
            return Some(Outcome::Panic(Panic {
                origin: Origin::Sandbox,
                error: ErrorRecord {
                    name: SANDBOX_ERROR.into(),
                    message: format!(
                        "the Guest Binary is a command, which #{} cannot run; start it with #open",
                        entry.verb()
                    ),
                    backtrace: Vec::new(),
                },
                available: Vec::new(),
            }));
        }
        if self.template.imports_preamble {
            return None;
        }
        preamble.unread_refusal()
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
            data.wasi().stdout_capture(),
            data.wasi().stderr_capture(),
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
        entry: Entry,
        preamble: &SealedPreamble,
        handler: Option<Arc<dyn DispatchHandler>>,
        grants: &[Grant],
        recorder: Option<Arc<dyn Recorder>>,
    ) -> Result<Snapshot, InvokeError> {
        if let Some(refusal) = self.refusal_of(&entry, preamble) {
            return Ok(Snapshot::unstarted(refusal));
        }
        let recorder = recorder.as_ref();
        let instantiate = recorder.and_then(|recorder| recorder.enter(INSTANTIATE_SPAN, None, &[]));
        let preamble = preamble.bytes()?;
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
            self.enter_guest(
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
        // `wasi:cli/exit` ends the process rather than faulting it.
        let exit = result
            .as_ref()
            .err()
            .and_then(|e| e.downcast_ref::<I32Exit>())
            .map(|exit| exit.0);
        let read = match result {
            Ok(answer) => answer.and_then(endpoint::read_outcome),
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

    /// An outermost Mount becomes a preopen of the `wasi:filesystem` host,
    /// which answers every call beneath it; the egress entries become one
    /// network the `wasi:sockets` host reaches.
    fn supports(&self, kind: GrantKind) -> bool {
        matches!(kind, GrantKind::Mount | GrantKind::Egress)
    }

    /// Bounded by the same caps as an invocation, on an instance of its
    /// own that no script ever runs on, so what it answers carries
    /// nothing a script could have written. A command compiles nothing, and
    /// entering it would run it.
    fn compile(&self, preamble: &Preamble) -> Option<Vec<Vec<u8>>> {
        if self.template.is_command {
            return None;
        }
        let bytes = Arc::from(endpoint::preamble_bytes(preamble).ok()?);
        let request = endpoint::compile_request().ok()?;
        let wasi = Wasi::for_compile(&self.config).ok()?;
        let mut store = self.store(wasi).ok()?;
        store.data_mut().set_preamble(bytes);
        let (outcome, _) = self.run_under_caps(&mut store, None, |store| {
            self.enter_guest(store, &request, None)
        });
        let (answer, _) = outcome.ok()?;
        let bytes = answer.ok()?.ok()?;
        let reply = endpoint::read_compile_reply(&bytes).ok()?;
        endpoint::compiled_bytecodes(preamble, reply)
    }
}

fn disarm_caps(store: &mut WtStore<Invocation>) {
    store.data_mut().stop_wall_clock();
    store.data().memory_budget().disarm();
}
