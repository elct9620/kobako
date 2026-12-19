//! The `wasi:cli` host: what a process starts with. Its arguments and
//! environment are the ones preview1's `args_get` and `environ_get` read, its
//! exit ends the run as `proc_exit` does, and each standard stream is another
//! view of the pipe's end preview1's descriptor stands over, so both
//! encodings write into one capture.

use wasmtime_wasi::p2::bindings::cli::environment::Host as _;
use wasmtime_wasi::I32Exit;

use super::bindings::wasi_cli_terminal_input_0_2_12::TerminalInput;
use super::bindings::wasi_cli_terminal_output_0_2_12::TerminalOutput;
use super::bindings::wasi_io_streams_0_2_12::{InputStream, OutputStream};
use super::bindings::CliHost;
use super::io::{self, Stream};
use crate::invocation::Invocation;

/// A terminal, which no guest is handed: every standard stream is a pipe's
/// end, so `get-terminal-*` answers none.
pub(crate) enum Terminal {}

impl Invocation {
    /// The stream standard descriptor `fd` stands over.
    fn standard_stream(&self, fd: u32) -> wasmtime::Result<Stream> {
        self.wasi()
            .standard_stream(fd)
            .ok_or_else(|| wasmtime::Error::msg("a standard stream is missing"))
    }
}

impl CliHost for Invocation {
    fn environment_get_environment(&mut self) -> wasmtime::Result<Vec<(String, String)>> {
        wasmtime_wasi::cli::WasiCliView::cli(self.wasi_mut().ctx_mut()).get_environment()
    }

    fn environment_get_arguments(&mut self) -> wasmtime::Result<Vec<String>> {
        wasmtime_wasi::cli::WasiCliView::cli(self.wasi_mut().ctx_mut()).get_arguments()
    }

    fn environment_initial_cwd(&mut self) -> wasmtime::Result<Option<String>> {
        wasmtime_wasi::cli::WasiCliView::cli(self.wasi_mut().ctx_mut()).initial_cwd()
    }

    /// End the run with status 0 or 1, as wasmtime-wasi traps with `I32Exit`.
    fn exit_exit(&mut self, status: Result<(), ()>) -> wasmtime::Result<()> {
        Err(I32Exit(i32::from(status.is_err())).into())
    }

    /// End the run with `status_code`, as `proc_exit` does.
    fn exit_exit_with_code(&mut self, status_code: u8) -> wasmtime::Result<()> {
        Err(I32Exit(status_code.into()).into())
    }

    fn stdin_get_stdin(&mut self) -> wasmtime::Result<InputStream> {
        let stream = io::InputStream::new(self.standard_stream(0)?);
        self.table_mut().push(stream)
    }

    fn stdout_get_stdout(&mut self) -> wasmtime::Result<OutputStream> {
        let stream = io::OutputStream::new(self.standard_stream(1)?);
        self.table_mut().push(stream)
    }

    fn stderr_get_stderr(&mut self) -> wasmtime::Result<OutputStream> {
        let stream = io::OutputStream::new(self.standard_stream(2)?);
        self.table_mut().push(stream)
    }

    fn terminal_input_terminal_input_drop(
        &mut self,
        handle: TerminalInput,
    ) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }

    fn terminal_output_terminal_output_drop(
        &mut self,
        handle: TerminalOutput,
    ) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }

    fn terminal_stdin_get_terminal_stdin(&mut self) -> wasmtime::Result<Option<TerminalInput>> {
        Ok(None)
    }

    fn terminal_stdout_get_terminal_stdout(&mut self) -> wasmtime::Result<Option<TerminalOutput>> {
        Ok(None)
    }

    fn terminal_stderr_get_terminal_stderr(&mut self) -> wasmtime::Result<Option<TerminalOutput>> {
        Ok(None)
    }
}
