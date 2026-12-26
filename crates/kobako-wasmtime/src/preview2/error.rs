//! The host side of each WIT error a preview2 import answers, as wasmtime's
//! `trappable_error_type` gives one: a host method answers the guest's error or
//! traps through one `?`, and the generated glue turns it back into the WIT
//! error.

use kobako_runtime::Errno;

use super::bindings::wasi::filesystem::types as filesystem;
use super::bindings::wasi::http::types as http;
use super::bindings::wasi::sockets::network;

/// A call whose interruptible wait a signal that is not fatal ended, to make
/// again once its return took the signal, as Linux restarts a call that
/// answered ERESTARTSYS when its task has no handler for the signal.
#[derive(Debug)]
pub(crate) struct RestartCall;

impl std::fmt::Display for RestartCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a call to make again")
    }
}

impl std::error::Error for RestartCall {}

/// The error `E` the guest reads, or a trap ending the run, as wasmtime-wasi's
/// `TrappableError`.
#[derive(Debug)]
pub(crate) enum TrappableError<E> {
    Error(E),
    Trap(wasmtime::Error),
}

impl<E> TrappableError<E> {
    /// The error the guest reads, or the trap.
    pub(crate) fn downcast(self) -> wasmtime::Result<E> {
        match self {
            Self::Error(err) => Ok(err),
            Self::Trap(trap) => Err(trap),
        }
    }
}

impl<E> From<wasmtime::Error> for TrappableError<E> {
    fn from(trap: wasmtime::Error) -> Self {
        Self::Trap(trap)
    }
}

pub(crate) type FsError = TrappableError<filesystem::ErrorCode>;
pub(crate) type SocketError = TrappableError<network::ErrorCode>;
pub(crate) type HttpError = TrappableError<http::ErrorCode>;
pub(crate) type HeaderError = TrappableError<http::HeaderError>;

impl FsError {
    /// Whether the call is to be made again, as a wait a signal ended asks.
    pub(crate) fn is_restart(&self) -> bool {
        matches!(self, Self::Trap(trap) if trap.downcast_ref::<RestartCall>().is_some())
    }
}

/// A file's failure, by the code its POSIX name maps to; a call to make again
/// traps, so the host makes the call again.
impl From<Errno> for FsError {
    fn from(err: Errno) -> Self {
        match err {
            Errno::Restart => Self::Trap(wasmtime::Error::new(RestartCall)),
            err => Self::Error((&err).into()),
        }
    }
}

impl From<network::ErrorCode> for SocketError {
    fn from(code: network::ErrorCode) -> Self {
        Self::Error(code)
    }
}

/// A socket's failure, by the code its POSIX name maps to, as wasmtime-wasi's
/// `SocketError` takes an `io::Error`.
impl From<Errno> for SocketError {
    fn from(err: Errno) -> Self {
        Self::Error((&err).into())
    }
}

impl From<http::ErrorCode> for HttpError {
    fn from(code: http::ErrorCode) -> Self {
        Self::Error(code)
    }
}

impl From<http::HeaderError> for HeaderError {
    fn from(err: http::HeaderError) -> Self {
        Self::Error(err)
    }
}

/// A stream's failure, as wasmtime-wasi-io's `StreamError`: the end, an error
/// the guest may read, or a trap.
#[derive(Debug)]
pub(crate) enum StreamError {
    Closed,
    LastOperationFailed(Errno),
    Trap(wasmtime::Error),
}

impl From<wasmtime::Error> for StreamError {
    fn from(trap: wasmtime::Error) -> Self {
        Self::Trap(trap)
    }
}

/// A write's failure: a broken pipe is the stream's end, and anything else an
/// error the guest may read. A read's end is a read of nothing, so no failure
/// of one is.
impl From<Errno> for StreamError {
    fn from(err: Errno) -> Self {
        match err {
            Errno::BrokenPipe => Self::Closed,
            err => Self::LastOperationFailed(err),
        }
    }
}

/// A host method's answer split as the generated glue splits it: the trap
/// apart from the result the guest reads.
#[cfg(test)]
pub(crate) trait IntoAnswer<T, E> {
    fn into_answer(self) -> wasmtime::Result<Result<T, E>>;
}

#[cfg(test)]
impl<T, E> IntoAnswer<T, E> for Result<T, TrappableError<E>> {
    fn into_answer(self) -> wasmtime::Result<Result<T, E>> {
        match self {
            Ok(answer) => Ok(Ok(answer)),
            Err(TrappableError::Error(err)) => Ok(Err(err)),
            Err(TrappableError::Trap(trap)) => Err(trap),
        }
    }
}

#[cfg(test)]
impl<T> IntoAnswer<T, StreamError> for Result<T, StreamError> {
    fn into_answer(self) -> wasmtime::Result<Result<T, StreamError>> {
        match self {
            Err(StreamError::Trap(trap)) => Err(trap),
            answer => Ok(answer),
        }
    }
}
