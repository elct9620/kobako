//! The SDK's host-facing error taxonomy.
//!
//! One `Error` enum serves two positions, partitioned by whether the
//! guest ran. As the outer `Err` of `eval`, `run`, `Command::spawn`, or
//! `Child::wait` it is a run that never started (`Setup` / `Sealed` /
//! `Argument`, plus a pre-call Handle exhaustion). Inside an `Execution::outcome` it is a run that
//! started and failed — a trap or a guest-origin failure. The variants
//! carry the same attribution the Ruby gem's exception classes do (each
//! variant's doc names its Ruby counterpart), so the differential parity
//! harness compares the two frontends status-for-status whichever
//! position the failure lands in.

use std::fmt;

use kobako_runtime::dispatch::Exception;
use kobako_runtime::snapshot::exit_message;
use kobako_transport::envelope::{SANDBOX_ERROR, TRANSPORT_ERROR};

pub use kobako_runtime::error::SetupError;

/// One record of a failed invocation: the error name, message and
/// backtrace the wire carried, the names the invocation could have used in
/// place of the one it named, and — when the host itself detected the
/// violation — the codec detail behind it.
///
/// Each `Error` variant names where the failure came from, so the record
/// itself only has to say what failed.
///
/// Non-exhaustive because a Panic gains fields as the wire does, and an
/// embedder reads this rather than building one — so a later field is a
/// wire change, not a break in this API.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Failure {
    pub name: String,
    pub message: String,
    pub backtrace: Vec<String>,
    /// Empty unless the failure offers a correction — the top-level
    /// constants an unresolved `#run` entrypoint could have been.
    pub available: Vec<String>,
    /// The codec fault behind a host-detected wire violation. Kept out of
    /// `message`, which names the failure a caller can act on, and carried
    /// here for the operator triaging the violation.
    pub diagnostic: Option<String>,
}

impl Failure {
    /// A failure the host detected itself, so the guest left no backtrace
    /// and offered no correction.
    pub(crate) fn host(name: &str, message: impl Into<String>) -> Self {
        Failure {
            name: name.into(),
            message: message.into(),
            backtrace: Vec::new(),
            available: Vec::new(),
            diagnostic: None,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.message)
    }
}

/// What a `Sandbox` invocation raises instead of returning a value.
///
/// Non-exhaustive because the taxonomy grows append-only alongside
/// kobako's error classes; match the variants you handle and keep a
/// wildcard arm for the ones a future kobako adds.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Error {
    /// The wall-clock cap fired (Ruby: `Kobako::TimeoutError`).
    Timeout(String),
    /// The cpu time cap fired (Ruby: `Kobako::CpuTimeoutError`).
    CpuTimeout(String),
    /// The linear-memory cap fired (Ruby: `Kobako::MemoryLimitError`).
    MemoryLimit(String),
    /// Any other engine trap, or an absent / corrupt result
    /// (Ruby: `Kobako::TrapError`).
    Trap(String),
    /// Guest-origin failure — uncaught exception, compile failure, a Guest
    /// Binary that could not start the run, or a wire violation (Ruby:
    /// `Kobako::SandboxError`).
    Sandbox(Box<Failure>),
    /// The guest ended its own process with this status, as WASI's
    /// `proc_exit` ends one (Ruby: `Kobako::ExitError`).
    Exit(i32),
    /// Rejected RITE bytecode at replay (Ruby: `Kobako::BytecodeError`).
    Bytecode(Box<Failure>),
    /// The Guest Binary does not support a flag the Sandbox set, so no
    /// script ran (Ruby: `Kobako::UnsupportedFlagError`).
    UnsupportedFlag(Box<Failure>),
    /// Service-origin failure — the bound object raised or the
    /// dispatch refused the call (Ruby: `Kobako::ServiceError`).
    Service(Box<Failure>),
    /// The invocation never started: guest artifact absent or
    /// unusable, or a host-side pre-call step failed.
    Setup(SetupError),
    /// A registration verb arrived after the first invocation sealed
    /// the Sandbox's tables (Ruby: `FrozenError`).
    Sealed(&'static str),
    /// A host-side refusal of what the embedder passed, before any run;
    /// `kind` names which mistake it was (Ruby: `TypeError`,
    /// `ArgumentError`, or `RangeError`, as CRuby's core methods raise it).
    Argument { kind: ArgumentKind, message: String },
}

/// Which mistake an `Error::Argument` refused, so an embedder can match it
/// without reading the message.
///
/// Non-exhaustive because each check a later kobako adds brings its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ArgumentKind {
    /// A snippet, Service path, or entrypoint that is not a Ruby constant name.
    Name,
    /// A Service path under the namespace the Guest Binary keeps.
    Reserved,
    /// A snippet, Service path, flag, mount point, or egress name already taken.
    Taken,
    /// An Extension depending on one that was not installed.
    Dependency,
    /// A cap that is not a positive quantity.
    Cap,
    /// A sample rate outside 0 to 1.
    SampleRate,
    /// An override of a path, mount, or egress entry the Sandbox never gave.
    Undeclared,
    /// Run arguments with no wire form.
    Unencodable,
    /// A run argument carrying a Handle, which only the invocation issues.
    Handle,
    /// A mount point that is not a path the guest can name.
    Path,
    /// An egress entry, endpoint, or rule the ruleset refuses.
    Entry,
    /// A standard stream given a setting it cannot take.
    Stdio,
    /// A process argument holding a NUL byte, which WASI cannot hand over.
    Nul,
}

impl Error {
    pub(crate) fn argument(kind: ArgumentKind, message: impl Into<String>) -> Self {
        Error::Argument {
            kind,
            message: message.into(),
        }
    }

    /// The failure a result the payload codec cannot read raises: a wire
    /// violation attributed to the Sandbox, as the bundled codec reports
    /// one. `diagnostic` is the codec's own account, kept out of the
    /// message so the caller reads a failure it can act on.
    ///
    /// Public because the result is read in whichever codec the host
    /// chose, and a codec kobako does not ship owes the same attribution.
    pub fn invalid_result(diagnostic: impl fmt::Display) -> Self {
        Error::Sandbox(Box::new(Failure {
            diagnostic: Some(diagnostic.to_string()),
            ..Failure::host(TRANSPORT_ERROR, "Sandbox produced an invalid result value")
        }))
    }

    /// The failure a result naming a Handle id this invocation never issued
    /// raises. A guest cannot fabricate a Handle, so such an id means a
    /// corrupted runtime, attributed to the Sandbox.
    ///
    /// Public for the same reason as `invalid_result`: searching a result for
    /// Handles is the codec's, wherever that codec lives.
    pub fn unknown_handle(id: u32) -> Self {
        Error::Sandbox(Box::new(Failure::host(
            SANDBOX_ERROR,
            format!("unknown Handle id: {id}"),
        )))
    }
}

impl From<crate::handles::HandleExhaustedError> for Error {
    /// A run payload whose host object cannot be bound fails before the
    /// guest starts, attributed to the Sandbox as the Ruby allocator's
    /// `Kobako::HandleExhaustedError` is.
    fn from(err: crate::handles::HandleExhaustedError) -> Self {
        Error::Sandbox(Box::new(Failure::host(
            "Kobako::HandleExhaustedError",
            err.to_string(),
        )))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Timeout(msg)
            | Error::CpuTimeout(msg)
            | Error::MemoryLimit(msg)
            | Error::Trap(msg) => f.write_str(msg),
            Error::Argument { message, .. } => f.write_str(message),
            Error::Exit(status) => f.write_str(&exit_message(*status)),
            Error::Sandbox(failure)
            | Error::Bytecode(failure)
            | Error::UnsupportedFlag(failure)
            | Error::Service(failure) => {
                write!(f, "{failure}")
            }
            Error::Setup(setup) => write!(f, "{setup}"),
            Error::Sealed(what) => write!(f, "Sandbox is sealed; {what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<kobako_runtime::error::InvokeError> for Error {
    /// Fold the contract's pre-call failure: a pre-call trap keeps its
    /// cap attribution, a setup fault stays `Setup`.
    fn from(err: kobako_runtime::error::InvokeError) -> Self {
        match err {
            kobako_runtime::error::InvokeError::Trap(trap) => trap.into(),
            kobako_runtime::error::InvokeError::Setup(setup) => Error::Setup(setup),
            kobako_runtime::error::InvokeError::Entry(err) => err.into(),
            // A failure this frontend does not know is still a run that
            // never started, which the taxonomy attributes to the engine.
            other => Error::Trap(other.to_string()),
        }
    }
}

/// `trap` as a run's trace names it, by the `Error` it becomes.
pub(crate) fn exception_of_trap(trap: &kobako_runtime::error::Trap) -> Exception {
    Exception::new(variant_of(trap).0, trap.to_string())
}

/// The `Error` variant `trap` becomes, and its name in a run's trace. A kind
/// with no variant of its own here, the host's or a cap without one, takes
/// the base arm rather than a cap's.
fn variant_of(trap: &kobako_runtime::error::Trap) -> (&'static str, fn(String) -> Error) {
    use kobako_runtime::error::Trap;
    match trap {
        Trap::Timeout(_) => ("Timeout", Error::Timeout),
        Trap::CpuTimeout(_) => ("CpuTimeout", Error::CpuTimeout),
        Trap::MemoryLimit(_) => ("MemoryLimit", Error::MemoryLimit),
        _ => ("Trap", Error::Trap),
    }
}

impl From<kobako_runtime::mount::MountPathError> for Error {
    fn from(err: kobako_runtime::mount::MountPathError) -> Self {
        Error::argument(ArgumentKind::Path, err.to_string())
    }
}

impl From<kobako_runtime::egress::EntryError> for Error {
    fn from(err: kobako_runtime::egress::EntryError) -> Self {
        Error::argument(ArgumentKind::Entry, err.to_string())
    }
}

impl From<kobako_runtime::error::Trap> for Error {
    fn from(trap: kobako_runtime::error::Trap) -> Self {
        variant_of(&trap).1(trap.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The trap folding is the one mapping with room to drift: each cap
    // must keep its own attribution instead of collapsing into `Trap`.
    // @behavior OC-034
    #[test]
    fn each_trap_keeps_its_cap_attribution() {
        assert!(matches!(
            Error::from(kobako_runtime::error::Trap::Timeout("t".into())),
            Error::Timeout(_)
        ));
        assert!(matches!(
            Error::from(kobako_runtime::error::Trap::CpuTimeout("c".into())),
            Error::CpuTimeout(_)
        ));
        assert!(matches!(
            Error::from(kobako_runtime::error::Trap::MemoryLimit("m".into())),
            Error::MemoryLimit(_)
        ));
        assert!(matches!(
            Error::from(kobako_runtime::error::Trap::Host("h".into())),
            Error::Trap(_)
        ));
        assert!(matches!(
            Error::from(kobako_runtime::error::Trap::Other("o".into())),
            Error::Trap(_)
        ));
    }

    // @behavior OC-041
    #[test]
    fn contract_error_setup_stays_setup() {
        let err = kobako_runtime::error::InvokeError::Setup(SetupError::Intact("pre-call".into()));
        assert!(matches!(Error::from(err), Error::Setup(_)));
    }

    // A Setup error displayed to a host embedder must read as the plain
    // failure message, not the leaked `GuestBinaryNotFound("…")` Debug form.
    // @behavior OC-031
    #[test]
    fn setup_error_display_is_the_plain_message() {
        let err = Error::Setup(SetupError::GuestBinaryNotFound(
            "kobako.wasm not found".into(),
        ));
        assert_eq!(err.to_string(), "kobako.wasm not found");
    }
}
