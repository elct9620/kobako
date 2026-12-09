//! `Kobako::Snapshot`: one invocation's result at the Ruby boundary.

use magnus::{
    method, prelude::*, typed_data::DataTypeFunctions, Error as MagnusError, Exception, RHash,
    RModule, RString, Ruby, TypedData,
};

use kobako_runtime::snapshot::{
    exit_failure, unsupported_failure, Completion, Delay, Snapshot as RuntimeSnapshot,
};
use kobako_transport::envelope::{Origin, Outcome};

use crate::errors;

/// A Panic's fields as they cross to Ruby: origin, class, message,
/// backtrace, and the names the invocation could have used in place of the
/// one it named. Named so the Ruby side reads them positionally against one
/// shape, matching the `Kobako::Outcome::panic_fields` alias.
type PanicFields = (String, String, String, Vec<String>, Vec<String>);

pub(super) fn register(ruby: &Ruby, kobako: RModule) -> Result<(), MagnusError> {
    let snapshot = crate::define_wrapped::<Snapshot>(ruby, kobako, "Snapshot")?;
    snapshot.define_method("outcome", method!(Snapshot::outcome, 0))?;
    snapshot.define_method("trap_error", method!(Snapshot::trap_error, 0))?;
    snapshot.define_method("exit_status", method!(Snapshot::exit_status, 0))?;
    snapshot.define_method("exit_failure", method!(Snapshot::exit_failure, 0))?;
    snapshot.define_method("wall_time", method!(Snapshot::wall_time, 0))?;
    snapshot.define_method("memory_peak", method!(Snapshot::memory_peak, 0))?;
    snapshot.define_method("cpu_time", method!(Snapshot::cpu_time, 0))?;
    snapshot.define_method("delays", method!(Snapshot::delays, 0))?;
    snapshot.define_method("stdout", method!(Snapshot::stdout, 0))?;
    snapshot.define_method("stdout_truncated?", method!(Snapshot::stdout_truncated, 0))?;
    snapshot.define_method("stderr", method!(Snapshot::stderr, 0))?;
    snapshot.define_method("stderr_truncated?", method!(Snapshot::stderr_truncated, 0))?;
    Ok(())
}

/// One invocation's result at the Ruby boundary — the whole `Snapshot` the
/// driver produced, exposed as `Kobako::Snapshot`. Usage and the
/// two output captures are present on every outcome, so the trap path
/// carries them just like the value path; the completion is read as either
/// the Outcome (`#outcome`) or a trap (`#trap_error`). The verb names the
/// invocation, so an unsupported one says which operation is lacking. The
/// guest's waits for the GVL are the Ruby frontend's own delay, counted
/// beside those the runtime counts.
#[derive(TypedData)]
#[magnus(class = "Kobako::Snapshot", free_immediately, size)]
pub(super) struct Snapshot(RuntimeSnapshot, &'static str, Delay);

impl DataTypeFunctions for Snapshot {}

impl Snapshot {
    pub(super) fn new(snapshot: RuntimeSnapshot, verb: &'static str, gvl: Delay) -> Self {
        Self(snapshot, verb, gvl)
    }

    /// Already split off the Envelope, so the Ruby side maps a failure
    /// onto its error taxonomy without decoding a payload byte: the ok
    /// arm's payload, or a Panic's fields beside an empty payload. An exit
    /// or a trap has no Outcome; `#exit_status` and `#trap_error` are the
    /// discriminators there.
    fn outcome(&self) -> Result<(RString, Option<PanicFields>), MagnusError> {
        let ruby = Ruby::get().expect("Ruby thread");
        match &self.0.completion {
            Completion::Outcome(Outcome::Ok(value)) => Ok((ruby.str_from_slice(value), None)),
            Completion::Outcome(Outcome::Panic(panic)) => Ok((
                ruby.str_from_slice(&[]),
                Some((
                    panic.origin.name().to_owned(),
                    panic.error.name.clone(),
                    panic.error.message.clone(),
                    panic.error.backtrace.clone(),
                    panic.available.clone(),
                )),
            )),
            // The Guest Binary answered rather than broke, so it reads as
            // the Sandbox's failure, worded by the host.
            Completion::Outcome(Outcome::Unsupported(_)) => Ok((
                ruby.str_from_slice(&[]),
                Some({
                    let failure = unsupported_failure(self.1);
                    (
                        Origin::Sandbox.name().to_owned(),
                        failure.class,
                        failure.message,
                        Vec::new(),
                        Vec::new(),
                    )
                }),
            )),
            Completion::Exit(_) | Completion::Trap(_) => Err(MagnusError::new(
                ruby.exception_runtime_error(),
                "a run that exited or trapped has no outcome",
            )),
        }
    }

    /// The status a guest that ended its own process gave; `nil` for a run
    /// that answered or trapped.
    fn exit_status(&self) -> Option<i32> {
        match self.0.completion {
            Completion::Exit(status) => Some(status),
            _ => None,
        }
    }

    /// The message an exit fails the invocation's verb with, as the runtime
    /// decides it; `nil` for a verb whose status the exit is, and for a run
    /// that answered or trapped.
    fn exit_failure(&self) -> Option<String> {
        match self.0.completion {
            Completion::Exit(status) => exit_failure(status, self.1).map(|failure| failure.message),
            _ => None,
        }
    }

    /// Unraised, so the Sandbox layer can attach the run's Execution before
    /// raising it.
    fn trap_error(&self) -> Result<Option<Exception>, MagnusError> {
        let Completion::Trap(trap) = &self.0.completion else {
            return Ok(None);
        };
        let ruby = Ruby::get().expect("Ruby thread");
        errors::trap_class(&ruby, trap)
            .new_instance((trap.to_string(),))
            .map(Some)
    }

    fn wall_time(&self) -> f64 {
        self.0.usage.wall_time
    }

    fn memory_peak(&self) -> usize {
        self.0.usage.memory_peak
    }

    fn cpu_time(&self) -> f64 {
        self.0.usage.cpu_time
    }

    /// Each resource the run waited on, by name, as the frozen
    /// `{count:, total:}` `Kobako::Usage#delays` holds, in a frozen Hash.
    fn delays(ruby: &Ruby, rb_self: &Self) -> Result<RHash, MagnusError> {
        let delays = rb_self.0.usage.delays;
        let named = ruby.hash_new();
        for (name, delay) in [("io", delays.io), ("lock", delays.lock), ("gvl", rb_self.2)] {
            let fields = ruby.hash_new();
            fields.aset(ruby.sym_new("count"), delay.count)?;
            fields.aset(ruby.sym_new("total"), delay.total)?;
            fields.freeze();
            named.aset(ruby.sym_new(name), fields)?;
        }
        named.freeze();
        Ok(named)
    }

    fn stdout(&self) -> RString {
        let ruby = Ruby::get().expect("Ruby thread");
        ruby.str_from_slice(&self.0.stdout.bytes)
    }

    fn stdout_truncated(&self) -> bool {
        self.0.stdout.truncated
    }

    fn stderr(&self) -> RString {
        let ruby = Ruby::get().expect("Ruby thread");
        ruby.str_from_slice(&self.0.stderr.bytes)
    }

    fn stderr_truncated(&self) -> bool {
        self.0.stderr.truncated
    }
}
