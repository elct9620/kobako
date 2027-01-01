//! Engine-neutral host runtime contract.
//!
//! The contract a wasm engine must satisfy to drive a kobako guest: take a
//! per-invocation entry plus its Preamble, run one invocation on a
//! fresh instance, and return the observable `Snapshot` — `Ok` once the
//! invocation is answered, `Err` when it never started. Nothing here
//! mentions `magnus` or a Ruby type — a frontend supplies the dispatch
//! handler, the contract only borrows it.

use std::sync::Arc;

use kobako_transport::envelope::{DowncallMessage, Flag, Outcome, Preamble};

use crate::dispatch::DispatchHandler;
use crate::endpoint;
use crate::error::{InvokeError, Trap};
use crate::grant::{Grant, GrantKind};
use crate::profile::Profile;
use crate::snapshot::Snapshot;
use crate::trace::{self, Key, Recorder, Value};

/// The program name a process run hands the guest ahead of its arguments,
/// as `execve` passes a process its own as `argv[0]`; the guest names its
/// own messages with it, as `ruby` does.
pub const PROGRAM_NAME: &str = "kobako";

/// The per-invocation entry: a one-shot mruby source (`Eval`), an
/// entrypoint and its payload (`Run`), or the guest run as a process from
/// its arguments (`Main`). Each rides alongside the Sandbox's
/// `Preamble`. An eval or a run is the downcall the guest is handed, its
/// source or payload copied once by the frontend straight after the header
/// the transport wrote, so the runtime sends it as it is.
///
/// Closed rather than `#[non_exhaustive]`: each arm is an invocation the
/// downcall carries under its own tag, and a runtime that has not
/// learned a new one should fail to compile rather than fall into a
/// wildcard.
pub enum Entry {
    Eval {
        request: DowncallMessage,
    },
    Run {
        request: DowncallMessage,
    },
    /// `argv` reaches the guest through WASI's arguments, after
    /// `PROGRAM_NAME`, as `execve` hands a process its own.
    Main {
        argv: Vec<String>,
        pipes: ChildPipes,
    },
}

/// The frontend verb `Entry::Main` answers, whose process status a guest's
/// exit is rather than its failure.
pub(crate) const PROCESS_VERB: &str = "open";

impl Entry {
    /// An eval of the source `source` writes.
    pub fn eval(source: impl FnOnce(&mut Vec<u8>)) -> Self {
        Self::Eval {
            request: DowncallMessage::eval(source),
        }
    }

    /// A run of `entrypoint` with the payload `payload` writes. An
    /// entrypoint the downcall cannot frame is past the message cap, and
    /// fails as a message past it does.
    pub fn run(entrypoint: &str, payload: impl FnOnce(&mut Vec<u8>)) -> Result<Self, Trap> {
        DowncallMessage::run(entrypoint, payload)
            .map(|request| Self::Run { request })
            .map_err(endpoint::unframeable)
    }

    /// The frontend verb this entry answers, as a failure names it.
    pub fn verb(&self) -> &'static str {
        match self {
            Self::Eval { .. } => "eval",
            Self::Run { .. } => "run",
            Self::Main { .. } => PROCESS_VERB,
        }
    }

    /// What a root entry recording content carries of this entry: an
    /// evaluation's source, a run's arguments in wire bytes, or a process's
    /// argv.
    pub fn content(&self) -> (Key, Value) {
        match self {
            Self::Eval { request } => trace::source_field(request.body()),
            Self::Run { request } => trace::wire_field(trace::ARGUMENTS, request.body()),
            Self::Main { argv, .. } => trace::argv_field(argv),
        }
    }
}

/// The standard streams a process run stands on, as a parent hands a child
/// the ends of its pipes and std's `ChildPipes` names the three. Each given
/// end is a host pipe whose far end the Host App holds; standard input
/// given none reads its end at once, and an output given none is captured,
/// as `eval`'s is. `filesystem::child_pipe` makes such a pipe; on Windows a
/// given end must be open for overlapped I/O, and the run refuses any other.
#[derive(Debug, Default)]
pub struct ChildPipes {
    pub stdin: Option<std::io::PipeReader>,
    pub stdout: Option<std::io::PipeWriter>,
    pub stderr: Option<std::io::PipeWriter>,
}

/// A Preamble encoded once, when a Sandbox's registration closes, and sent
/// as it is by every invocation after. One past the message cap has none, so
/// each invocation fails before anything runs.
#[derive(Debug, Clone)]
pub struct SealedPreamble {
    bytes: Option<Arc<[u8]>>,
    critical_flag: Option<Arc<Flag>>,
}

impl SealedPreamble {
    pub fn new(preamble: &Preamble) -> Self {
        SealedPreamble {
            bytes: endpoint::preamble_bytes(preamble).ok().map(Arc::from),
            critical_flag: preamble
                .flags
                .iter()
                .find(|flag| flag.critical)
                .cloned()
                .map(Arc::new),
        }
    }

    /// What an invocation answers when its guest never asks for this
    /// Preamble: such a guest would drop a critical flag in silence, so the
    /// runtime refuses in its place, before the guest starts. `None` where no
    /// flag is critical.
    pub fn unread_refusal(&self) -> Option<Outcome> {
        self.critical_flag
            .as_ref()
            .map(|flag| Outcome::Panic(flag.unsupported_panic()))
    }

    /// The bytes an invocation hands the guest, shared rather than copied;
    /// past the cap, a failure naming what the Preamble holds, since no
    /// argument of the invocation is too large.
    pub fn bytes(&self) -> Result<Arc<[u8]>, Trap> {
        self.bytes
            .clone()
            .ok_or_else(|| Trap::Other(endpoint::OVERSIZED_PREAMBLE_MESSAGE.to_owned()))
    }
}

/// Engine-neutral runtime: drives one guest invocation on a fresh instance
/// and returns its observable `Snapshot`. `Ok` means the guest export ran,
/// or the runtime answered for a guest that cannot — the `Snapshot` carries
/// the completion (outcome or trap), captures, and usage uniformly; `Err`
/// means the invocation never started.
///
/// Safety contract for `handler`: the runtime only *borrows* the handler
/// for the duration of `invoke` and never roots it. A frontend whose
/// handler references a GC-managed object (e.g. a Ruby `Proc`) must keep
/// that object alive — and, under a moving GC, pinned — for the whole call;
/// the runtime itself touches no frontend value.
pub trait Runtime {
    /// `grants` are this Invocation's, each of a kind `supports` declared;
    /// the runtime presents them to the guest and keeps none afterwards.
    ///
    /// A guest importing no `preamble` cannot judge the flags set for it, so
    /// before starting one a runtime answers with the Preamble's
    /// `unread_refusal`, where it has one. A guest that imports `preamble`
    /// judges them itself.
    ///
    /// `recorder` is where this run's tracepoints write, `None` when the
    /// frontend left the run out of its sample. Every runtime writes
    /// `sandbox:instantiate`, from entering `invoke` to calling the export, and
    /// `sandbox:guest`, while the export runs until its answer is read, so a
    /// span tree reads the same whichever engine drove it. An invocation
    /// answered before its guest starts writes neither.
    fn invoke(
        &self,
        entry: Entry,
        preamble: &SealedPreamble,
        handler: Option<Arc<dyn DispatchHandler>>,
        grants: &[Grant],
        recorder: Option<Arc<dyn Recorder>>,
    ) -> Result<Snapshot, InvokeError>;

    /// Whether this runtime presents a Grant of `kind` to the guest. A
    /// frontend refuses to register one it does not, before any guest runs.
    /// The default supports none, so an engine that has not learned Grants
    /// still serves every invocation without one.
    fn supports(&self, _kind: GrantKind) -> bool {
        false
    }

    /// The isolation profile this runtime provides. Deliberately
    /// without a default: every engine states its profile explicitly,
    /// and a frontend refuses construction when the declaration falls
    /// below the floor its host application requested.
    fn profile(&self) -> Profile;

    /// The bytecode of the Preamble's source Snippets, one per snippet in
    /// order, compiled on a fresh instance that runs none of them. A
    /// frontend hands over the Preamble an invocation sends and replays the
    /// answer in its place, so every invocation after skips the compiler.
    /// `None` whenever there is nothing to replay, an answer that would
    /// carry that Preamble past the payload cap included: the frontend
    /// keeps the source. The default compiles nothing, so an engine that
    /// does not offer it still serves every invocation.
    fn compile(&self, _preamble: &Preamble) -> Option<Vec<Vec<u8>>> {
        None
    }
}
