//! What a run on the Rust SDK records of itself, read off its `Execution`:
//! the invocation as the root around its instantiation and its guest, and nothing at
//! all for a run its Sandbox's `sample_rate` left out.

#![cfg(feature = "wasmtime")]

use std::sync::Arc;

use crate::common::host_schema::{self, Plain};
use crate::common::real_sandbox_with;
use kobako::trace::{Key, Phase, Value};
use kobako::{ArgumentKind, Error, Fault, FaultKind, Handles, Options, Receiver, Sandbox, Yielder};

/// A service that fails every call, as a Rust service fails: with a `Fault`.
struct Refuses;

impl Receiver for Refuses {
    fn call(
        &self,
        _method: &str,
        _payload: &[u8],
        _block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<Vec<u8>, Fault> {
        Err(Fault::new(FaultKind::Runtime, "no such key"))
    }
}

// @behavior OB-036
#[test]
fn a_service_that_fails_closes_its_call_with_its_fault() {
    let Some(mut sandbox) = real_sandbox_with(with_rate(1.0)) else {
        return;
    };
    sandbox
        .bind("Host::Store", Arc::new(Refuses))
        .expect("a constant path binds");
    let execution = sandbox
        .eval("begin; Host::Store.fetch('a'); rescue => e; e.message; end")
        .expect("the guest ran");
    let events = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded");
    let call = events
        .iter()
        .find(|e| e.name == "service:call" && e.phase == Phase::Entry)
        .expect("a guest calling a bound Service records a service:call entry");
    let exit = events
        .iter()
        .find(|e| e.phase == Phase::Exit && e.id == call.id)
        .expect("the service:call span closes");

    assert_eq!(
        exit.payload,
        [(
            Key::Borrowed("exception"),
            Value::List(vec![
                Value::Text("runtime".into()),
                Value::Text("no such key".into())
            ])
        )],
        "a Rust Service failing with a runtime Fault must close its service:call span with the fault's \
         kind and message as the exception"
    );
}

/// A service whose every answer is past the message cap.
struct AnswersPastTheCap;

impl Receiver for AnswersPastTheCap {
    fn call(
        &self,
        _method: &str,
        _payload: &[u8],
        _block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<Vec<u8>, Fault> {
        Ok(vec![0xc0; (16 << 20) + 1])
    }
}

// @behavior OB-111
#[test]
fn a_service_answer_too_large_for_a_message_closes_its_call_with_that_failure() {
    let Some(mut sandbox) = real_sandbox_with(with_rate(1.0)) else {
        return;
    };
    sandbox
        .bind("Host::Store", Arc::new(AnswersPastTheCap))
        .expect("a constant path binds");
    let execution = sandbox
        .eval("begin; Host::Store.fetch('a'); rescue => e; e.message; end")
        .expect("the guest ran");
    let events = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded");
    let call = events
        .iter()
        .find(|e| e.name == "service:call" && e.phase == Phase::Entry)
        .expect("a guest calling a bound Service records a service:call entry");
    let exit = events
        .iter()
        .find(|e| e.phase == Phase::Exit && e.id == call.id)
        .expect("the service:call span closes");

    assert_eq!(
        exit.payload,
        [(
            Key::Borrowed("exception"),
            Value::List(vec![
                Value::Text("Kobako::SandboxError".into()),
                Value::Text(
                    "Sandbox could not write the Service's answer: payload exceeds the 16 MiB limit"
                        .into()
                )
            ])
        )],
        "a Rust Service answering past the 16 MiB message cap must close its service:call span \
         with the failure the guest read in its place"
    );
}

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

// @behavior OB-045
#[test]
fn a_guest_spans_exit_carries_the_payload_the_block_left() {
    let Some(sandbox) = real_sandbox_with(with_rate(1.0)) else {
        return;
    };
    let execution = sandbox
        .eval("Kobako.instrument('parse', rows: 2) { |payload| payload[:ratio] = 1.5 }")
        .expect("the guest ran");
    let exit = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded")
        .iter()
        .find(|e| e.name == "guest:instrument" && e.phase == Phase::Exit)
        .expect("the guest span closes");

    assert_eq!(
        exit.payload,
        [
            (Key::Borrowed("rows"), Value::Integer(2)),
            (Key::Borrowed("ratio"), Value::Float(1.5)),
        ],
        "a guest's instrument block setting ratio: 1.5 on a payload of rows: 2 through Sandbox::eval must \
         close its guest:instrument span carrying both"
    );
}

// @behavior OB-004
#[test]
fn a_run_left_out_of_the_sample_carries_no_trace() {
    let Some(sandbox) = real_sandbox_with(with_rate(0.0)) else {
        return;
    };
    let execution = sandbox.eval("1 + 1").expect("the guest ran");

    assert!(
        execution.events().is_none()
            && execution.dropped_events().is_none()
            && execution.started_at().is_none(),
        "Sandbox::eval with Options::sample_rate 0.0 must answer None for events, dropped_events and started_at"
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

/// A Service that yields once to the guest's block with no arguments.
struct YieldsOnce;

impl Receiver for YieldsOnce {
    fn call(
        &self,
        _method: &str,
        _payload: &[u8],
        block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<Vec<u8>, Fault> {
        let block = block.ok_or_else(|| Fault::new(FaultKind::Argument, "a block is required"))?;
        block
            .call_payload(&host_schema::encode(&Plain::List(Vec::new())))
            .map_err(Fault::from)
    }
}

// @behavior OB-087
#[test]
fn a_guest_block_that_raises_closes_its_yield_with_the_exception() {
    let Some(mut sandbox) = real_sandbox_with(with_rate(1.0)) else {
        return;
    };
    sandbox
        .bind("Host::Once", Arc::new(YieldsOnce))
        .expect("a constant path binds");
    let execution = sandbox
        .eval("begin; Host::Once.call { raise ArgumentError, 'bad pair' }; rescue; nil; end")
        .expect("the guest ran");
    let events = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded");
    let entry = events
        .iter()
        .find(|e| e.name == "service:yield" && e.phase == Phase::Entry)
        .expect("a Service yielding to the guest's block records a service:yield entry");
    let exit = events
        .iter()
        .find(|e| e.phase == Phase::Exit && e.id == entry.id)
        .expect("the service:yield span closes");

    assert_eq!(
        exit.payload,
        [(
            Key::Borrowed("exception"),
            Value::List(vec![
                Value::Text("ArgumentError".into()),
                Value::Text("bad pair".into())
            ])
        )],
        "a guest block raising ArgumentError, 'bad pair' inside a Rust Service's yield must close its \
         service:yield span with that exception"
    );
}

// @behavior OB-113
#[test]
fn a_block_answer_too_large_for_a_message_closes_its_yield_with_that_failure() {
    // A guest String stops at 1 MiB, so the answer is many; room to build
    // them keeps the guest's own memory cap out of the way.
    let mut options = with_rate(1.0);
    options.limits.memory_limit = Some(256 << 20);
    let Some(mut sandbox) = real_sandbox_with(options) else {
        return;
    };
    sandbox
        .bind("Host::Once", Arc::new(YieldsOnce))
        .expect("a constant path binds");
    let execution = sandbox
        .eval("begin; Host::Once.call { Array.new(18) { 'x' * 1_000_000 } }; rescue; nil; end")
        .expect("the guest ran");

    assert_eq!(
        exit_payload_of(&execution, "service:yield"),
        Some(vec![(
            Key::Borrowed("exception"),
            Value::List(vec![
                Value::Text("Kobako::SandboxError".into()),
                Value::Text("block result payload exceeds the 16 MiB limit".into())
            ])
        )]),
        "a guest block answering past the 16 MiB message cap inside a Rust Service's yield must close \
         its service:yield span with Kobako::SandboxError and why the answer could not be read"
    );
}

// @behavior OB-092
#[test]
fn a_guest_block_a_trap_ends_closes_the_yielding_call_with_what_ended_it() {
    let mut options = with_rate(1.0);
    options.limits.timeout = Some(std::time::Duration::from_millis(100));
    let Some(mut sandbox) = real_sandbox_with(options) else {
        return;
    };
    sandbox
        .bind("Host::Once", Arc::new(YieldsOnce))
        .expect("a constant path binds");
    let execution = sandbox
        .eval("Host::Once.call { loop {} }")
        .expect("the guest ran");
    let events = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded");
    let exit_of = |name: &str| {
        let entry = events
            .iter()
            .find(|e| e.name == name && e.phase == Phase::Entry)
            .unwrap_or_else(|| panic!("the run records a {name} entry"));
        events
            .iter()
            .find(|e| e.phase == Phase::Exit && e.id == entry.id)
            .map(|e| e.payload.clone())
    };
    let root = exit_of("sandbox:invocation");

    assert!(
        matches!(&root, Some(payload) if matches!(payload.first(), Some((_, Value::List(pair))) if pair.first() == Some(&Value::Text("Timeout".into())))),
        "a guest block looping until a 100 ms timeout must end the run as Timeout on its root; got {root:?}"
    );
    assert_eq!(
        exit_of("service:call"),
        root,
        "a guest block looping inside a Rust Service's yield until a 100 ms timeout must close the \
         service:call span with the exception the sandbox:invocation root carries"
    );
}

/// A Service that yields once and goes on whatever its block did.
struct GoesOn;

impl Receiver for GoesOn {
    fn call(
        &self,
        _method: &str,
        _payload: &[u8],
        block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<Vec<u8>, Fault> {
        let block = block.ok_or_else(|| Fault::new(FaultKind::Argument, "a block is required"))?;
        let _ = block.call_payload(&host_schema::encode(&Plain::List(Vec::new())));
        Ok(host_schema::encode(&Plain::Nil))
    }
}

// @behavior OB-094
#[test]
fn a_service_that_rescues_its_blocks_trap_closes_its_call_as_it_returned() {
    let mut options = with_rate(1.0);
    options.limits.timeout = Some(std::time::Duration::from_millis(100));
    let Some(mut sandbox) = real_sandbox_with(options) else {
        return;
    };
    sandbox
        .bind("Host::GoesOn", Arc::new(GoesOn))
        .expect("a constant path binds");
    let execution = sandbox
        .eval("Host::GoesOn.call { loop {} }")
        .expect("the guest ran");
    let events = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded");
    let call = events
        .iter()
        .find(|e| e.name == "service:call" && e.phase == Phase::Entry)
        .expect("the run records a service:call entry");
    let exit = events
        .iter()
        .find(|e| e.phase == Phase::Exit && e.id == call.id)
        .map(|e| e.payload.clone());

    assert_eq!(
        exit,
        Some(Vec::new()),
        "a Rust Service that goes on after a guest block looping until a 100 ms timeout must close \
         its service:call span with no exception"
    );
}

/// A Service that yields once, sets aside whatever its block did, and fails
/// with a failure of its own.
struct FailsOnItsOwn;

impl Receiver for FailsOnItsOwn {
    fn call(
        &self,
        _method: &str,
        _payload: &[u8],
        block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<Vec<u8>, Fault> {
        let block = block.ok_or_else(|| Fault::new(FaultKind::Argument, "a block is required"))?;
        let _ = block.call_payload(&host_schema::encode(&Plain::List(Vec::new())));
        Err(Fault::new(FaultKind::Runtime, "own failure"))
    }
}

// @behavior OB-095
#[test]
fn a_service_that_rescues_its_blocks_trap_and_fails_on_its_own_closes_its_call_with_its_own_failure(
) {
    let mut options = with_rate(1.0);
    options.limits.timeout = Some(std::time::Duration::from_millis(100));
    let Some(mut sandbox) = real_sandbox_with(options) else {
        return;
    };
    sandbox
        .bind("Host::Fails", Arc::new(FailsOnItsOwn))
        .expect("a constant path binds");
    let execution = sandbox
        .eval("Host::Fails.call { loop {} }")
        .expect("the guest ran");
    let events = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded");
    let call = events
        .iter()
        .find(|e| e.name == "service:call" && e.phase == Phase::Entry)
        .expect("the run records a service:call entry");
    let exit = events
        .iter()
        .find(|e| e.phase == Phase::Exit && e.id == call.id)
        .map(|e| e.payload.clone());

    assert!(
        matches!(&exit, Some(payload) if matches!(payload.first(), Some((_, Value::List(pair))) if pair.get(1) == Some(&Value::Text("own failure".into())))),
        "a Rust Service that sets aside a guest block looping until a 100 ms timeout and fails with \
         'own failure' must close its service:call span with 'own failure', not the timeout; got {exit:?}"
    );
}

/// The payload `name`'s exit carries in `execution`'s trace, or `None` when
/// the span never closed.
fn exit_payload_of(execution: &kobako::Execution, name: &str) -> Option<Vec<(Key, Value)>> {
    let events = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded");
    let entry = events
        .iter()
        .find(|e| e.name == name && e.phase == Phase::Entry)
        .unwrap_or_else(|| panic!("the run records no {name} entry, so that part never started"));
    events
        .iter()
        .find(|e| e.phase == Phase::Exit && e.id == entry.id)
        .map(|e| e.payload.clone())
}

// @behavior OB-105
#[test]
fn a_guest_failure_closes_the_sandbox_guest_span_with_the_guests_exception() {
    let Some(sandbox) = real_sandbox_with(with_rate(1.0)) else {
        return;
    };
    let execution = sandbox.eval("raise 'boom'").expect("the guest ran");
    let root = exit_payload_of(&execution, "sandbox:invocation");

    assert_eq!(
        exit_payload_of(&execution, "sandbox:guest"),
        Some(vec![(
            Key::Borrowed("exception"),
            Value::List(vec![
                Value::Text("RuntimeError".into()),
                Value::Text("boom".into())
            ])
        )]),
        "a sampled script raising RuntimeError, 'boom' must close sandbox:guest with that class and \
         message, as it closes sandbox:invocation ({root:?})"
    );
}

// @behavior OB-106
#[test]
fn a_trap_closes_the_sandbox_guest_span_as_forced() {
    let mut options = with_rate(1.0);
    options.limits.timeout = Some(std::time::Duration::from_millis(50));
    let Some(sandbox) = real_sandbox_with(options) else {
        return;
    };
    let execution = sandbox.eval("loop {}").expect("the guest ran");

    assert_eq!(
        exit_payload_of(&execution, "sandbox:guest"),
        Some(vec![(Key::Borrowed("forced"), Value::Bool(true))]),
        "a sampled run past its 50 ms timeout must close sandbox:guest with forced: true and no exception"
    );
}
