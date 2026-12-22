//! `Sandbox::open` runs a command, a Guest Binary that exports a program's own
//! entry and serves no script.

#![cfg(all(feature = "msgpack", feature = "wasmtime"))]

use std::io::{Read, Write};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use kobako::filesystem::Tmpfs;
use kobako::msgpack::{Value, ValueReceiver};
use kobako::{
    Access, Error, ExitStatus, Filesystem, MountRequest, Options, RunPayload, Sandbox, Stdio,
};

use crate::common::AnswersFixed;

const COMMAND: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test/fixtures/component_command.wat"
);
const BOTH_ENTRIES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test/fixtures/component_command_beside_downcall.wat"
);
const PREVIEW1_COMMAND: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test/fixtures/minimal_command_alone.wat"
);

/// A Sandbox over the Guest Binary at `path`, whose timeout ends a process
/// that never answers so its test fails instead of hanging the suite.
fn sandbox_over(path: &str) -> Sandbox {
    let mut options = Options::default();
    options.limits.timeout = Some(Duration::from_secs(10));
    Sandbox::new(path, options).expect("the command must load")
}

/// What the command of `sandbox` opened with `argv` and `input` wrote, and the
/// status it ended with.
fn converse(sandbox: &Sandbox, argv: &[&str], input: &str) -> (String, Option<i32>) {
    let (output, status) = run_to_its_end(sandbox, argv, input);
    (output, status.code())
}

/// As `converse`, with the whole record of how the command ended.
fn run_to_its_end(sandbox: &Sandbox, argv: &[&str], input: &str) -> (String, ExitStatus) {
    let mut child = sandbox
        .open(argv.iter().copied())
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the command starts");
    let mut stdin = child.stdin.take().expect("a piped stdin");
    let input = input.to_string();
    // A command that never reads its stdin refuses the write.
    let feed = thread::spawn(move || drop(stdin.write_all(input.as_bytes())));
    let mut output = String::new();
    child
        .stdout
        .take()
        .expect("a piped stdout")
        .read_to_string(&mut output)
        .expect("the command's output is UTF-8");
    feed.join().expect("the feeding thread ends");
    (output, child.wait().expect("the run started"))
}

// @behavior PS-031
#[test]
fn a_command_reads_its_arguments_and_input_and_writes_its_output() {
    assert_eq!(
        converse(&sandbox_over(COMMAND), &["echo", "hello"], " world"),
        ("hello world".to_string(), Some(0)),
        "Sandbox::open over a command must hand it its arguments and its stdin, hand back its \
         stdout, and end with 0"
    );
}

// @behavior PS-032
#[test]
fn a_command_ends_with_the_status_it_gives() {
    let sandbox = sandbox_over(COMMAND);

    assert_eq!(
        ["fail", "xexit"].map(|mode| converse(&sandbox, &[mode], "").1),
        [Some(1), Some(7)],
        "Sandbox::open over a command must end with 1 when the command fails, and with the \
         status it exits with otherwise"
    );
}

// @behavior PS-033
#[test]
fn a_command_calls_a_service() {
    let mut sandbox = sandbox_over(COMMAND);
    sandbox
        .bind("S", AnswersFixed("called").into_receiver())
        .expect("bind the Service");

    assert_eq!(
        converse(&sandbox, &["call"], "").0,
        "called",
        "a command opened through Sandbox::open must reach a bound Service and read what it answers"
    );
}

// @behavior PS-034
#[test]
fn a_command_serves_no_script() {
    let sandbox = sandbox_over(COMMAND);
    let runs = [
        sandbox.eval("1"),
        sandbox.run("Main", RunPayload::from_bytes(Vec::new())),
    ];

    assert_eq!(
        runs.map(
            |run| match run.expect("the invocation is answered").payload() {
                Err(Error::Sandbox(failure)) => failure.message.contains("start it with #open"),
                _ => false,
            }
        ),
        [true, true],
        "Sandbox::eval and Sandbox::run over a command must each fail naming Sandbox::open as \
         what starts it"
    );
}

// @behavior PS-035
#[test]
fn a_guest_exporting_a_downcall_is_entered_through_it() {
    let execution = sandbox_over(BOTH_ENTRIES)
        .eval("")
        .expect("the invocation is answered");

    assert!(
        matches!(execution.value(), Ok(Value::Nil)),
        "Sandbox::eval over a Guest Binary exporting a command's entry beside its downcall must \
         be answered by the downcall"
    );
}

// @behavior PS-036
#[test]
fn a_preview1_command_reads_a_mount_through_its_policy() {
    let endings = [true, false].map(|allows| {
        let mut sandbox = sandbox_over(PREVIEW1_COMMAND);
        let note = [("note.txt", "kept")].into_iter().collect::<Tmpfs>();
        sandbox
            .mount_with_policy(
                "/",
                Filesystem::new(note).expect("the instance must stand"),
                Access::Read,
                Arc::new(move |_: &MountRequest<'_>| allows),
            )
            .expect("mount the note");
        converse(&sandbox, &[], "")
    });

    assert_eq!(
        endings,
        [("kept".to_string(), Some(0)), (String::new(), Some(1))],
        "Sandbox::open over a core module exporting _start alone must run it over a Mount, and \
         end with 1 once the Mount's Policy refuses the file it opens"
    );
}

// @behavior PS-037
#[test]
fn a_command_never_asking_for_its_preamble_refuses_a_critical_flag() {
    let mut sandbox = sandbox_over(COMMAND);
    sandbox.flag("no_such_flag", "").expect("set the flag");
    let (output, status) = run_to_its_end(&sandbox, &["echo", "ran"], "");

    assert!(
        matches!(
            status.execution().payload(),
            Err(Error::UnsupportedFlag(failure)) if failure.message.contains("no_such_flag")
        ) && output.is_empty(),
        "Sandbox::open over a command importing no preamble must fail as Error::UnsupportedFlag \
         naming the critical flag before the command writes anything"
    );
}
