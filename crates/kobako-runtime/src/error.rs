//! Engine-neutral host error types, free of any frontend dependency.
//!
//! The run path produces these instead of constructing host-language
//! exceptions directly; each frontend's boundary is the single place that
//! maps them onto its own error classes. Keeping the types frontend-free
//! lets any engine implementation produce them unchanged.

use std::fmt;
use std::time::Duration;

use crate::mount::UnplacedMountError;
use crate::network::EntryError;
use crate::sched::FatalSignal;

/// A guest invocation that faulted in the wasm engine, or a host-detected
/// runtime corruption during invocation, classified into the host-facing
/// kinds: the wall-clock cap (`Timeout`), the cpu time cap (`CpuTimeout`),
/// the linear-memory cap (`MemoryLimit`), the host interrupting the run or
/// giving up on it (`Host`), and every other engine fault (`Other`). A
/// frontend surfaces each cap distinctly; the host's kind keeps its own
/// reason apart from the budget's, and reaches a frontend as its base trap.
///
/// Non-exhaustive: a frontend matches this to reach its own error classes,
/// and a later kind must not break that match. `Other` is where an
/// unrecognised one belongs.
#[derive(Debug)]
#[non_exhaustive]
pub enum Trap {
    Timeout(String),
    CpuTimeout(String),
    MemoryLimit(String),
    Host(String),
    Other(String),
}

/// A failure that yields no invocation outcome. The discriminant records
/// the runtime's state so a frontend can attribute the failure:
/// `GuestBinaryNotFound` (the guest artifact is absent), `Dead` (the runtime
/// could not be constructed), and `Intact` (the runtime is live but a
/// host-side pre-call step failed before the engine ran).
///
/// Non-exhaustive, as `Trap`: a frontend maps each state onto its own
/// class, and a later state must not break that match.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SetupError {
    GuestBinaryNotFound(String),
    Dead(String),
    Intact(String),
}

/// A failure that prevented the invocation from starting — a pre-call
/// engine fault (`Trap`), a host-side setup fault (`Setup`), or a network
/// entry whose endpoints the ruleset refused (`Entry`), which each frontend
/// answers as the Host App's argument error — unified so
/// the run mechanics can propagate each with `?`; a frontend destructures
/// it back into the three. Faults after the guest export starts
/// ride in `Completion::Trap` instead, so captures and usage survive them.
///
/// Named for where it comes from — the `Err` of `Runtime::invoke` — so a
/// host that also has its own `Error` in scope can hold both.
///
/// Non-exhaustive: a later way an invocation can fail to start must not
/// break the frontends already destructuring it.
#[derive(Debug)]
#[non_exhaustive]
pub enum InvokeError {
    Trap(Trap),
    Setup(SetupError),
    Entry(EntryError),
}

impl From<EntryError> for InvokeError {
    fn from(err: EntryError) -> Self {
        InvokeError::Entry(err)
    }
}

/// A Mount Linux's `mount` refuses fails the run before the guest starts,
/// with the runtime still live, as a container fails to start.
impl From<UnplacedMountError> for InvokeError {
    fn from(err: UnplacedMountError) -> Self {
        InvokeError::Setup(SetupError::Intact(err.to_string()))
    }
}

impl From<Trap> for InvokeError {
    fn from(trap: Trap) -> Self {
        InvokeError::Trap(trap)
    }
}

impl From<SetupError> for InvokeError {
    fn from(err: SetupError) -> Self {
        InvokeError::Setup(err)
    }
}

impl fmt::Display for InvokeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InvokeError::Trap(trap) => trap.fmt(f),
            InvokeError::Setup(err) => err.fmt(f),
            InvokeError::Entry(err) => err.fmt(f),
        }
    }
}

impl Trap {
    /// This trap as `step`, a part of the invocation kobako takes before the
    /// guest's export, failing with it: an engine fault names the step and
    /// keeps its reason, while a cap's or the host's trap names itself.
    pub fn in_step(self, step: &str) -> Trap {
        match self {
            Trap::Other(reason) => Trap::Other(format!("{step}: {reason}")),
            trap => trap,
        }
    }
}

impl SetupError {
    /// The setup the fatal `signal` stopped: past `Limits::setup_timeout`,
    /// `limit` long when one is set, a Guest Binary still being set up leaves
    /// the runtime unconstructed; any other signal names itself.
    pub fn from_signal(signal: FatalSignal, limit: Option<Duration>) -> SetupError {
        match (signal, limit) {
            (FatalSignal::Deadline, Some(limit)) => SetupError::Dead(format!(
                "the Guest Binary did not finish being set up within {limit:?}"
            )),
            (signal, _) => SetupError::Dead(signal.to_string()),
        }
    }
}

/// The trap ending a run the signal stops: the caps' own kinds, or the
/// host's.
impl From<FatalSignal> for Trap {
    fn from(signal: FatalSignal) -> Self {
        match signal {
            FatalSignal::Deadline => Trap::Timeout(signal.to_string()),
            FatalSignal::CpuTimeout => Trap::CpuTimeout(signal.to_string()),
            FatalSignal::Interrupt => Trap::Host(signal.to_string()),
        }
    }
}

/// Each message names no quantity, so one relayed to a script's author tells
/// nothing of the host.
impl fmt::Display for FatalSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FatalSignal::Deadline => "wall-clock deadline exceeded",
            FatalSignal::CpuTimeout => "cpu timeout exceeded",
            FatalSignal::Interrupt => "the host abandoned the invocation",
        })
    }
}

impl fmt::Display for Trap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Trap::Timeout(msg)
        | Trap::CpuTimeout(msg)
        | Trap::MemoryLimit(msg)
        | Trap::Host(msg)
        | Trap::Other(msg)) = self;
        f.write_str(msg)
    }
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (SetupError::GuestBinaryNotFound(msg)
        | SetupError::Dead(msg)
        | SetupError::Intact(msg)) = self;
        f.write_str(msg)
    }
}

// Both types sit on the seam a third-party engine implements against,
// where a caller wants to lift them into `Box<dyn Error>` or `anyhow` with
// `?`. `Trap` carries no source of its own, so neither reports one.
impl std::error::Error for SetupError {}

impl std::error::Error for InvokeError {}

#[cfg(test)]
mod tests {
    use super::*;

    // @behavior RT-112
    #[test]
    fn a_setup_the_deadline_stops_names_the_limit_it_outlived() {
        let limit = Some(Duration::from_millis(300));
        assert_eq!(
            [FatalSignal::Deadline, FatalSignal::Interrupt]
                .map(|signal| SetupError::from_signal(signal, limit).to_string()),
            [
                "the Guest Binary did not finish being set up within 300ms".to_string(),
                FatalSignal::Interrupt.to_string(),
            ],
            "a setup the setup deadline of 300 ms stops must fail saying the Guest Binary did not \
             finish within it, and one any other signal stops must name that signal"
        );
    }
}
