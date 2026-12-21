//! `Execution` — the frozen record of one Sandbox invocation.
//!
//! The Rust counterpart of the Ruby gem's `Kobako::Execution`: any
//! invocation that reached the guest produces one, carrying the run's
//! output captures, resource `usage`, and the guest-level `outcome` —
//! the decoded value, or the taxonomy `Error` a guest failure or trap
//! attributes to. `eval` and `run` return it, and `ExitStatus` carries it,
//! whenever a run started; a run that never started (setup, seal, or a host
//! pre-flight refusal) is the outer `Err` and has no Execution.
//!
//! Two divergences from the Ruby frontend are deliberate, not
//! oversights. Ruby raises on guest failure and hangs the same frozen
//! Execution off the exception; the SDK keeps the failure a value, and
//! `payload` / `value` return a `Result` so a caller that only wants the
//! value cannot silently pass over a guest failure — the footgun
//! `std::process::Output`'s ignorable `status` is known for.
//! And where Ruby eagerly restores a result Handle to its host object
//! during decode, the SDK resolves lazily through `resolve`, so the wire
//! `Value::Handle` stays inspectable and the host object is recovered on
//! demand.

use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use kobako_runtime::snapshot::Capture;
use kobako_runtime::trace::{Event, Trace};
// The observables the contract already expresses frontend-free: `usage`
// returns this type, so it is re-exported from here rather than restated.
use kobako_runtime::snapshot::unsupported_failure;
pub use kobako_runtime::snapshot::{Delay, Delays, Usage};
use kobako_transport::envelope::{
    OkValue, Origin, Outcome, Panic, BYTECODE_ERROR, UNSUPPORTED_FLAG_ERROR,
};

use crate::error::{Error, Failure};
use crate::handles::{HandleTable, Handles};
use crate::receiver::Receiver;

/// The `Sandbox` method that ran an invocation, so a reader takes its value
/// as what that method answers, as a process's exit status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Verb {
    Eval,
    Run,
    Open,
}

impl Verb {
    /// The verb `entry` is run by.
    pub(crate) fn of(entry: &kobako_runtime::runtime::Entry<'_>) -> Self {
        use kobako_runtime::runtime::Entry;
        match entry {
            Entry::Eval { .. } => Self::Eval,
            Entry::Run { .. } => Self::Run,
            Entry::Main { .. } => Self::Open,
        }
    }
}

/// The frozen result of one `eval`, `run`, or `open`: the guest-level `outcome`
/// plus the run's captures, `usage`, and the Handle table its result
/// resolves against. Owned by the caller and independent of the
/// `Sandbox`, so it survives concurrent invocations unchanged.
pub struct Execution {
    verb: Verb,
    outcome: Result<OkValue, Error>,
    // Reached through `resolve`, which takes the id the outcome carried:
    // finding that id is the schema's job, reaching the object is not.
    handles: Arc<Mutex<HandleTable>>,
    stdout: Capture,
    stderr: Capture,
    usage: Usage,
    trace: Option<Trace>,
}

impl Execution {
    /// `captures` is the run's stdout and stderr, in that order; `trace` its
    /// trace, `None` for a run left out of the sample.
    pub(crate) fn new(
        verb: Verb,
        outcome: Result<OkValue, Error>,
        handles: Arc<Mutex<HandleTable>>,
        (stdout, stderr): (Capture, Capture),
        usage: Usage,
        trace: Option<Trace>,
    ) -> Self {
        Execution {
            verb,
            outcome,
            handles,
            stdout,
            stderr,
            usage,
            trace,
        }
    }

    /// The `Sandbox` method that ran it.
    pub fn verb(&self) -> Verb {
        self.verb
    }

    /// The run's events, oldest first; `None` for a run its Sandbox's
    /// `sample_rate` left out, which records nothing.
    pub fn events(&self) -> Option<&[Event]> {
        self.trace.as_ref().map(|trace| trace.events.as_slice())
    }

    /// How many events the run could not keep: each entry past its trace's
    /// room, counted once for it and its exit, and each guest exit the trace
    /// refused. A span kept without some fields says so on its own exit;
    /// `None` for a run left out of the sample.
    pub fn dropped_events(&self) -> Option<usize> {
        self.trace.as_ref().map(|trace| trace.dropped_events)
    }

    /// The wall-clock time each `Event::time` counts from; `None` for a run
    /// left out of the sample.
    pub fn started_at(&self) -> Option<SystemTime> {
        self.trace.as_ref().map(|trace| trace.started_at)
    }

    /// The guest-level outcome: `Ok` is the payload bytes, `Err` the
    /// attribution of a guest failure or trap. The captures and `usage` stay
    /// readable on either arm.
    ///
    /// Bytes because the payload's schema is the host's own: a host whose
    /// Receivers speak another schema decodes its result itself.
    pub fn payload(&self) -> Result<&[u8], &Error> {
        self.outcome.as_deref()
    }

    /// Resolve a Handle id this run's result carried to the live host
    /// object it stands for; `None` for an id the invocation never
    /// issued. The table lives as long as the Execution, so a resolved
    /// object outlives the invocation that produced it. Upcast the `Arc`
    /// to `Arc<dyn Any + Send + Sync>` and `downcast` to recover the
    /// concrete receiver type.
    pub fn resolve(&self, id: u32) -> Option<Arc<dyn Receiver>> {
        Handles::new(&self.handles).resolve(id)
    }

    /// Bytes the guest wrote to `$stdout` during this run; empty for a
    /// stdout the Host App piped, as `std::process::Output` leaves it.
    pub fn stdout(&self) -> &[u8] {
        &self.stdout.bytes
    }

    /// Bytes the guest wrote to `$stderr` during this run; empty for a
    /// stderr the Host App piped.
    pub fn stderr(&self) -> &[u8] {
        &self.stderr.bytes
    }

    /// Whether the stdout cap clipped this run's output.
    pub fn stdout_truncated(&self) -> bool {
        self.stdout.truncated
    }

    /// Whether the stderr cap clipped this run's output.
    pub fn stderr_truncated(&self) -> bool {
        self.stderr.truncated
    }

    /// Resource usage of this run.
    pub fn usage(&self) -> Usage {
        self.usage
    }
}

impl fmt::Debug for Execution {
    /// The outcome and capture sizes — enough to see what a run produced
    /// without dumping capture bytes or the opaque Handle table.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Execution")
            .field("outcome", &self.outcome)
            .field("stdout_len", &self.stdout.bytes.len())
            .field("stderr_len", &self.stderr.bytes.len())
            .field("wall_time", &self.usage.wall_time)
            .field("memory_peak", &self.usage.memory_peak)
            .finish()
    }
}

/// Reads no payload byte, so attribution works for a host whose Receivers
/// speak a schema this crate does not know. The Ruby gem's
/// `Kobako::Outcome` is its twin, so both frontends reading the same
/// Outcome reach the same variant. `verb` names the invocation, so an
/// unsupported one says which operation the Guest Binary lacks.
pub(crate) fn classify(outcome: Outcome, verb: &str) -> Result<OkValue, Error> {
    match outcome {
        Outcome::Ok(payload) => Ok(payload),
        Outcome::Panic(panic) => Err(classify_panic(panic)),
        // The Guest Binary answered rather than broke, so the failure is
        // the Sandbox's, worded by the host as for a yield it does not serve.
        Outcome::Unsupported(_) => {
            let failure = unsupported_failure(verb);
            Err(Error::Sandbox(Box::new(Failure::host(
                &failure.class,
                failure.message,
            ))))
        }
    }
}

/// Every field is typed at the envelope, so classifying a Panic reads no
/// payload byte and cannot fail.
fn classify_panic(panic: Panic) -> Error {
    let from_service = panic.origin == Origin::Service;
    let failure = Box::new(Failure {
        name: panic.error.name,
        message: panic.error.message,
        backtrace: panic.error.backtrace,
        available: panic.available,
        diagnostic: None,
    });
    if from_service {
        Error::Service(failure)
    } else if failure.name == BYTECODE_ERROR {
        Error::Bytecode(failure)
    } else if failure.name == UNSUPPORTED_FLAG_ERROR {
        Error::UnsupportedFlag(failure)
    } else {
        Error::Sandbox(failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receiver::AnswersNothing;

    /// An Execution whose table already holds `object`, paired with the
    /// id that invocation issued for it.
    fn hold_in_execution(object: Arc<dyn Receiver>) -> (Execution, u32) {
        let table = Arc::new(Mutex::new(HandleTable::default()));
        let id = table
            .lock()
            .expect("a fresh table mutex is never poisoned")
            .alloc(object)
            .expect("the first id is far below the cap");
        let execution = Execution::new(
            Verb::Eval,
            Ok(Vec::new().into()),
            table,
            (Capture::default(), Capture::default()),
            Usage::default(),
            None,
        );
        (execution, id)
    }

    // @behavior T-010
    #[test]
    fn resolve_recovers_the_object_the_outcome_handle_id_stands_for() {
        let object: Arc<dyn Receiver> = Arc::new(AnswersNothing);
        let (execution, id) = hold_in_execution(object.clone());

        let resolved = execution.resolve(id).expect("the invocation issued id");

        assert!(
            Arc::ptr_eq(&resolved, &object),
            "a Handle id read out of an outcome through Execution::resolve must \
             yield the very object the invocation bound to it"
        );
    }

    // @behavior T-017
    #[test]
    fn resolve_refuses_an_id_the_invocation_never_issued() {
        let (execution, id) = hold_in_execution(Arc::new(AnswersNothing));

        assert!(
            execution.resolve(id + 1).is_none(),
            "an unissued id through Execution::resolve must resolve to nothing, \
             so a corrupted outcome reaches no host object"
        );
    }
}

#[cfg(test)]
mod classify_tests {
    use kobako_transport::envelope::ErrorRecord;

    use super::*;

    fn panic_outcome(origin: Origin, name: &str) -> Outcome {
        Outcome::Panic(Panic {
            origin,
            error: ErrorRecord {
                name: name.into(),
                message: "boom".into(),
                backtrace: Vec::new(),
            },
            available: Vec::new(),
        })
    }

    // @behavior OC-006
    #[test]
    fn the_ok_arm_yields_the_payload_bytes_it_carried() {
        assert_eq!(
            *classify(Outcome::Ok(vec![0x2a].into()), "eval").unwrap(),
            [0x2a],
            "an ok arm through classify must hand back its payload bytes untouched, \
             since attribution reads no payload byte"
        );
    }

    // @behavior OC-008
    #[test]
    fn service_origin_panic_becomes_service_error() {
        let result = classify(
            panic_outcome(Origin::Service, "Kobako::ServiceError"),
            "eval",
        );
        assert!(matches!(result, Err(Error::Service(f)) if f.message == "boom"));
    }

    // @behavior OC-013
    #[test]
    fn bytecode_class_panic_becomes_bytecode_error() {
        let result = classify(
            panic_outcome(Origin::Sandbox, "Kobako::BytecodeError"),
            "eval",
        );
        assert!(matches!(result, Err(Error::Bytecode(_))));
    }

    // @behavior OC-009
    #[test]
    fn sandbox_origin_panic_becomes_sandbox_error() {
        let result = classify(panic_outcome(Origin::Sandbox, "RuntimeError"), "eval");
        assert!(matches!(result, Err(Error::Sandbox(f)) if f.name == "RuntimeError"));
    }

    // @behavior OC-052
    #[test]
    fn an_unsupported_invocation_becomes_sandbox_error() {
        let result = classify(
            Outcome::Unsupported(kobako_transport::envelope::Unsupported::new("no")),
            "run",
        );
        assert!(
            matches!(result, Err(Error::Sandbox(ref f)) if f.message.contains("#run")),
            "an Outcome answered as unsupported through classify must be the Sandbox's \
             failure naming the invocation, got {result:?}"
        );
    }

    // An unresolved entrypoint reaches the caller with the names it
    // could have been, matching what the Ruby frontend exposes as
    // `#available` on its own subclass.
    // @behavior OC-014
    #[test]
    fn an_unresolved_entrypoint_carries_the_names_it_could_have_been() {
        let outcome = Outcome::Panic(Panic {
            origin: Origin::Sandbox,
            error: ErrorRecord {
                name: "Kobako::UndefinedEntrypointError".into(),
                message: "undefined entrypoint: Wrker".into(),
                backtrace: Vec::new(),
            },
            available: vec!["Worker".into(), "Helper".into()],
        });
        let result = classify(outcome, "run");
        assert!(
            matches!(result, Err(Error::Sandbox(ref f)) if f.available == ["Worker", "Helper"]),
            "an unresolved entrypoint must reach the caller with its correction, got {result:?}"
        );
    }
}
