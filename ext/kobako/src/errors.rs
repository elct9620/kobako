//! Ruby error classes (lazy-resolved once the top-level Kobako error
//! hierarchy is loaded by `lib/kobako/errors.rb`), the conversions into
//! them every Context module shares, and the reading of a Ruby `Errno`
//! class back into the runtime's `Errno`. The ext raises
//! directly into the invocation-outcome taxonomy (`TrapError` and its
//! subclasses) for run-path failures and into the construction-layer
//! `SetupError` (and its `GuestBinaryNotFoundError` subclass) for `from_path`
//! setup failures — no engine-specific intermediate layer; the Sandbox
//! layer adds the verb prefix and lets the subclass identity flow through
//! unchanged.

use magnus::value::Lazy;
use magnus::{Error as MagnusError, ExceptionClass, RClass, Ruby, prelude::*};

use kobako_runtime::Errno;
use kobako_runtime::error::{InvokeError, SetupError, Trap};

static SETUP_ERROR: Lazy<ExceptionClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["SetupError"]));

static GUEST_BINARY_NOT_FOUND_ERROR: Lazy<ExceptionClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["GuestBinaryNotFoundError"]));

static TRAP_ERROR: Lazy<ExceptionClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["TrapError"]));

static TIMEOUT_ERROR: Lazy<ExceptionClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["TimeoutError"]));

static CPU_TIMEOUT_ERROR: Lazy<ExceptionClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["CpuTimeoutError"]));

static MEMORY_LIMIT_ERROR: Lazy<ExceptionClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["MemoryLimitError"]));

static SANDBOX_ERROR: Lazy<ExceptionClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["SandboxError"]));

fn error_in(ruby: &Ruby, class: &Lazy<ExceptionClass>, msg: impl Into<String>) -> MagnusError {
    MagnusError::new(ruby.get_inner(class), msg.into())
}

/// For an invocation-time engine failure that is not a configured cap;
/// construction-time failures use `from_setup`.
pub(super) fn trap_err(ruby: &Ruby, msg: impl Into<String>) -> MagnusError {
    error_in(ruby, &TRAP_ERROR, msg)
}

/// The one place a trap meets the `Kobako::TrapError` family, whether it
/// stopped the run before the guest started or while it ran.
pub(super) fn trap_class(ruby: &Ruby, trap: &Trap) -> ExceptionClass {
    match trap {
        Trap::Timeout(_) => ruby.get_inner(&TIMEOUT_ERROR),
        Trap::CpuTimeout(_) => ruby.get_inner(&CPU_TIMEOUT_ERROR),
        Trap::MemoryLimit(_) => ruby.get_inner(&MEMORY_LIMIT_ERROR),
        // A kind with no class of its own here, the host's or a cap without a
        // subclass, takes the base class rather than borrowing a cap's name.
        _ => ruby.get_inner(&TRAP_ERROR),
    }
}

/// The verb prefix is left to `Kobako::Context#invoke`.
pub(super) fn from_trap(ruby: &Ruby, trap: &Trap) -> MagnusError {
    MagnusError::new(trap_class(ruby, trap), trap.to_string())
}

pub(super) fn from_setup(ruby: &Ruby, err: SetupError) -> MagnusError {
    match err {
        // The engine serves every frontend, so the gem adds its own way to
        // build the artifact.
        SetupError::GuestBinaryNotFound(msg) => error_in(
            ruby,
            &GUEST_BINARY_NOT_FOUND_ERROR,
            format!("{msg}; run `bundle exec rake wasm:build` to build it"),
        ),
        SetupError::Dead(msg) => error_in(ruby, &SETUP_ERROR, msg),
        // Runtime intact means a host-side pre-call fault attributed to
        // the sandbox / wire layer: the engine never ran, so never a
        // TrapError.
        SetupError::Intact(msg) => error_in(ruby, &SANDBOX_ERROR, msg),
        // An unrecognised state is one this frontend cannot promise is
        // recoverable, so it takes the same class as `Dead`.
        other => error_in(ruby, &SETUP_ERROR, other.to_string()),
    }
}

pub(super) fn from_invoke(ruby: &Ruby, err: InvokeError) -> MagnusError {
    match err {
        InvokeError::Trap(trap) => from_trap(ruby, &trap),
        InvokeError::Setup(err) => from_setup(ruby, err),
        InvokeError::Entry(err) => MagnusError::new(ruby.exception_arg_error(), err.to_string()),
        // A failure this frontend does not know is still a run that never
        // started, which the taxonomy attributes to the engine.
        other => trap_err(ruby, other.to_string()),
    }
}

/// The failure the nearest `Errno::` class among `class`'s ancestors names
/// by its POSIX name, so an `Errno::ENOENT` and its subclasses read alike;
/// `None` for a class no `Errno::` class is behind. A class that fails to name
/// itself is passed over, and an interrupt landing as one is asked comes back.
pub(super) fn errno_of(class: RClass) -> Result<Option<Errno>, MagnusError> {
    let standard_error = Ruby::get_with(class).exception_standard_error();
    for module in class.ancestors() {
        let name = match module.funcall::<_, _, Option<String>>("name", ()) {
            Err(error) if error.is_kind_of(standard_error) => continue,
            name => name?,
        };
        let errno = name
            .as_deref()
            .and_then(|name| name.strip_prefix("Errno::"))
            .and_then(Errno::from_posix_name);
        if errno.is_some() {
            return Ok(errno);
        }
    }
    Ok(None)
}
