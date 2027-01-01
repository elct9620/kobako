//! Engine-neutral, frontend-free per-invocation observable bundle.
//!
//! The observables of a single guest invocation, expressed without any
//! frontend type and uniform across success and trap: how the invocation
//! completed, the two captured output channels, and the resource usage.
//! A `Snapshot` exists iff the guest export ran — a failure to even start
//! the invocation comes back as the `Err` of `invoke` instead.
//!
//! `Usage` and `Capture` are shared with the tier above rather than
//! translated at its boundary: what they carry is already frontend-free,
//! so the Rust host SDK re-exports these types themselves.

use std::time::Duration;

use crate::dispatch::Exception;
use crate::error::Trap;
use crate::filesystem::PipeInodeInfo;
use crate::memcg::MemoryBudget;
use crate::runtime::PROCESS_VERB;
use crate::sched::{Pauses, Resource};
use crate::trace::{self, EXCEPTION, Key, RESULT, STDERR, STDOUT, Span, Value};
use kobako_transport::envelope::{NO_MEMORY_ERROR, Outcome, SANDBOX_ERROR};

/// One captured output channel: the bytes the guest wrote (already clipped
/// to the channel's cap) and whether the cap was reached. `Default` is the
/// pre-invocation sentinel — no bytes, cap not reached — shared by every
/// frontend's before-first-invocation readout.
#[derive(Default)]
#[non_exhaustive]
pub struct Capture {
    pub bytes: Vec<u8>,
    pub truncated: bool,
}

impl Capture {
    /// What a channel's pipe kept: the bytes that fit its cap, marked when a
    /// write passed it, so the mark and the guest's EPIPE answer one write.
    /// The bytes are taken out of the pipe, which a run reads once it is
    /// over.
    pub fn of(pipe: &PipeInodeInfo) -> Self {
        Self {
            bytes: pipe.take_contents(),
            truncated: pipe.overflowed(),
        }
    }

    /// The room a channel's pipe takes for `limit`: the limit itself, or no
    /// bound without one.
    pub fn pipe_capacity_of(limit: Option<usize>) -> usize {
        limit.unwrap_or(usize::MAX)
    }
}

/// How the guest invocation completed: `Outcome` is the result the guest
/// left, already framed; `Exit` is the status the guest ended its own
/// process with, through WASI's `proc_exit`; `Trap` is an engine fault after
/// the export call started. `Exit` and `Trap` are kept as values so the rest
/// of the `Snapshot` survives them.
///
/// A guest that returned without an Outcome the envelope can frame —
/// nothing written included — ends as a `Trap`: with no record to read,
/// there is nothing a frontend could attribute.
///
/// Closed rather than `#[non_exhaustive]`: an invocation returns a result,
/// ends its process, or faults, as WASI's `proc_exit` ends a process
/// without a fault, and there is no fourth way for one to end. A wildcard
/// would only hide a frontend that had not been told otherwise.
pub enum Completion {
    Outcome(Outcome),
    Exit(i32),
    Trap(Trap),
}

/// `trap` ending a run, as `budget` attributes it: once the budget refused a
/// growth, a run ending as `Trap::Other` failed for want of the room, as an
/// allocator with none traps or a GC heap allocation fails. Its deadline, its
/// cpu timeout, and the host ending it keep their own traps, since none of
/// them failed for want of the room. The refusal is recorded as memcg
/// records `memory.events`, but the rule is kobako's own: a service manager
/// blames a unit's memory limit only for a kill it counted, and kobako kills
/// nothing.
pub fn attributed_trap(trap: Trap, budget: &MemoryBudget) -> Trap {
    match (budget.refusal(), trap) {
        (Some(refusal), Trap::Other(_)) => Trap::MemoryLimit(refusal.to_string()),
        (_, trap) => trap,
    }
}

/// What `outcome` completes a run as: a guest that ended raising
/// `NoMemoryError` after `budget` refused a growth failed as the budget's,
/// while one that collected and went on answers its own outcome.
pub fn completion_of(outcome: Outcome, budget: &MemoryBudget) -> Completion {
    match (&outcome, budget.refusal()) {
        (Outcome::Panic(panic), Some(refusal)) if panic.error.name == NO_MEMORY_ERROR => {
            Completion::Trap(Trap::MemoryLimit(refusal.to_string()))
        }
        _ => Completion::Outcome(outcome),
    }
}

/// What a span the run `outcome` ends closes with, so the root and the
/// `sandbox:guest` span record the same failure: the one it ends the
/// frontend's `verb` with, by the class and message it raises. That is the
/// guest's `Panic` as the guest named it, or, for an operation the guest
/// binary does not serve, the sandbox's failure worded by the host; nothing
/// for an `Outcome` that answered.
fn exit_of(outcome: &Outcome, verb: &str) -> Vec<(Key, Value)> {
    let failure = match outcome {
        Outcome::Ok(_) => return Vec::new(),
        Outcome::Panic(panic) => {
            Exception::new(panic.error.name.as_str(), panic.error.message.as_str())
        }
        Outcome::Unsupported(_) => unsupported_failure(verb),
    };
    vec![(EXCEPTION, Value::from(&failure))]
}

/// The class a guest ending its own process raises from a verb that
/// answers a value. Never on the wire: the host names it.
pub const EXIT_ERROR: &str = "Kobako::ExitError";

/// The failure a guest ending its own process with `status` ends the
/// frontend's `verb` with: none for the process verb, whose status it is,
/// and the exit for a verb that answers a value.
pub fn exit_failure(status: i32, verb: &str) -> Option<Exception> {
    (verb != PROCESS_VERB).then(|| Exception::new(EXIT_ERROR, exit_message(status)))
}

/// How a frontend words a guest ending its own process with `status`.
pub fn exit_message(status: i32) -> String {
    format!("the guest exited with status {status}")
}

/// What a span a run ending with `completion` closes with, so the root and
/// the `sandbox:guest` span record the same failure: as `exit_of` says for
/// an Outcome, and as `exit_failure` says for an exit. A trap has none of
/// its own, since it ends the run around it.
pub fn completion_exit_of(completion: &Completion, verb: &str) -> Option<Vec<(Key, Value)>> {
    match completion {
        Completion::Outcome(outcome) => Some(exit_of(outcome, verb)),
        Completion::Exit(status) => Some(
            exit_failure(*status, verb)
                .map(|failure| vec![(EXCEPTION, Value::from(&failure))])
                .unwrap_or_default(),
        ),
        Completion::Trap(_) => None,
    }
}

/// Close the `sandbox:guest` span with how its run ended, so every runtime
/// ends it alike: as `completion_exit_of` says, or forced, as a trap ends
/// the run around it.
pub fn exit_sandbox_guest_span(span: Span, completion: &Completion, verb: &str) {
    match completion_exit_of(completion, verb) {
        Some(exit) => span.exit(&exit),
        None => drop(span),
    }
}

/// The sandbox's failure for a `verb` the guest binary does not serve,
/// worded by the host, which knows the verb where the guest knows only a tag.
pub fn unsupported_failure(verb: &str) -> Exception {
    Exception::new(
        SANDBOX_ERROR,
        format!(
            "the Sandbox runtime does not support #{verb}; \
             rebuild it against the kobako version in use"
        ),
    )
}

/// What one guest invocation consumed, as Linux's `rusage` reports a task.
/// `wall_time` is the seconds from setting the guest up to its export call
/// returning, the span the deadline covers. `cpu_time` is the seconds of that
/// span the guest ran, with kobako's work for it; it adds up wall time, so a
/// thread the OS put aside still counts. The rest of `wall_time` is a pause,
/// and `delays` names the resource each pause waited on, as Linux's delay
/// accounting does; a guest's own sleep and the host's code wait on none.
/// `memory_peak` is the most `memory_limit` counted at once, in bytes: the
/// guest's growth past the entry-time baseline, never past the limit.
/// `Default` (all zeros) is the pre-invocation sentinel.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Usage {
    pub wall_time: f64,
    pub cpu_time: f64,
    pub memory_peak: usize,
    pub delays: Delays,
}

impl Usage {
    /// The usage of an invocation that spent `wall_time` and paused for
    /// `pauses` within it, its memory peaking at `memory_peak`.
    pub fn new(wall_time: Duration, memory_peak: usize, pauses: Pauses) -> Self {
        Self {
            wall_time: wall_time.as_secs_f64(),
            cpu_time: wall_time.saturating_sub(pauses.total).as_secs_f64(),
            memory_peak,
            delays: pauses.delays,
        }
    }
}

/// The waits one invocation spent on each resource, as Linux's taskstats
/// keeps a count and a total for each delay.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Delays {
    /// Waits on a descriptor: a socket, a pipe, an HTTP exchange, a lookup.
    pub io: Delay,
    /// Waits on a lock another run holds.
    pub lock: Delay,
}

/// How many waits one resource took, and their total seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Delay {
    pub count: u64,
    pub total: f64,
}

impl Delays {
    /// Count one more wait on `resource` that took `took`.
    pub(crate) fn add(&mut self, resource: Resource, took: Duration) {
        match resource {
            Resource::Io => self.io.add(took),
            Resource::Lock => self.lock.add(took),
        }
    }
}

impl Delay {
    /// Count one more wait that took `took`.
    pub(crate) fn add(&mut self, took: Duration) {
        self.count += 1;
        self.total += took.as_secs_f64();
    }
}

/// The observables of one guest invocation, uniform across completion
/// kinds: captures and usage are collected on trap and outcome alike.
/// What a frontend exposes from the trap path is its own contract
/// decision.
#[non_exhaustive]
pub struct Snapshot {
    pub completion: Completion,
    pub stdout: Capture,
    pub stderr: Capture,
    pub usage: Usage,
}

impl Snapshot {
    /// What an engine hands back from one invocation.
    pub fn new(completion: Completion, stdout: Capture, stderr: Capture, usage: Usage) -> Self {
        Self {
            completion,
            stdout,
            stderr,
            usage,
        }
    }

    /// What an engine hands back from an invocation it answered with
    /// `outcome` before the guest started: nothing captured, nothing used.
    pub fn from_outcome(outcome: Outcome) -> Self {
        Self::new(
            Completion::Outcome(outcome),
            Capture::default(),
            Capture::default(),
            Usage::default(),
        )
    }

    /// What a root exit recording content carries of the run: the value it
    /// answered, in wire bytes, and what the guest wrote to each channel.
    pub fn content(&self) -> Vec<(Key, Value)> {
        let result = match &self.completion {
            Completion::Outcome(Outcome::Ok(bytes)) => Some(trace::wire_field(RESULT, bytes)),
            _ => None,
        };
        result
            .into_iter()
            .chain(trace::output_field(STDOUT, &self.stdout.bytes))
            .chain(trace::output_field(STDERR, &self.stderr.bytes))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    //! Channel-agnostic, a function of `limit` rather than of which channel,
    //! so a regression that breaks one channel cannot slip past.
    use std::sync::Arc;

    use super::{Capture, Pauses, Usage, attributed_trap};
    use crate::error::Trap;
    use crate::filesystem::{PipeInodeInfo, create_pipe_files};
    use crate::memcg::MemoryBudget;
    use crate::sched::FatalSignal;
    use std::time::Duration;

    // An interrupt and an abandonment are the one signal the scenario runs.
    // @behavior S-311
    #[test]
    fn a_run_the_host_ends_keeps_its_trap_past_a_refused_growth() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(0);
        assert!(budget.charge_growth(2 << 20).is_err());
        let traps = [
            attributed_trap(Trap::from(FatalSignal::Interrupt), &budget),
            attributed_trap(Trap::Other("unreachable".into()), &budget),
        ];
        assert!(
            matches!(traps, [Trap::Host(_), Trap::MemoryLimit(_)]),
            "after the budget refused a growth, a run the host interrupted must keep the host's \
             trap, while an engine fault is the budget's; got {traps:?}"
        );
    }

    #[test]
    fn the_cpu_time_is_the_wall_time_less_the_pauses() {
        let pauses = Pauses {
            total: Duration::from_millis(250),
            ..Pauses::default()
        };
        let usage = Usage::new(Duration::from_secs(1), 0, pauses);
        assert_eq!(
            (usage.wall_time, usage.cpu_time),
            (1.0, 0.75),
            "a run of one second that paused a quarter of it must report 0.75 s of cpu time"
        );
    }

    /// What a channel sized for `limit` keeps once `bytes` are written to
    /// it in one write, nothing written for none.
    fn capture(bytes: &[u8], limit: Option<usize>) -> (Vec<u8>, bool) {
        let pipe = PipeInodeInfo::new(Capture::pipe_capacity_of(limit));
        let (_, mut writer) = create_pipe_files(&pipe, &Arc::default());
        if !bytes.is_empty() {
            writer
                .write(bytes)
                .expect("a first write into an empty pipe takes what fits");
        }
        let capture = Capture::of(&pipe);
        (capture.bytes, capture.truncated)
    }

    // @behavior S-108
    #[test]
    fn a_pipe_holds_exactly_its_limit() {
        assert_eq!(
            (
                Capture::pipe_capacity_of(Some(5)),
                Capture::pipe_capacity_of(Some(0))
            ),
            (5, 0),
            "a limit of 5 and of 0 through Capture::pipe_capacity_of must size the pipe 5 and 0"
        );
    }

    // @behavior S-109
    #[test]
    fn a_pipe_without_a_limit_holds_usize_max() {
        assert_eq!(
            Capture::pipe_capacity_of(None),
            usize::MAX,
            "no limit through Capture::pipe_capacity_of must size the pipe usize::MAX"
        );
    }

    // @behavior S-111
    #[test]
    fn a_capture_under_its_limit_stays_whole() {
        assert_eq!(
            capture(b"abc", Some(5)),
            (b"abc".to_vec(), false),
            "3 bytes written under a limit of 5, read through Capture::of, must stay whole and untruncated"
        );
    }

    // @behavior S-112
    #[test]
    fn a_capture_at_its_limit_is_not_truncated() {
        assert_eq!(
            capture(b"abcde", Some(5)),
            (b"abcde".to_vec(), false),
            "5 bytes written at a limit of 5, read through Capture::of, must stay whole and untruncated"
        );
    }

    // @behavior S-024
    #[test]
    fn a_capture_past_its_limit_is_clipped_and_truncated() {
        assert_eq!(
            capture(b"abcdef", Some(5)),
            (b"abcde".to_vec(), true),
            "6 bytes written past a limit of 5, read through Capture::of, must clip to 5 and flag \
             truncation"
        );
    }

    // @behavior S-033
    #[test]
    fn a_capture_without_a_limit_stays_whole() {
        assert_eq!(
            capture(b"abcdef", None),
            (b"abcdef".to_vec(), false),
            "6 bytes written with no limit, read through Capture::of, must stay whole and untruncated"
        );
    }

    // @behavior S-100 S-101
    #[test]
    fn an_empty_capture_stays_empty() {
        assert_eq!(
            capture(b"", Some(5)),
            (Vec::new(), false),
            "no bytes written under a limit of 5, read through Capture::of, must stay empty and \
             untruncated"
        );
    }
}
