//! The `wasi:cli` host: what a process starts with. wasmtime-wasi answers
//! its arguments and environment, its exit ends the run, and each standard
//! stream is another view of the pipe's end the guest inherited, so every
//! view writes into one capture.

use wasmtime::component::Resource;
use wasmtime_wasi::p2::bindings::cli::environment::Host as _;
use wasmtime_wasi::I32Exit;

use super::bindings::wasi::cli::{
    environment, exit, stderr, stdin, stdout, terminal_input, terminal_output, terminal_stderr,
    terminal_stdin, terminal_stdout,
};
use super::io::{InputStream, OutputStream, Stream};
use crate::invocation::Invocation;

/// A terminal, which no guest is handed: every standard stream is a pipe's
/// end, so `get-terminal-*` answers none.
pub enum Terminal {}

impl Invocation {
    /// The stream standard stream `fd` stands over.
    fn standard_stream(&self, fd: u32) -> wasmtime::Result<Stream> {
        self.wasi()
            .standard_stream(fd)
            .ok_or_else(|| wasmtime::Error::msg("a standard stream is missing"))
    }
}

impl environment::Host for Invocation {
    fn get_environment(&mut self) -> wasmtime::Result<Vec<(String, String)>> {
        wasmtime_wasi::cli::WasiCliView::cli(self.wasi_mut().ambient_mut()).get_environment()
    }

    fn get_arguments(&mut self) -> wasmtime::Result<Vec<String>> {
        wasmtime_wasi::cli::WasiCliView::cli(self.wasi_mut().ambient_mut()).get_arguments()
    }

    fn initial_cwd(&mut self) -> wasmtime::Result<Option<String>> {
        wasmtime_wasi::cli::WasiCliView::cli(self.wasi_mut().ambient_mut()).initial_cwd()
    }
}

impl exit::Host for Invocation {
    /// End the run with status 0 or 1, as wasmtime-wasi traps with `I32Exit`.
    fn exit(&mut self, status: Result<(), ()>) -> wasmtime::Result<()> {
        Err(I32Exit(i32::from(status.is_err())).into())
    }

    /// End the run with `status_code`.
    fn exit_with_code(&mut self, status_code: u8) -> wasmtime::Result<()> {
        Err(I32Exit(status_code.into()).into())
    }
}

impl stdin::Host for Invocation {
    fn get_stdin(&mut self) -> wasmtime::Result<Resource<InputStream>> {
        let stream = InputStream::new(self.standard_stream(0)?);
        self.table_mut().push(stream)
    }
}

impl stdout::Host for Invocation {
    fn get_stdout(&mut self) -> wasmtime::Result<Resource<OutputStream>> {
        let stream = OutputStream::new(self.standard_stream(1)?);
        self.table_mut().push(stream)
    }
}

impl stderr::Host for Invocation {
    fn get_stderr(&mut self) -> wasmtime::Result<Resource<OutputStream>> {
        let stream = OutputStream::new(self.standard_stream(2)?);
        self.table_mut().push(stream)
    }
}

impl terminal_input::Host for Invocation {}

impl terminal_input::HostTerminalInput for Invocation {
    fn drop(&mut self, handle: Resource<Terminal>) -> wasmtime::Result<()> {
        self.table_mut().delete(&handle).map(drop)
    }
}

impl terminal_output::Host for Invocation {}

impl terminal_output::HostTerminalOutput for Invocation {
    fn drop(&mut self, handle: Resource<Terminal>) -> wasmtime::Result<()> {
        self.table_mut().delete(&handle).map(drop)
    }
}

impl terminal_stdin::Host for Invocation {
    fn get_terminal_stdin(&mut self) -> wasmtime::Result<Option<Resource<Terminal>>> {
        Ok(None)
    }
}

impl terminal_stdout::Host for Invocation {
    fn get_terminal_stdout(&mut self) -> wasmtime::Result<Option<Resource<Terminal>>> {
        Ok(None)
    }
}

impl terminal_stderr::Host for Invocation {
    fn get_terminal_stderr(&mut self) -> wasmtime::Result<Option<Resource<Terminal>>> {
        Ok(None)
    }
}
