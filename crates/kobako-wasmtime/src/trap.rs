//! Trap classification for the run path, and the setup fault a template's
//! instantiation answers.
//!
//! Classifies a `wasmtime` run error into the engine-neutral `Trap` kind
//! that each frontend maps onto its own error surface, and hosts the
//! epoch-deadline callback that raises the `SignalTrap` of a run's fatal
//! signal. A `SignalTrap` and the `AbandonmentTrap` of a host that gave up
//! on the invocation become the trap the runtime names for them. The
//! classification is a pure function over the error's downcast chain so it
//! can be exercised from `cargo test` without any frontend.

use wasmtime::{Store, StoreHookState, UpdateDeadline};

use crate::invocation::Invocation;
use kobako_runtime::endpoint::{abandonment_trap, ABANDONED_MESSAGE};
use kobako_runtime::error::{SetupError, Trap};
use kobako_runtime::sched::{self, FatalSignal};

/// Marker error a run ends with once it takes a fatal signal: at a tick of
/// the guest's code, between the steps of a long host call, or in a
/// preview2 wait, which has no EINTR. A preview1 wait answers an interrupt
/// EINTR instead, as a signal ends Linux's `poll`.
#[derive(Debug)]
pub(crate) struct SignalTrap(pub(crate) FatalSignal);

impl std::fmt::Display for SignalTrap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for SignalTrap {}

/// Marker error a run ends with once its host gave up on the invocation, as
/// a callback it could not answer leaves it.
#[derive(Debug)]
pub(crate) struct AbandonmentTrap;

impl std::fmt::Display for AbandonmentTrap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(ABANDONED_MESSAGE)
    }
}

impl std::error::Error for AbandonmentTrap {}

/// Epoch delta that keeps a test's Store, which installs no deadline
/// callback, from ever reaching its epoch deadline. Half the epoch range
/// rather than `u64::MAX`: wasmtime adds the delta to the engine's current
/// epoch, which the process-wide ticker advances for the engine's whole
/// lifetime, so the full range overflows the sum (a panic under debug
/// overflow checks).
#[cfg(test)]
pub(crate) const NO_TIMEOUT_EPOCH_DELTA: u64 = u64::MAX / 2;

/// Each tick, the guest's run takes its pending signal and stops on a fatal
/// one, as a Linux task does on its way back to user space and checks
/// `RLIMIT_CPU` on a tick of the running task.
pub(crate) fn epoch_deadline_callback(
    _: StoreHookState<'_, Invocation>,
) -> wasmtime::Result<UpdateDeadline> {
    match fatal_signal_trap() {
        Some(trap) => Err(trap),
        None => Ok(UpdateDeadline::Continue(1)),
    }
}

/// The trap ending the calling thread's run once it takes its pending signal
/// and finds a fatal one, as the guest's code meets on each tick and a long
/// host call meets between its steps.
pub(crate) fn fatal_signal_trap() -> Option<wasmtime::Error> {
    sched::exit_to_user_mode().map(error_of)
}

/// The error a run ends with for the fatal `signal` it took, which traps it.
pub(crate) fn error_of(signal: FatalSignal) -> wasmtime::Error {
    wasmtime::Error::new(SignalTrap(signal))
}

/// The fatal signal `err` ended the run on, if one did.
pub(crate) fn signal_of(err: &wasmtime::Error) -> Option<FatalSignal> {
    err.downcast_ref::<SignalTrap>().map(|trap| trap.0)
}

/// The message leaves out the ABI export symbol, so the Sandbox layer can
/// attach the caller's verb instead.
pub(crate) fn to_trap(err: &wasmtime::Error) -> Trap {
    kobako_trap_of(err).unwrap_or_else(|| Trap::Other(other_trap_message(err)))
}

/// The trap `err` ends the run with when `step`, a part of the invocation
/// kobako takes before the guest's export, failed with it.
pub(crate) fn step_trap_of(step: &str, err: &wasmtime::Error) -> Trap {
    kobako_trap_of(err)
        .unwrap_or_else(|| Trap::Other(format!("{step}: {}", other_trap_message(err))))
}

/// The trap kobako ended the run with itself, a cap's or the host's, which
/// names itself alone, since wasmtime's backtrace framing is noise there.
fn kobako_trap_of(err: &wasmtime::Error) -> Option<Trap> {
    signal_of(err)
        .map(FatalSignal::trap)
        .or_else(|| err.is::<AbandonmentTrap>().then(abandonment_trap))
}

/// Have a Store's guest take its run's fatal signal on every tick, so it
/// stops past its deadline or cpu timeout, or on an interrupt. The Store is
/// ticked from here until it drops.
pub(crate) fn arm_ticks(store: &mut Store<Invocation>) {
    store.epoch_deadline_callback(epoch_deadline_callback);
    store.data_mut().tick();
    store.set_epoch_deadline(1);
}

/// wasmtime's `Display` shows only the backtrace framing; the real trap
/// reason is the chain's root cause and would otherwise be dropped, leaving
/// a guest fault undiagnosable.
fn other_trap_message(err: &wasmtime::Error) -> String {
    let display = format!("{}", err);
    let root = err.root_cause().to_string();
    if display.contains(&root) {
        display
    } else {
        format!("{display}\n\n{root}")
    }
}

/// The template is built before any invocation, so no invocation cap can
/// fire: the memory budget is not yet armed, and the probe's own setup
/// deadline is told apart where it fires. Every failure here is a setup
/// fault, not a trap.
pub(crate) fn to_setup_error(err: wasmtime::Error) -> SetupError {
    SetupError::Dead(format!("instantiate: {err}"))
}

#[cfg(test)]
mod tests {
    use super::{
        error_of, other_trap_message, step_trap_of, to_trap, AbandonmentTrap,
        NO_TIMEOUT_EPOCH_DELTA,
    };
    use kobako_runtime::error::Trap;
    use kobako_runtime::sched::FatalSignal;

    // The no-timeout priming delta is added to the engine's current
    // epoch inside wasmtime, and the process-wide ticker advances that
    // epoch from the first `load_engine` call on — so the sum must
    // stay in range for a long-lived engine, not just a fresh one.
    // `increment_epoch` stands in for the ticker to make the ticked
    // state deterministic; under debug overflow checks an overflowing
    // delta panics right here.
    // @behavior S-119
    #[test]
    fn no_timeout_delta_survives_a_ticked_engine_epoch() {
        let engine = crate::cache::load_engine().expect("shared engine must be constructible");
        engine.increment_epoch();
        let mut store = wasmtime::Store::new(engine, ());
        store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
    }

    // @behavior OC-032
    #[test]
    fn to_trap_routes_timeout_trap_to_timeout() {
        let err = error_of(FatalSignal::Deadline);
        let expected = FatalSignal::Deadline.to_string();
        assert!(matches!(to_trap(&err), Trap::Timeout(msg) if msg == expected));
    }

    // @behavior S-298
    #[test]
    fn to_trap_routes_cpu_timeout_trap_to_cpu_timeout() {
        let err = error_of(FatalSignal::CpuTimeout);
        let expected = FatalSignal::CpuTimeout.to_string();
        assert!(
            matches!(to_trap(&err), Trap::CpuTimeout(msg) if msg == expected),
            "a run cut short by its cpu timeout must end as the cpu timeout's own trap, \
             apart from the timeout's"
        );
    }

    // @behavior OC-028
    #[test]
    fn to_trap_falls_back_to_other_for_unknown_errors() {
        let err = wasmtime::Error::msg("some other wasmtime fault");
        assert!(matches!(to_trap(&err), Trap::Other(_)));
    }

    // @behavior OC-054
    #[test]
    fn a_trap_the_host_ends_a_run_with_reads_as_its_reason_alone() {
        let framing = "error while executing at wasm backtrace:\n  0: 0x1 - <unknown>";
        let host_ended = || {
            [
                error_of(FatalSignal::Interrupt).context(framing),
                wasmtime::Error::new(AbandonmentTrap).context(framing),
            ]
        };
        let host_message = |trap: Trap| match trap {
            Trap::Host(msg) => msg,
            other => panic!("a host-ended run must trap as the host's, got {other:?}"),
        };
        let expected = [
            FatalSignal::Interrupt.to_string(),
            AbandonmentTrap.to_string(),
        ];
        assert_eq!(
            host_ended().map(|err| host_message(to_trap(&err))),
            expected,
            "a run the host interrupted or gave up on, trapped beneath the guest's frames, must read \
             as the host's reason alone"
        );
        assert_eq!(
            host_ended().map(|err| host_message(step_trap_of("could not allocate input buffer", &err))),
            expected,
            "a run the host interrupted or gave up on while the guest allocated its request must read \
             as the host's reason alone, not as the allocation's failure"
        );
    }

    // @behavior OC-029
    #[test]
    fn a_failed_step_names_itself_and_keeps_the_buried_reason() {
        let err = wasmtime::Error::msg("wasm trap: unreachable")
            .context("error while executing at wasm backtrace:\n  0: 0x1 - <unknown>");
        let Trap::Other(msg) = step_trap_of("could not allocate input buffer", &err) else {
            panic!("a guest fault during a setup step must trap as Other");
        };
        assert!(
            msg.starts_with("could not allocate input buffer: ") && msg.contains("unreachable"),
            "a guest fault while allocating the request must name the step and carry the root trap \
             reason; got: {msg}"
        );
    }

    // A guest hard trap reaches the host as a wasmtime error whose Display is
    // only the backtrace framing, with the trap reason buried as the chain's
    // root cause. The named-capture regex bug surfaced as exactly this shape.
    // @behavior OC-029
    #[test]
    fn other_trap_message_surfaces_buried_trap_reason() {
        let err = wasmtime::Error::msg("wasm trap: indirect call type mismatch")
            .context("error while executing at wasm backtrace:\n  0: 0x1 - <unknown>");
        let msg = other_trap_message(&err);
        assert!(
            msg.contains("indirect call type mismatch"),
            "a non-cap trap surfaced to the host must carry the root trap reason, not only the backtrace framing; got: {msg}"
        );
        assert!(
            msg.contains("error while executing"),
            "a non-cap trap surfaced to the host must keep the wasm backtrace framing; got: {msg}"
        );
    }

    // A flat error (no cause chain) is its own root_cause; appending it would
    // duplicate the whole message.
    // @behavior OC-030
    #[test]
    fn other_trap_message_does_not_duplicate_a_flat_error() {
        let err = wasmtime::Error::msg("plain fault");
        assert_eq!(other_trap_message(&err), "plain fault");
    }
}
