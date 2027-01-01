//! Running the guest as a process beside the caller, as `std::process` runs
//! a command: its arguments, its standard streams, and how it ended.

use std::io::{self, PipeReader, PipeWriter};
use std::thread::{self, JoinHandle};

use kobako_runtime::error::SetupError;
use kobako_runtime::filesystem::{FMode, child_pipe};
use kobako_runtime::runtime::{ChildPipes, Entry};
use kobako_runtime::sched::Task;

use super::context::collect_overrides;
use super::{Context, Sandbox};
use crate::error::{ArgumentKind, Error};
use crate::execution::Execution;

/// Where one standard stream of a process goes, as `std::process::Stdio`
/// sets one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Stdio {
    /// A pipe whose far end the `Child` holds.
    #[default]
    Piped,
    /// The run's capture, read off the `Execution`; for an output only.
    Capture,
    /// Nothing: the input reads its end at once; for the input only.
    Null,
}

/// The overrides a process applies, as `eval_with` takes them.
type OverridesFn<'a> = Box<dyn FnOnce(&mut Context<'_>) -> Result<(), Error> + 'a>;

/// A process to start from a Sandbox, as `std::process::Command` builds one.
/// Each stream is piped until set otherwise.
#[must_use = "a Command runs nothing until spawned"]
pub struct Command<'a> {
    sandbox: &'a Sandbox,
    argv: Vec<String>,
    stdin: Stdio,
    stdout: Stdio,
    stderr: Stdio,
    overrides: Option<OverridesFn<'a>>,
}

impl Sandbox {
    /// A process running the guest from `argv`, as `ruby` takes its
    /// arguments: a program from `-e` or a path, and every word after it in
    /// `ARGV`. The standard input is never the program's source. A Guest
    /// Binary that is a program of its own takes `argv` as its arguments
    /// instead, and runs through here alone.
    pub fn open<I, S>(&self, argv: I) -> Command<'_>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Command {
            sandbox: self,
            argv: argv.into_iter().map(Into::into).collect(),
            stdin: Stdio::Piped,
            stdout: Stdio::Piped,
            stderr: Stdio::Piped,
            overrides: None,
        }
    }
}

impl<'a> Command<'a> {
    /// Where the standard input comes from: `Piped` or `Null`.
    pub fn stdin(mut self, stdio: Stdio) -> Self {
        self.stdin = stdio;
        self
    }

    /// Where the standard output goes: `Piped` or `Capture`.
    pub fn stdout(mut self, stdio: Stdio) -> Self {
        self.stdout = stdio;
        self
    }

    /// Where the standard error goes: `Piped` or `Capture`.
    pub fn stderr(mut self, stdio: Stdio) -> Self {
        self.stderr = stdio;
        self
    }

    /// Override declared bindings for this run, as `eval_with` does. The
    /// closure runs on the caller's thread, before the process starts.
    pub fn overrides<F>(mut self, overrides: F) -> Self
    where
        F: FnOnce(&mut Context<'_>) -> Result<(), Error> + 'a,
    {
        self.overrides = Some(Box::new(overrides));
        self
    }

    /// Start the process on a thread of its own. Fails with
    /// `Error::Argument` for a stream given a setting it cannot take or
    /// an argument holding a NUL byte, and as `eval` fails for a run that
    /// cannot begin.
    pub fn spawn(self) -> Result<Child, Error> {
        if let Some(arg) = self.argv.iter().find(|arg| arg.contains('\0')) {
            return Err(Error::argument(
                ArgumentKind::Nul,
                format!("argument {arg:?} contains a NUL byte"),
            ));
        }
        check_stdio(self.stdin, Stdio::Null, "stdin")?;
        check_stdio(self.stdout, Stdio::Capture, "stdout")?;
        check_stdio(self.stderr, Stdio::Capture, "stderr")?;
        let (catalog, handles) = self.sandbox.begin_invocation()?;
        let overrides =
            collect_overrides(&catalog, self.overrides.unwrap_or(Box::new(|_| Ok(()))))?;
        let invocation = self.sandbox.prepare(catalog, handles, overrides);
        let (stdin, guest_stdin) =
            open_pipe(self.stdin, FMode::READ, |(reader, writer)| (writer, reader))?;
        let (stdout, guest_stdout) = open_pipe(self.stdout, FMode::WRITE, |ends| ends)?;
        let (stderr, guest_stderr) = open_pipe(self.stderr, FMode::WRITE, |ends| ends)?;
        let entry = Entry::Main {
            argv: self.argv,
            pipes: ChildPipes {
                stdin: guest_stdin,
                stdout: guest_stdout,
                stderr: guest_stderr,
            },
        };
        let task = Task::default();
        let run = {
            let task = task.clone();
            thread::Builder::new()
                .name("kobako-process".into())
                .spawn(move || task.carry(|| invocation.run(entry)))
                .map_err(setup_error)?
        };
        Ok(Child {
            stdin,
            stdout,
            stderr,
            task,
            run,
        })
    }
}

/// Refuse `stdio` unless it is `Piped` or the `other` this stream takes.
fn check_stdio(stdio: Stdio, other: Stdio, stream: &str) -> Result<(), Error> {
    if stdio == Stdio::Piped || stdio == other {
        return Ok(());
    }
    Err(Error::argument(
        ArgumentKind::Stdio,
        format!("{stream} must be Piped or {other:?}, got {stdio:?}"),
    ))
}

/// The caller's end and the guest's end of a new pipe for a piped stream the
/// guest holds as `guest`, which `ends` orders from the pipe's reader and
/// writer; none otherwise.
fn open_pipe<C, G>(
    stdio: Stdio,
    guest: FMode,
    ends: impl FnOnce((PipeReader, PipeWriter)) -> (C, G),
) -> Result<(Option<C>, Option<G>), Error> {
    if stdio != Stdio::Piped {
        return Ok((None, None));
    }
    let (caller, guest_end) = ends(child_pipe(guest).map_err(setup_error)?);
    Ok((Some(caller), Some(guest_end)))
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "a converter `map_err` takes by name, shaped as `From` is"
)]
fn setup_error(err: io::Error) -> Error {
    Error::Setup(SetupError::Intact(format!(
        "the process could not start: {err}"
    )))
}

/// A running process, as `std::process::Child`: the caller's end of each
/// piped stream, taken as needed.
pub struct Child {
    /// The standard input to write, for a piped one; the guest reads its
    /// end once this is dropped.
    pub stdin: Option<PipeWriter>,
    /// The standard output to read, for a piped one.
    pub stdout: Option<PipeReader>,
    /// The standard error to read, for a piped one.
    pub stderr: Option<PipeReader>,
    task: Task,
    run: JoinHandle<Result<Execution, Error>>,
}

impl Child {
    /// Stop the run, as a fatal signal ends a process; `wait` then answers
    /// it as a trap.
    pub fn kill(&self) {
        self.task.interrupt();
    }

    /// Drop the standard input, so the guest reads its end, and wait for the
    /// run to end. `Err` means the run never started; a trap rides the
    /// status.
    pub fn wait(mut self) -> Result<ExitStatus, Error> {
        drop(self.stdin.take());
        match self.run.join() {
            Ok(execution) => execution.map(|execution| ExitStatus { execution }),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
}

/// How a process ended, as `std::process::ExitStatus`: the `Execution` of
/// its run, whose payload is the exit status, or `Error::Exit` for one the
/// script's `exit!` or a command gave, since only a Codec writes a payload. A piped
/// stream leaves its capture on the `Execution` empty.
#[derive(Debug)]
pub struct ExitStatus {
    execution: Execution,
}

impl ExitStatus {
    /// The record of the run: its usage, its captures, and a trap or an
    /// `exit!` as its payload's `Err`.
    pub fn execution(&self) -> &Execution {
        &self.execution
    }
}
