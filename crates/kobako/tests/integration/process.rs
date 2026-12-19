//! `Sandbox::open` runs the bundled guest as a process beside the caller:
//! its standard streams over pipes, its status, and a kill.

#![cfg(feature = "wasmtime")]

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use kobako::{ArgumentKind, Error, ExitStatus, Options, RunPayload, Stdio, Verb};

// The status crosses in the guest's schema, so it is read as a host owning
// that schema reads it rather than through a feature.
use crate::common::host_schema::{self, Plain};
use crate::common::{real_sandbox, real_sandbox_with};

/// The exit status the run's payload carries; `None` for a run that ended
/// with no status of its own.
fn code(status: &ExitStatus) -> Option<i64> {
    match host_schema::decode(status.execution().payload().ok()?) {
        Ok(Plain::Int(code)) => Some(code),
        _ => None,
    }
}

/// The longest a test waits on a process, so one that never answers fails
/// the test instead of hanging the suite.
const MAX_WAIT: Duration = Duration::from_secs(10);

/// What `talk` answers on a thread of its own; past `MAX_WAIT` the test
/// fails naming what never happened.
fn within<T: Send + 'static>(never: &str, talk: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, answer) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(talk());
    });
    match answer.recv_timeout(MAX_WAIT) {
        Ok(answer) => answer,
        Err(RecvTimeoutError::Timeout) => panic!("{never} within {MAX_WAIT:?}"),
        Err(RecvTimeoutError::Disconnected) => panic!("{never}: the waiting thread panicked"),
    }
}

// @behavior PS-001
#[test]
fn a_process_reads_what_the_host_app_writes() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let mut child = sandbox
        .open(["-e", "while (line = $stdin.gets); print line.upcase; end"])
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let (line, status) = within("the echoed line and the process's end", move || {
        let mut stdin = child.stdin.take().expect("a piped stdin");
        let mut stdout = BufReader::new(child.stdout.take().expect("a piped stdout"));
        stdin.write_all(b"hello\n").expect("the line is written");
        let mut line = String::new();
        stdout.read_line(&mut line).expect("the line is read back");
        drop(stdin);
        (line, child.wait().expect("the run started"))
    });

    assert_eq!(
        (line.as_str(), code(&status)),
        ("HELLO\n", Some(0)),
        "Sandbox::open of a script echoing its stdin must hand each line back while it runs, then end with 0"
    );
}

// @behavior PS-007
#[test]
fn a_captured_output_lands_on_the_execution() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let child = sandbox
        .open(["-e", "print 'kept'"])
        .stdin(Stdio::Null)
        .stdout(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let piped = child.stdout.is_some();
    let status = within("the process's end", move || {
        child.wait().expect("the run started")
    });

    assert_eq!(
        (piped, status.execution().stdout()),
        (false, &b"kept"[..]),
        "Sandbox::open with a captured stdout must hand no pipe, and keep the output on the Execution"
    );
}

// @behavior PS-004
#[test]
fn an_escaping_exception_ends_with_status_one() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let mut child = sandbox
        .open(["-e", "raise ArgumentError, 'boom'"])
        .stdin(Stdio::Null)
        .stdout(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let (stderr, status) = within("the stderr's end and the process's end", move || {
        let mut stderr = String::new();
        child
            .stderr
            .take()
            .expect("a piped stderr")
            .read_to_string(&mut stderr)
            .expect("the stderr reads to its end");
        (stderr, child.wait().expect("the run started"))
    });

    assert_eq!(
        (code(&status), stderr.contains("boom (ArgumentError)")),
        (Some(1), true),
        "Sandbox::open of a script raising unrescued must end with 1, its message and class on the stderr"
    );
}

// @behavior PS-012
#[test]
fn killing_a_process_ends_its_run() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let mut child = sandbox
        .open(["-e", "$stdout.puts 'ready'; $stdout.flush; $stdin.read"])
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let status = within("the killed process's end", move || {
        let stdin = child.stdin.take();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().expect("a piped stdout"))
            .read_line(&mut ready)
            .expect("the script says it is ready");
        child.kill();
        let status = child.wait().expect("the run started");
        drop(stdin);
        status
    });

    assert!(
        code(&status).is_none() && status.execution().payload().is_err(),
        "Sandbox::open of a script waiting on a stdin never closed must end once killed, with no status, \
         got {status:?}"
    );
}

// @behavior PS-017
#[cfg(feature = "msgpack")]
#[test]
fn a_scripts_exit_bang_ends_with_the_status_it_gives() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let ended = |script: &str| {
        sandbox
            .open(["-e", script])
            .stdin(Stdio::Null)
            .stdout(Stdio::Capture)
            .stderr(Stdio::Capture)
            .spawn()
            .map(|child| within("the process's end", move || child.wait()))
            .and_then(|status| status)
            .map(|status| {
                let stderr = String::from_utf8_lossy(status.execution().stderr());
                (
                    status.code(),
                    status.success(),
                    stderr.contains("RangeError"),
                )
            })
            .expect("the run started")
    };

    assert_eq!(
        [
            ended("exit!(0)"),
            ended("exit!(4)"),
            ended("exit!(false)"),
            ended("exit!"),
            ended("exit!(2**40)")
        ],
        [
            (Some(0), true, false),
            (Some(4), false, false),
            (Some(1), false, false),
            (Some(1), false, false),
            (Some(1), false, true)
        ],
        "Sandbox::open of exit!(0), exit!(4), exit!(false), exit!, and exit!(2**40) must end with \
         0, 4, 1, 1, and 1, only the first a success and the last raising RangeError, as CRuby's exit! does"
    );
}

// @behavior PS-015
#[cfg(feature = "msgpack")]
#[test]
fn a_scripts_exit_ends_with_the_status_it_gives() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let ended = |script: &str| {
        let child = sandbox
            .open(["-e", script])
            .stdin(Stdio::Null)
            .stdout(Stdio::Capture)
            .stderr(Stdio::Capture)
            .spawn()
            .expect("the process starts");
        let status = within("the process's end", move || {
            child.wait().expect("the run started")
        });
        let stderr = String::from_utf8_lossy(status.execution().stderr());
        (
            status.code(),
            status.success(),
            stderr.contains("RangeError"),
        )
    };

    assert_eq!(
        [
            ended("exit(3)"),
            ended("exit(true)"),
            ended("exit(false)"),
            ended("raise SystemExit"),
            ended("exit(2**40)")
        ],
        [
            (Some(3), false, false),
            (Some(0), true, false),
            (Some(1), false, false),
            (Some(0), true, false),
            (Some(1), false, true)
        ],
        "ExitStatus::code of Sandbox::open running exit(3), exit(true), exit(false), raise SystemExit, and \
         exit(2**40) must answer 3, 0, 1, 0, and 1, only the last raising RangeError, as CRuby's exit does"
    );
}

// @behavior PS-020
#[cfg(feature = "msgpack")]
#[test]
fn a_preview1_guest_traps_on_an_exit_bang_status_of_126() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let child = sandbox
        .open(["-e", "exit!(126)"])
        .stdin(Stdio::Null)
        .stdout(Stdio::Capture)
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let status = within("the process's end", move || {
        child.wait().expect("the run started")
    });

    assert!(
        matches!(status.execution().payload(), Err(Error::Trap(_))) && status.code().is_none(),
        "Sandbox::open of exit!(126) on a Guest Binary built for preview1 must fail its status with Trap \
         and leave ExitStatus::code None; got {status:?}"
    );
}

// @behavior PS-006
#[test]
fn a_null_stdin_reads_its_end_at_once() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let mut child = sandbox
        .open(["-e", "p $stdin.read"])
        .stdin(Stdio::Null)
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let handed = child.stdin.is_some();
    let read = within("the stdout's end and the process's end", move || {
        let mut read = String::new();
        child
            .stdout
            .take()
            .expect("a piped stdout")
            .read_to_string(&mut read)
            .expect("the stdout reads to its end");
        child.wait().expect("the run started");
        read
    });

    assert_eq!(
        (handed, read.as_str()),
        (false, "\"\"\n"),
        "Sandbox::open with a null stdin must hand no stdin, and the script must read the end at once"
    );
}

// @behavior PS-008
#[test]
fn a_piped_output_is_absent_from_the_execution() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let mut child = sandbox
        .open(["-e", "puts 'line'; warn 'note'"])
        .stdin(Stdio::Null)
        .spawn()
        .expect("the process starts");
    let (read, status) = within("the outputs' ends and the process's end", move || {
        let mut read = String::new();
        child
            .stdout
            .take()
            .expect("a piped stdout")
            .read_to_string(&mut read)
            .expect("the stdout reads to its end");
        child
            .stderr
            .take()
            .expect("a piped stderr")
            .read_to_string(&mut read)
            .expect("the stderr reads to its end");
        (read, child.wait().expect("the run started"))
    });

    assert_eq!(
        (
            read.as_str(),
            status.execution().stdout(),
            status.execution().stderr()
        ),
        ("line\nnote\n", &b""[..], &b""[..]),
        "Sandbox::open with every stream piped must hand the output to the pipes and leave the Execution's \
         stdout and stderr empty"
    );
}

// @behavior PS-009
#[test]
fn a_process_past_its_timeout_fails_its_status() {
    let mut options = Options::default();
    options.limits.timeout = Some(Duration::from_millis(200));
    let Some(sandbox) = real_sandbox_with(options) else {
        return;
    };
    let mut child = sandbox
        .open(["-e", "$stdin.read"])
        .stdout(Stdio::Capture)
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let status = within("the process's end past its timeout", move || {
        let held = child.stdin.take();
        let status = child.wait().expect("the run started");
        drop(held);
        status
    });

    assert!(
        matches!(status.execution().payload(), Err(Error::Timeout(_))),
        "Sandbox::open of a script waiting on a stdin never closed must fail its status with Timeout past a \
         200 ms timeout, as eval does; got {status:?}"
    );
}

// @behavior PS-030
#[test]
fn a_process_writing_to_an_output_never_read_fails_its_status() {
    let mut options = Options::default();
    options.limits.timeout = Some(Duration::from_millis(200));
    let Some(sandbox) = real_sandbox_with(options) else {
        return;
    };
    let mut child = sandbox
        .open(["-e", "$stdout.write('y' * 1_000_000)"])
        .stdin(Stdio::Null)
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let status = within("the process's end past its timeout", move || {
        let unread = child.stdout.take();
        let status = child.wait().expect("the run started");
        drop(unread);
        status
    });

    assert!(
        matches!(status.execution().payload(), Err(Error::Timeout(_))),
        "Sandbox::open of a script writing more than a pipe holds to a stdout never read must fail its status \
         with Timeout past a 200 ms timeout; got {status:?}"
    );
}

// @behavior PS-027
#[test]
fn a_process_the_memory_budget_stops_fails_its_status_as_eval_does() {
    let mut options = Options::default();
    options.limits.memory_limit = Some(2 << 20);
    let Some(sandbox) = real_sandbox_with(options) else {
        return;
    };
    let child = sandbox
        .open(["-e", r#"a = []; loop { a << ("x" * 100_000) }"#])
        .stdin(Stdio::Null)
        .stdout(Stdio::Capture)
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let status = within("the process's end at its memory budget", move || {
        child.wait().expect("the run started")
    });

    assert!(
        matches!(status.execution().payload(), Err(Error::MemoryLimit(_))),
        "Sandbox::open of a script allocating past its memory budget must fail its status with MemoryLimit, \
         as eval does, never end with a status; got {status:?}"
    );
}

// @behavior PS-010
#[cfg(feature = "msgpack")]
#[test]
fn the_overrides_reach_the_process_before_it_starts() {
    use kobako::msgpack::ValueReceiver;

    use crate::common::AnswersFixed;

    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .bind_fillable("Store")
        .expect("a constant path binds");
    let mut child = sandbox
        .open(["-e", "print Store.get(1)"])
        .stdin(Stdio::Null)
        .stderr(Stdio::Capture)
        .overrides(|ctx| ctx.bind("Store", AnswersFixed("filled").into_receiver()))
        .spawn()
        .expect("the process starts");
    let read = within("the stdout's end and the process's end", move || {
        let mut read = String::new();
        child
            .stdout
            .take()
            .expect("a piped stdout")
            .read_to_string(&mut read)
            .expect("the stdout reads to its end");
        child.wait().expect("the run started");
        read
    });

    assert_eq!(
        read, "filled",
        "Command::overrides filling a fillable Service must let the process reach the object it bound"
    );
}

// @behavior PS-013
#[test]
fn a_piped_output_is_not_held_to_the_output_cap() {
    let mut options = Options::default();
    options.limits.stdout_limit = Some(16);
    let Some(sandbox) = real_sandbox_with(options) else {
        return;
    };
    let mut child = sandbox
        .open(["-e", "print 'x' * 1000"])
        .stdin(Stdio::Null)
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let read = within("the stdout's end and the process's end", move || {
        let mut read = Vec::new();
        child
            .stdout
            .take()
            .expect("a piped stdout")
            .read_to_end(&mut read)
            .expect("the stdout reads to its end");
        child.wait().expect("the run started");
        read.len()
    });

    assert_eq!(
        read, 1000,
        "Sandbox::open with a piped stdout under a 16-byte stdout cap must hand the Host App every byte, \
         since the cap bounds a capture the run holds"
    );
}

// @behavior PS-018
#[test]
fn a_write_to_an_output_no_longer_read_raises_epipe() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let loop_script = "loop { puts 'x' * 100 }";
    let rescued =
        format!("begin; {loop_script}; rescue Errno::EPIPE => e; $stderr.print e.class; end");
    let ending_once_stdout_drops = |script: &str| {
        let mut child = sandbox
            .open(["-e", script])
            .stdin(Stdio::Null)
            .stderr(Stdio::Capture)
            .spawn()
            .expect("the process starts");
        let status = within("the process's end once its stdout was dropped", move || {
            let mut stdout = BufReader::new(child.stdout.take().expect("a piped stdout"));
            stdout
                .read_line(&mut String::new())
                .expect("a first line is read");
            drop(stdout);
            child.wait().expect("the run started")
        });
        let stderr = String::from_utf8_lossy(status.execution().stderr()).into_owned();
        (code(&status), stderr.contains("Errno::EPIPE"))
    };

    assert_eq!(
        [
            ending_once_stdout_drops(&rescued),
            ending_once_stdout_drops(loop_script)
        ],
        [(Some(0), true), (Some(1), true)],
        "Sandbox::open of a script printing to a stdout the Host App dropped must raise Errno::EPIPE in it, \
         and one left unrescued must end with status 1 naming it, as no signal reaches the guest"
    );
}

#[test]
fn a_stream_given_a_setting_it_cannot_take_is_refused() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let refused = sandbox
        .open(["-e", "1"])
        .stdin(Stdio::Capture)
        .spawn()
        .err();

    assert!(
        matches!(
            refused,
            Some(Error::Argument {
                kind: ArgumentKind::Stdio,
                ..
            })
        ),
        "Sandbox::open must refuse a captured stdin before any run starts"
    );
}

#[test]
fn an_argument_holding_a_nul_is_refused() {
    let Some(sandbox) = real_sandbox() else {
        return;
    };
    let refused = sandbox.open(["-e", "p ARGV", "a\0b"]).spawn().err();

    assert!(
        matches!(
            refused,
            Some(Error::Argument {
                kind: ArgumentKind::Nul,
                ..
            })
        ),
        "Sandbox::open must refuse an argument holding a NUL, which WASI cannot hand over"
    );
}

// @behavior S-314
#[test]
fn an_execution_names_the_verb_that_ran_it() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .preload("Worker", "Worker = ->(*) { 1 }")
        .expect("preload the entrypoint");
    let child = sandbox
        .open(["-e", "exit 0"])
        .stdin(Stdio::Null)
        .stdout(Stdio::Capture)
        .stderr(Stdio::Capture)
        .spawn()
        .expect("the process starts");
    let opened = within("the process's end", move || {
        child.wait().expect("the run started")
    });
    let evaluated = sandbox.eval("1").expect("the invocation runs");
    let ran = sandbox
        .run(
            "Worker",
            RunPayload::from_bytes(host_schema::arguments(&[])),
        )
        .expect("the invocation runs");
    let failed = sandbox.eval("raise 'x'").expect("the invocation runs");

    assert_eq!(
        [
            evaluated.verb(),
            ran.verb(),
            opened.execution().verb(),
            failed.verb()
        ],
        [Verb::Eval, Verb::Run, Verb::Open, Verb::Eval],
        "Sandbox::eval, run, and open must each leave an Execution naming its verb, \
         and an eval that raised must still name eval"
    );
}
