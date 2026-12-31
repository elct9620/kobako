//! What a run on the Rust SDK records of itself, read off its `Execution`:
//! the invocation as the root around its instantiation and its guest, and nothing at
//! all for a run its Sandbox's `sample_rate` left out.

#![cfg(feature = "wasmtime")]

use std::sync::Arc;

use crate::common::host_schema::{self, Plain};
use crate::common::real_sandbox_with;
use kobako::egress::{Connection, Endpoint, Protocol};
use kobako::net::Mock;
use kobako::trace::{Key, Phase, Value};
use kobako::{
    ArgumentKind, Error, Fault, FaultKind, Handles, OkMessage, Options, Receiver, Sandbox, Yielder,
};

/// A service that fails each call with the kind its method names, and leaves
/// `hidden` out of the guest's reach.
struct Refuses;

impl Receiver for Refuses {
    fn call(
        &self,
        method: &str,
        _payload: &[u8],
        _block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<OkMessage, Fault> {
        let kind = FaultKind::from_name(method).expect("the method names a kind");
        Err(Fault::new(kind, "no such key"))
    }

    fn responds_to_guest(&self, method: &str) -> bool {
        method != "hidden"
    }
}

/// The class and the message the first `service:call` of `script` closed with,
/// once `script` has rescued the failure and ended well.
fn service_failure_of(service: impl Receiver, script: &str) -> Option<(String, String)> {
    let mut sandbox = real_sandbox_with(with_rate(1.0))?;
    sandbox
        .bind("Host::Store", Arc::new(service))
        .expect("a constant path binds");
    let execution = sandbox.eval(script).expect("the guest ran");
    if let Err(error) = execution.payload() {
        panic!(
            "the guest must rescue the failure as {script:?} names it, yet it ended with {error}"
        );
    }
    match exit_payload_of(&execution, "service:call")?.as_slice() {
        [(Key::Borrowed("exception"), Value::List(pair))] => match pair.as_slice() {
            [Value::Text(class), Value::Text(message)] => Some((class.clone(), message.clone())),
            _ => None,
        },
        _ => None,
    }
}

// @behavior OB-036 OB-142 OB-143
#[test]
fn a_failed_service_call_closes_with_the_class_the_guest_reads() {
    if real_sandbox_with(with_rate(1.0)).is_none() {
        return;
    }
    let unreachable = "method :hidden is not exposed to the guest";
    for (method, class, message) in [
        ("runtime", "Kobako::ServiceError", "no such key"),
        ("argument", "Kobako::ServiceArgumentError", "no such key"),
        ("undefined", "Kobako::NoServiceError", "no such key"),
        ("internal", "Kobako::Transport::Error", "no such key"),
        ("hidden", "Kobako::NoServiceError", unreachable),
    ] {
        let script = format!(
            "begin; Host::Store.{method}; rescue {class} => e; raise if e.class != {class}; end"
        );
        assert_eq!(
            service_failure_of(Refuses, &script),
            Some((class.to_owned(), message.to_owned())),
            "a guest calling `{method}` on a Rust Service that fails must close its service:call \
             span with {class} and the message, the class the guest rescues"
        );
    }
}

// @behavior OB-143
#[test]
fn a_block_that_raises_closes_the_yielding_call_with_a_block_error() {
    if real_sandbox_with(with_rate(1.0)).is_none() {
        return;
    }
    assert_eq!(
        service_failure_of(
            YieldsOnce,
            "begin; Host::Store.call { raise 'mine' }; rescue => e; nil; end"
        )
        .map(|(class, _)| class),
        Some("Kobako::BlockError".to_owned()),
        "a guest block raising inside a Rust Service's yield must close the service:call span \
         with Kobako::BlockError"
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
    ) -> Result<OkMessage, Fault> {
        Ok(OkMessage::from(&vec![0xc0; (16 << 20) + 1][..]))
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

    assert_eq!(
        exit_payload_of(&execution, "service:call"),
        Some(vec![(
            Key::Borrowed("exception"),
            Value::List(vec![
                Value::Text("Kobako::SandboxError".into()),
                Value::Text(
                    "Sandbox could not write the Service's answer: message exceeds the size limit"
                        .into()
                )
            ])
        )]),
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
        (
            first.name,
            first.phase,
            first.parent,
            last.name,
            last.phase,
            last.id
        ),
        (
            "sandbox:invocation",
            Phase::Entry,
            None,
            "sandbox:invocation",
            Phase::Exit,
            first.id
        ),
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

    assert_eq!(
        exit_payload_of(&execution, "guest:instrument"),
        Some(vec![
            (Key::Borrowed("rows"), Value::Integer(2)),
            (Key::Borrowed("ratio"), Value::Float(1.5)),
        ]),
        "a guest's instrument block setting ratio: 1.5 on a payload of rows: 2 through Sandbox::eval must \
         close its guest:instrument span carrying both"
    );
}

// @behavior OB-147 OB-153
#[test]
fn a_refused_connect_records_what_refused_it() {
    let denials_of = |host: &str| {
        let mock = Arc::new(Mock::default());
        let mut options = with_rate(1.0);
        options.stack = mock.clone();
        options.resolver = mock;
        let mut sandbox = real_sandbox_with(options)?;
        sandbox
            .egress_with("db", |entry| {
                let endpoint = Endpoint::new("93.184.216.34", 5432).expect("an address stands");
                entry
                    .endpoint(endpoint.with_protocol(Protocol::Tcp))
                    .connect_policy(|connection: &Connection<'_>| {
                        connection.host != "93.184.216.34"
                    });
            })
            .expect("the entry is given before any run");
        let script = format!("begin; TCPSocket.new('{host}', 5432); rescue Errno::EACCES; end");
        let execution = sandbox.eval(&script).expect("the guest ran");
        let events = execution
            .events()
            .expect("a run at sample_rate 1.0 is recorded");
        let instants = events.iter().filter(|e| e.phase == Phase::Instant);
        Some(
            instants
                .map(|e| (e.name, e.payload.clone()))
                .collect::<Vec<_>>(),
        )
    };
    let (Some(by_rule), Some(by_policy)) =
        (denials_of("93.184.216.35"), denials_of("93.184.216.34"))
    else {
        return;
    };

    let denial = |host: &str, reason: &str| {
        let payload = vec![
            (Key::Borrowed("host"), Value::text(host)),
            (Key::Borrowed("port"), Value::Integer(5432)),
            (Key::Borrowed("protocol"), Value::text("tcp")),
            (Key::Borrowed("reason"), Value::text(reason)),
        ];
        vec![("net:deny_access", payload)]
    };
    assert_eq!(
        (by_rule, by_policy),
        (
            denial("93.184.216.35", "endpoint"),
            denial("93.184.216.34", "policy")
        ),
        "a guest's TCPSocket.new through Sandbox::egress_with must record one net:deny_access: reason \
         endpoint to an address no endpoint holds, and policy to one connect_policy refuses"
    );
}

// @behavior OB-158
#[test]
fn refused_connects_never_crowd_out_a_later_service_call() {
    let mock = Arc::new(Mock::default());
    let mut options = with_rate(1.0);
    options.stack = mock.clone();
    options.resolver = mock;
    let Some(mut sandbox) = real_sandbox_with(options) else {
        return;
    };
    sandbox
        .egress_with("db", |entry| {
            let endpoint = Endpoint::new("93.184.216.34", 5432).expect("an address stands");
            entry.endpoint(endpoint.with_protocol(Protocol::Tcp));
        })
        .expect("the entry is given before any run");
    sandbox
        .bind("Host::Store", Arc::new(Refuses))
        .expect("a constant path binds");
    let script =
        "1030.times { begin; TCPSocket.new('93.184.216.35', 5432); rescue Errno::EACCES; end }
                  begin; Host::Store.runtime; rescue Kobako::ServiceError; end";
    let execution = sandbox.eval(script).expect("the guest ran");
    let events = execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded");
    let entries_of = |name: &str| {
        events
            .iter()
            .filter(|e| (e.name, e.phase) == (name, Phase::Entry))
            .count()
    };
    assert_eq!(
        (entries_of("net:connect"), entries_of("service:call")),
        (1024, 1),
        "a guest refused 1,030 TCPSocket.new through Sandbox::egress_with must leave 1,024 net:connect spans, \
         and the service:call it makes afterwards must still be recorded"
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
        matches!(
            refused,
            Err(Error::Argument {
                kind: ArgumentKind::SampleRate,
                ..
            })
        ),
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
    ) -> Result<OkMessage, Fault> {
        let block = block.ok_or_else(|| Fault::new(FaultKind::Argument, "a block is required"))?;
        block
            .call_payload(&host_schema::encode(&Plain::List(Vec::new())))
            .map(|value| OkMessage::from(&*value))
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

    assert_eq!(
        exit_payload_of(&execution, "service:yield"),
        Some(vec![(
            Key::Borrowed("exception"),
            Value::List(vec![
                Value::Text("ArgumentError".into()),
                Value::Text("bad pair".into())
            ])
        )]),
        "a guest block raising ArgumentError, 'bad pair' inside a Rust service's yield must close its \
         service:yield span with that exception"
    );
}

// @behavior OB-113
#[test]
fn a_block_answer_too_large_for_a_message_closes_its_yield_with_that_failure() {
    // A guest `String` stops at 1 MiB, so the answer is many; room to build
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
                Value::Text("block result message exceeds the size limit".into())
            ])
        )]),
        "a guest block answering past the 16 MiB message cap inside a Rust service's yield must close \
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
    let root = exit_payload_of(&execution, "sandbox:invocation");

    assert!(
        matches!(&root, Some(payload) if matches!(payload.first(), Some((_, Value::List(pair))) if pair.first() == Some(&Value::Text("Timeout".into())))),
        "a guest block looping until a 100 ms timeout must end the run as Timeout on its root; got {root:?}"
    );
    assert_eq!(
        exit_payload_of(&execution, "service:call"),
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
    ) -> Result<OkMessage, Fault> {
        let block = block.ok_or_else(|| Fault::new(FaultKind::Argument, "a block is required"))?;
        let _ = block.call_payload(&host_schema::encode(&Plain::List(Vec::new())));
        Ok(OkMessage::from(&host_schema::encode(&Plain::Nil)[..]))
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

    assert_eq!(
        exit_payload_of(&execution, "service:call"),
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
    ) -> Result<OkMessage, Fault> {
        let block = block.ok_or_else(|| Fault::new(FaultKind::Argument, "a block is required"))?;
        let _ = block.call_payload(&host_schema::encode(&Plain::List(Vec::new())));
        Err(Fault::new(FaultKind::Runtime, "own failure"))
    }
}

// @behavior OB-095
#[test]
fn a_service_that_rescues_its_blocks_trap_and_fails_on_its_own_closes_its_call_with_its_own_failure()
 {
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
    let exit = exit_payload_of(&execution, "service:call");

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

// @behavior OB-123
#[test]
fn a_sandbox_recording_content_keeps_an_evaluations_source_and_what_it_answered() {
    let mut options = with_rate(1.0);
    options.trace_content = true;
    let Some(sandbox) = real_sandbox_with(options) else {
        return;
    };
    let execution = sandbox.eval("print 'hi'; 3").expect("the guest ran");
    let root = &execution
        .events()
        .expect("a run at sample_rate 1.0 is recorded")[0];

    assert_eq!(
        (
            root.payload.clone(),
            exit_payload_of(&execution, "sandbox:invocation")
        ),
        (
            vec![(Key::Borrowed("source"), Value::Text("print 'hi'; 3".into()))],
            Some(vec![
                (Key::Borrowed("result"), Value::Bytes(vec![3])),
                (Key::Borrowed("stdout"), Value::Text("hi".into())),
            ])
        ),
        "Sandbox::eval with Options::trace_content must record the script on its root entry, and its \
         answer in wire bytes and what it printed on its root exit"
    );
}
