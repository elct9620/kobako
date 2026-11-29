//! What a run on the Rust SDK records of itself, read off its `Execution`:
//! the invocation as the root around its setup and its guest, and nothing at
//! all for a run its Sandbox's `sample_rate` left out.

#![cfg(feature = "wasmtime")]

use crate::common::real_sandbox_with;
use kobako::{ArgumentKind, Error, Options, Phase, Sandbox};

fn with_rate(sample_rate: f64) -> Options {
    let mut options = Options::default();
    options.sample_rate = sample_rate;
    options
}

// @behavior OB-001
#[test]
fn a_sampled_run_opens_and_closes_its_invocation_as_the_root() {
    let Some(sandbox) = real_sandbox_with(with_rate(1.0)) else {
        return;
    };
    let execution = sandbox.eval("1 + 1").expect("the guest ran");
    let events = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded");

    let (first, last) = (&events[0], &events[events.len() - 1]);
    assert_eq!(
        (first.name, first.phase, first.parent, last.name, last.phase, last.id),
        ("sandbox:invocation", Phase::Entry, None, "sandbox:invocation", Phase::Exit, first.id),
        "Sandbox::eval with Options::sample_rate 1.0 must open its events with a sandbox:invocation entry \
         without a parent and close them with that entry's exit"
    );
}

// @behavior OB-004
#[test]
fn a_run_left_out_of_the_sample_carries_no_record() {
    let Some(sandbox) = real_sandbox_with(with_rate(0.0)) else {
        return;
    };
    let execution = sandbox.eval("1 + 1").expect("the guest ran");

    assert!(
        execution.events().is_none()
            && execution.events_dropped().is_none()
            && execution.started_at().is_none(),
        "Sandbox::eval with Options::sample_rate 0.0 must answer None for events, events_dropped and started_at"
    );
}

// @behavior OB-007
#[test]
fn a_sandbox_sample_rate_outside_zero_to_one_is_refused() {
    let refused = Sandbox::new("unused.wasm", with_rate(-0.1));

    assert!(
        matches!(refused, Err(Error::Argument { kind: ArgumentKind::SampleRate, .. })),
        "Sandbox::new with Options::sample_rate -0.1 must fail as Error::Argument of kind SampleRate"
    );
}
