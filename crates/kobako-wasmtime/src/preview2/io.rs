//! The `wasi:io` resources: the streams a guest reads and writes, the
//! files each stands on, their errors, and the pollables a wait holds; and
//! what the Wasm Driver answers each call on them. A blocking stream call and
//! `poll` wait on the runtime's wait primitive.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use kobako_runtime::Errno;
use kobako_runtime::filesystem::PIPE_BUF;
use kobako_runtime::net::{Exchange, RequestBody, TcpSock};
use kobako_runtime::profile::Profile;
use kobako_runtime::sched::stop_if_fatal;
use kobako_runtime::vfs::{File, PollMask};
use kobako_runtime::wait::{PollTable, do_poll};
use wasmtime::component::Resource;

use super::MAX_READ_SIZE_ALLOC;
use super::bindings::wasi::io::{error, poll, streams};
use super::bindings::wasi::sockets::network::IpAddressFamily;
use super::error::StreamError;
use crate::invocation::Invocation;
use crate::trap::trap_if_fatal;

/// The most one `blocking-write-and-flush` takes, past which `io.wit` says the
/// call traps.
const MAX_BLOCKING_WRITE: usize = 4096;

/// The most one `check-write` offers a file. Linux's `write` appends whole,
/// and a libc splits one at what it is offered, where another writer's lands
/// between; so this takes the longest String a guest's mruby holds. What a
/// write carries came out of the guest's own memory, which bounds it already.
const MAX_FILE_WRITE: usize = 1024 * 1024;

/// The zeroes `write-zeroes` writes, one past the most `check-write` offers
/// any stream. The process keeps one lot for every run, since a guest asks for
/// them with no memory of its own that `memory_limit` could bound.
static ZEROES: LazyLock<Vec<u8>> = LazyLock::new(|| vec![0; MAX_FILE_WRITE + 1]);

/// A file every view of it shares, as handles on one `struct file` do.
pub type SharedFile = Arc<Mutex<File>>;

/// The shared `file`, which a read or a write takes `&mut`.
pub(crate) fn lock(file: &SharedFile) -> MutexGuard<'_, File> {
    file.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One socket file every view of a guest socket shares, as handles on one
/// `struct file` share one `struct socket`: the protocol's half is `S`, and
/// the last view dropped releases the socket. It keeps the family the guest
/// made it of, as wasmtime's socket does, so an address of another family is
/// refused before the runtime is asked.
pub(crate) struct SocketFile<S> {
    pub(crate) sock: Arc<S>,
    pub(crate) family: IpAddressFamily,
    file: SharedFile,
}

impl<S> Clone for SocketFile<S> {
    fn clone(&self) -> Self {
        Self {
            sock: self.sock.clone(),
            family: self.family,
            file: self.file.clone(),
        }
    }
}

impl<S> SocketFile<S> {
    pub(crate) fn new(sock: Arc<S>, family: IpAddressFamily, file: File) -> Self {
        Self {
            sock,
            family,
            file: Arc::new(Mutex::new(file)),
        }
    }

    /// The file, which a read or a write takes `&mut`, so the views share it
    /// behind a lock.
    pub(crate) fn file(&self) -> MutexGuard<'_, File> {
        lock(&self.file)
    }

    /// Another view of the file, sharing the one the socket holds.
    pub(crate) fn shared_file(&self) -> SharedFile {
        self.file.clone()
    }
}

/// What an `input-stream` or an `output-stream` reads or writes: a socket's
/// file, whose socket holds what was written until the host takes it; a
/// request body's file, whose buffer holds it until the seam takes it; a
/// descriptor's file at a position of the stream's own; or any other file.
#[derive(Clone)]
pub(crate) enum Stream {
    Socket(SocketFile<TcpSock>),
    RequestBody(Arc<RequestBody>, SharedFile),
    At(SharedFile, Arc<StreamPosition>),
    File(SharedFile),
}

/// Where a stream over a descriptor reads or writes next, apart from any
/// other stream's and the descriptor's own, as `filesystem.wit` has each
/// stream keep its offset; one that appends writes at the file's end.
pub(crate) struct StreamPosition {
    pos: AtomicU64,
    append: bool,
}

impl StreamPosition {
    pub(crate) fn at(pos: u64) -> Arc<Self> {
        Arc::new(Self {
            pos: AtomicU64::new(pos),
            append: false,
        })
    }

    /// A position at the file's end, wherever that is as the stream writes.
    pub(crate) fn at_end() -> Arc<Self> {
        Arc::new(Self {
            pos: AtomicU64::new(0),
            append: true,
        })
    }

    /// Read from the position, moving it past what was read, as `pread`
    /// reads.
    fn read(&self, file: &mut File, buf: &mut [u8]) -> Result<usize, Errno> {
        let pos = self.pos.load(Ordering::Acquire);
        let read = file.pread(buf, pos)?;
        self.pos.store(pos + read as u64, Ordering::Release);
        Ok(read)
    }

    /// Write at the position, moving it past what was written, as `pwrite`
    /// writes; one that appends lands at the end as it stands then. A write
    /// of nothing, as a flush makes, reaches no file, as Linux's
    /// `generic_write_checks_count` returns before it.
    fn write(&self, file: &mut File, buf: &[u8]) -> Result<usize, Errno> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.append {
            return file.pwrite_append(buf);
        }
        let pos = self.pos.load(Ordering::Acquire);
        let count = file.pwrite(buf, pos)?;
        self.pos.store(pos + count as u64, Ordering::Release);
        Ok(count)
    }
}

/// What `call` answers once nothing interrupts it, unless the run is to stop.
/// A stream ends at its first failure, so a guest that made an interrupted
/// call again would read an end the file never reached; wasmtime-wasi's file
/// streams read again too.
fn retry_eintr<T>(mut call: impl FnMut() -> Result<T, Errno>) -> Result<T, Errno> {
    loop {
        match call() {
            Err(Errno::Interrupted) => stop_if_fatal()?,
            answer => return answer,
        }
    }
}

/// The failure of a write a file took no byte of, which writing again would
/// repeat forever.
pub(crate) fn took_none() -> Errno {
    Errno::Other("the file took none of a write".into())
}

impl From<File> for Stream {
    /// A stream over `file`, which it holds alone.
    fn from(file: File) -> Self {
        Stream::File(Arc::new(Mutex::new(file)))
    }
}

impl Stream {
    /// Another view of the file the stream stands on, as Linux's `get_file` takes a
    /// reference to one `struct file`.
    pub(crate) fn shared_file(&self) -> SharedFile {
        match self {
            Stream::Socket(socket) => socket.shared_file(),
            Stream::RequestBody(_, file) | Stream::At(file, _) | Stream::File(file) => file.clone(),
        }
    }

    /// The file the stream stands on, which a read or a write takes `&mut`.
    pub(crate) fn lock(&self) -> MutexGuard<'_, File> {
        match self {
            Stream::Socket(socket) => socket.file(),
            Stream::RequestBody(_, file) | Stream::At(file, _) | Stream::File(file) => lock(file),
        }
    }

    /// Read what the stream holds now; `WouldBlock` while it holds nothing
    /// yet, as `io.wit` makes a read non-blocking.
    pub(crate) fn read(&self, buf: &mut [u8]) -> Result<usize, Errno> {
        retry_eintr(|| match self {
            Stream::At(file, position) => position.read(&mut lock(file), buf),
            _ => self.lock().read_nowait(buf),
        })
    }

    /// Write what the stream takes, never waiting within what `room` offered.
    pub(crate) fn write(&self, buf: &[u8]) -> Result<usize, Errno> {
        retry_eintr(|| match self {
            Stream::At(file, position) => position.write(&mut lock(file), buf),
            _ => self.lock().write(buf),
        })
    }

    /// Write all of `buf`, which `room` promised. A socket takes it whole or
    /// fails with none of it written; a file is written again past each
    /// short write, as `io.wit`'s write answers no count, and a write taking
    /// nothing fails, as Rust's `write_all` fails on one. A run that is to
    /// stop ends between two of them, however short the file makes each.
    pub(crate) fn write_whole(&self, mut buf: &[u8]) -> Result<(), Errno> {
        if let Stream::Socket(socket) = self {
            return socket.sock.send_whole(buf);
        }
        while !buf.is_empty() {
            match self.write(buf)? {
                0 => return Err(took_none()),
                n => buf = &buf[n..],
            }
            if !buf.is_empty() {
                stop_if_fatal()?;
            }
        }
        Ok(())
    }

    /// How many bytes a write takes now.
    pub(crate) fn room(&self) -> usize {
        match self {
            Stream::Socket(socket) => socket.sock.send_room(),
            Stream::RequestBody(body, _) => body.room(),
            Stream::At(..) => MAX_FILE_WRITE,
            // A file takes any write; a pipe polled writable promises only
            // `PIPE_BUF`, and none while full, so a write never waits.
            Stream::File(file) => {
                let file = lock(file);
                match file.is_stream() {
                    false => MAX_FILE_WRITE,
                    true if file.poll(None).is_ready_for(PollMask::OUT) => PIPE_BUF,
                    true => 0,
                }
            }
        }
    }

    /// Whether a read that met the end may find more later, as a file may grow
    /// under it; a pipe, a socket, and a body end once.
    fn may_grow(&self) -> bool {
        match self {
            Stream::At(..) => true,
            Stream::File(file) => !lock(file).is_stream(),
            Stream::Socket(_) | Stream::RequestBody(..) => false,
        }
    }

    /// Whether what was written has left for the host, so a flush is done.
    pub(crate) fn is_drained(&self) -> bool {
        match self {
            Stream::Socket(socket) => socket.sock.is_drained(),
            Stream::RequestBody(body, _) => body.is_drained(),
            Stream::At(..) | Stream::File(_) => true,
        }
    }

    /// When a wait to write ends by itself, as a request's timeout ends its
    /// body's.
    fn write_due(&self) -> Option<Instant> {
        match self {
            Stream::RequestBody(body, _) => body.deadline(),
            Stream::Socket(_) | Stream::At(..) | Stream::File(_) => None,
        }
    }

    /// What a poll finds, registering on `table` for a poll that will sleep.
    pub(crate) fn poll(&self, table: Option<&mut PollTable>) -> PollMask {
        self.lock().poll(table)
    }
}

/// A stream either way, which `io.wit` ends alike: once a call fails, every
/// later call answers `closed`.
pub(crate) trait EndingStream {
    /// Whether the stream reached that end.
    fn closed(&self) -> &AtomicBool;

    /// Whether answering `closed` ends the stream too, as `io.wit` says of an
    /// output stream alone.
    fn ends_at_closed(&self) -> bool {
        true
    }
}

pub struct InputStream {
    pub(crate) stream: Stream,
    /// The stream's end, which its TCP socket shares, so a shutdown of the
    /// receiving side closes the stream, as `tcp.wit` has it.
    closed: Arc<AtomicBool>,
    /// The exchange whose body the stream reads, which bounds each wait.
    pub(crate) exchange: Option<Arc<Exchange>>,
}

impl InputStream {
    pub(crate) fn new(stream: Stream) -> Self {
        Self::with_closed(stream, Arc::default())
    }

    /// A stream whose end `closed` shares with the socket it reads.
    pub(crate) fn with_closed(stream: Stream, closed: Arc<AtomicBool>) -> Self {
        Self {
            stream,
            closed,
            exchange: None,
        }
    }

    /// A stream reading `exchange`'s body.
    pub(crate) fn for_body(stream: Stream, exchange: Arc<Exchange>) -> Self {
        Self {
            exchange: Some(exchange),
            ..Self::new(stream)
        }
    }

    /// A pollable ready once the stream holds something to read, or a
    /// timeout ends the wait for it.
    pub(crate) fn pollable(&self) -> Pollable {
        let file = self.stream.shared_file();
        match &self.exchange {
            Some(exchange) => Pollable::Exchange(file, exchange.clone()),
            None => Pollable::File(file, PollMask::IN),
        }
    }
}

impl EndingStream for InputStream {
    fn closed(&self) -> &AtomicBool {
        &self.closed
    }

    /// A file's end moves as the file grows, and Linux's `read` past it finds
    /// what was written since. A libc keeps one stream while it reads on, so
    /// the stream does too.
    fn ends_at_closed(&self) -> bool {
        !self.stream.may_grow()
    }
}

pub struct OutputStream {
    pub(crate) stream: Stream,
    /// Whether a flush is under way, as `io.wit` has `check-write` answer zero
    /// until it completes; the stream's pollables read it too.
    pub(crate) flushing: Arc<AtomicBool>,
    /// What the last `check-write` permitted, which each write carrying bytes
    /// spends.
    pub(crate) permit: usize,
    /// The stream's end, which its pollables read too: a closed stream's
    /// pollable is ready at once.
    pub(crate) closed: Arc<AtomicBool>,
}

impl EndingStream for OutputStream {
    fn closed(&self) -> &AtomicBool {
        &self.closed
    }
}

impl OutputStream {
    pub(crate) fn new(stream: Stream) -> Self {
        Self {
            stream,
            flushing: Arc::default(),
            permit: 0,
            closed: Arc::default(),
        }
    }

    /// Whether a flush is under way and what it flushes has not all left.
    pub(crate) fn is_flushing(stream: &Stream, flushing: &AtomicBool) -> bool {
        flushing.load(Ordering::Acquire) && !stream.is_drained()
    }
}

/// A stream's failure, as `wasi:io/error` hands one out.
pub struct Error(pub(crate) Errno);

/// What a pollable waits for.
#[derive(Clone)]
pub enum Pollable {
    /// A clock, ready once `at` passes in host time.
    Clock { at: Instant },
    /// A file a host-side producer fills, ready once its poll finds
    /// `PollMask`, or an error or a hang-up, as Linux's `poll` reports both
    /// whatever was asked.
    File(SharedFile, PollMask),
    /// An output stream, its flush under way, and whether it is closed: ready
    /// once the stream polls writable and no flush is still under way, or it
    /// failed or closed, as `io.wit` has a closed stream's pollable ready at
    /// once.
    Output(Stream, Arc<AtomicBool>, Arc<AtomicBool>),
    /// An exchange's response or body file, ready once it polls readable, or
    /// once a timeout the exchange holds passes, which ends its wait.
    Exchange(SharedFile, Arc<Exchange>),
    /// A TCP socket, ready whenever no connect is under way as it is polled,
    /// as wasmtime's socket pollable reads its operation in progress then,
    /// so one pollable serves the socket's whole life.
    TcpSocket(SocketFile<TcpSock>),
    /// Something that is always ready, as a bind that settles as it starts
    /// is.
    Ready,
}

impl Pollable {
    /// This pollable as a wait on `profile` holds it, beside a host-side
    /// producer when `has_producer` says so: a clock is due as the profile has
    /// it.
    pub(crate) fn for_wait(self, profile: Profile, has_producer: bool) -> Self {
        match self {
            Pollable::Clock { at } => Pollable::Clock {
                at: profile.clock_due(at, has_producer),
            },
            other => other,
        }
    }

    /// Whether it is ready, registering on `table` for a poll that will sleep.
    pub(crate) fn is_ready(&self, table: Option<&mut PollTable>) -> bool {
        match self {
            Pollable::Clock { at } => Instant::now() >= *at,
            Pollable::File(file, mask) => lock(file).poll(table).is_ready_for(*mask),
            Pollable::Exchange(file, _) => lock(file).poll(table).is_ready_for(PollMask::IN),
            Pollable::Output(stream, flushing, closed) => {
                // Registering comes before the flush is read, so a writer
                // draining it in between still wakes this wait. A flush under
                // way asks for nothing more than an error or a hang-up, which
                // every poll is answered.
                let events = stream.poll(table);
                let interest = if OutputStream::is_flushing(stream, flushing) {
                    PollMask::ERR
                } else {
                    PollMask::OUT
                };
                closed.load(Ordering::Acquire) || events.is_ready_for(interest)
            }
            Pollable::TcpSocket(socket) => {
                lock(&socket.file).poll(table);
                !socket.sock.is_connecting()
            }
            Pollable::Ready => true,
        }
    }

    /// The soonest this could become ready by itself.
    pub(crate) fn due(&self) -> Option<Instant> {
        match self {
            Pollable::Clock { at } => Some(*at),
            Pollable::Exchange(_, exchange) => exchange.deadline(),
            Pollable::Output(stream, ..) => stream.write_due(),
            _ => None,
        }
    }

    /// Whether a host-side producer makes this ready, as a socket's peer, a
    /// resolver, or a server does.
    pub(crate) fn is_producer(&self) -> bool {
        matches!(
            self,
            Pollable::File(..)
                | Pollable::Exchange(..)
                | Pollable::Output(..)
                | Pollable::TcpSocket(..)
        )
    }
}

impl Invocation {
    /// The indices of `pollables` ready, once one is, as WASI's `poll` finds
    /// them: each clock is due as the profile has it beside any host-side
    /// producer among them. The preview1 adapter's `poll_oneoff` waits here
    /// too, so it answers by the same rule.
    pub(crate) fn poll_ready(&self, pollables: Vec<Pollable>) -> wasmtime::Result<Vec<u32>> {
        let has_producer = pollables.iter().any(Pollable::is_producer);
        let profile = self.profile();
        let pollables = pollables
            .into_iter()
            .map(|pollable| pollable.for_wait(profile, has_producer))
            .collect::<Vec<_>>();
        let due = || pollables.iter().filter_map(Pollable::due).min();
        self.wait_for(due, |mut table| {
            let ready = (0u32..)
                .zip(&pollables)
                .filter(|(_, pollable)| pollable.is_ready(table.as_deref_mut()))
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            (!ready.is_empty()).then_some(ready)
        })
    }

    /// Wait until `ready` answers, or end with the run's fatal signal at the
    /// deadline or as the frontend interrupts; the wait sleeps
    /// until the soonest pollable is due, or a queue `ready` registered on
    /// wakes.
    fn wait_for<T>(
        &self,
        due: impl Fn() -> Option<Instant>,
        mut ready: impl FnMut(Option<&mut PollTable>) -> Option<T>,
    ) -> wasmtime::Result<T> {
        if let Some(answer) = ready(None) {
            return Ok(answer);
        }
        loop {
            match do_poll(&due, &mut ready) {
                Ok(Some(answer)) => return Ok(answer),
                // A due passed, which a pollable reads as ready; one that
                // moved later leaves nothing ready, and the wait goes on.
                Ok(None) => {
                    if let Some(answer) = ready(None) {
                        return Ok(answer);
                    }
                }
                // A signal ended the wait: a fatal one stops the run, and any
                // other is taken and the wait made again, as Linux restarts
                // a call a signal interrupted.
                Err(_) => trap_if_fatal()?,
            }
        }
    }

    /// A pollable ready once `file`'s poll finds `mask`, a child `parent` must
    /// outlive, as every pollable on a resource is.
    pub(super) fn subscribe_file<P: 'static>(
        &mut self,
        file: SharedFile,
        mask: PollMask,
        parent: &Resource<P>,
    ) -> wasmtime::Result<Resource<Pollable>> {
        self.table_mut()
            .push_child(Pollable::File(file, mask), parent)
    }

    /// Wait until `stream` takes a write, or fails or hangs up.
    fn wait_for_room(&self, stream: &Stream) -> wasmtime::Result<()> {
        self.wait_for(
            || stream.write_due(),
            |table| stream.poll(table).is_ready_for(PollMask::OUT).then_some(()),
        )
    }

    /// Wait until what was written to `stream` has left, or it fails or hangs
    /// up, as its pollable answers during a flush. Registering through the
    /// stream's poll puts the wait on its queue, which a socket's writer wakes
    /// after each chunk it sends.
    fn drain(&self, stream: &Stream) -> Result<(), StreamError> {
        self.wait_for(
            || stream.write_due(),
            |table| {
                let ended = stream.poll(table).is_ready_for(PollMask::ERR);
                (ended || stream.is_drained()).then_some(())
            },
        )?;
        match stream.write(&[]) {
            Err(Errno::BrokenPipe) => Ok(()),
            Ok(_) => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    /// Write every byte of `contents` to `this`, waiting for room as it goes,
    /// then until what was written has left for the host. The stream is
    /// asked for room at least once, as wasmtime-wasi-io's is, so one closed
    /// before a write of nothing answers so before any wait. A stream that
    /// closed once every byte was taken answers success, as
    /// wasmtime-wasi-io's does; a failure still answers.
    fn write_and_flush(
        &mut self,
        this: &Resource<OutputStream>,
        contents: &[u8],
    ) -> Result<(), StreamError> {
        self.within_open(this, |host| {
            let stream = host.table_mut().get(this)?.stream.clone();
            let mut rest = contents;
            loop {
                host.wait_for_room(&stream)?;
                match stream.write(rest) {
                    Ok(0) if !rest.is_empty() => return Err(took_none().into()),
                    Ok(n) => rest = &rest[n..],
                    Err(Errno::WouldBlock) => {}
                    Err(err) => return Err(err.into()),
                }
                if rest.is_empty() {
                    break;
                }
                trap_if_fatal()?;
            }
            host.drain(&stream)
        })
    }

    /// Write `contents` within what `check-write` permitted, trapping past it
    /// and spending the permit, unless `contents` is empty.
    fn write_permitted(
        &mut self,
        this: &Resource<OutputStream>,
        contents: &[u8],
    ) -> Result<(), StreamError> {
        self.within_open(this, |host| {
            let output = host.table_mut().get_mut(this)?;
            if contents.len() > output.permit {
                return Err(wasmtime::Error::msg(
                    "the guest wrote past what check-write permitted",
                )
                .into());
            }
            if !contents.is_empty() {
                output.permit = 0;
            }
            let stream = output.stream.clone();
            stream.write_whole(contents)?;
            Ok(())
        })
    }

    /// What an output stream's pollable waits on: the stream, its flush, and
    /// whether it closed.
    fn output_pollable(&mut self, this: &Resource<OutputStream>) -> wasmtime::Result<Pollable> {
        let output = self.table_mut().get(this)?;
        Ok(Pollable::Output(
            output.stream.clone(),
            output.flushing.clone(),
            output.closed.clone(),
        ))
    }

    /// `call` on a stream still open: one closed answers `closed`, and a call
    /// that fails closes it, as `io.wit` has every operation past
    /// `last-operation-failed` answer `closed`. So does one answering
    /// `closed`, where the stream ends there.
    fn within_open<S: EndingStream + 'static, T>(
        &mut self,
        this: &Resource<S>,
        call: impl FnOnce(&mut Self) -> Result<T, StreamError>,
    ) -> Result<T, StreamError> {
        if self.table_mut().get(this)?.closed().load(Ordering::Acquire) {
            return Err(StreamError::Closed);
        }
        let answer = call(self);
        let stream = self.table_mut().get(this)?;
        let ends = match answer {
            Err(StreamError::LastOperationFailed(_)) => true,
            Err(StreamError::Closed) => stream.ends_at_closed(),
            _ => false,
        };
        if ends {
            stream.closed().store(true, Ordering::Release);
        }
        answer
    }
}

impl streams::Host for Invocation {
    /// The end as `closed`, a trap as itself, and any other failure as an
    /// error the guest may read, as wasmtime-wasi-io hands one out.
    fn convert_stream_error(&mut self, err: StreamError) -> wasmtime::Result<streams::StreamError> {
        match err {
            StreamError::Closed => Ok(streams::StreamError::Closed),
            StreamError::LastOperationFailed(err) => Ok(streams::StreamError::LastOperationFailed(
                self.table_mut().push(Error(err))?,
            )),
            StreamError::Trap(trap) => Err(trap),
        }
    }
}

impl streams::HostInputStream for Invocation {
    /// What the stream holds now, up to `len`, without waiting: nothing yet
    /// reads as an empty list, and the end as `closed`.
    fn read(&mut self, this: Resource<InputStream>, len: u64) -> Result<Vec<u8>, StreamError> {
        self.within_open(&this, |host| {
            let stream = host.table_mut().get(&this)?.stream.clone();
            let len = usize::try_from(len)
                .map_or(MAX_READ_SIZE_ALLOC, |len| len.min(MAX_READ_SIZE_ALLOC));
            let mut buf = vec![0; len];
            match stream.read(&mut buf) {
                Ok(0) if !buf.is_empty() => Err(StreamError::Closed),
                Ok(n) => {
                    buf.truncate(n);
                    Ok(buf)
                }
                Err(Errno::WouldBlock) => Ok(Vec::new()),
                Err(err) => Err(StreamError::LastOperationFailed(err)),
            }
        })
    }

    /// What the stream holds, up to `len`, once it holds something or ends:
    /// the end as `closed`, as `read` answers it. The wait is the one its
    /// `subscribe` answers, so a response body's part past its timeout fails
    /// the read as it fails a poll.
    fn blocking_read(
        &mut self,
        this: Resource<InputStream>,
        len: u64,
    ) -> Result<Vec<u8>, StreamError> {
        self.within_open(&this, |host| {
            let input = host.table_mut().get(&this)?;
            let (stream, pollable) = (input.stream.clone(), input.pollable());
            let len = usize::try_from(len)
                .map_or(MAX_READ_SIZE_ALLOC, |len| len.min(MAX_READ_SIZE_ALLOC));
            let mut buf = vec![0; len];
            loop {
                host.poll_ready(vec![pollable.clone()])?;
                match stream.read(&mut buf) {
                    Ok(0) if !buf.is_empty() => return Err(StreamError::Closed),
                    Ok(n) => {
                        buf.truncate(n);
                        return Ok(buf);
                    }
                    Err(Errno::WouldBlock) => trap_if_fatal()?,
                    Err(err) => return Err(StreamError::LastOperationFailed(err)),
                }
            }
        })
    }

    /// How many bytes `read` would answer, which it reads and discards.
    fn skip(&mut self, this: Resource<InputStream>, len: u64) -> Result<u64, StreamError> {
        streams::HostInputStream::read(self, this, len).map(|bytes| bytes.len() as u64)
    }

    /// How many bytes `blocking-read` would answer, which it reads and
    /// discards.
    fn blocking_skip(&mut self, this: Resource<InputStream>, len: u64) -> Result<u64, StreamError> {
        streams::HostInputStream::blocking_read(self, this, len).map(|bytes| bytes.len() as u64)
    }

    /// A pollable the stream must outlive, as `io.wit` makes it a child.
    fn subscribe(&mut self, this: Resource<InputStream>) -> wasmtime::Result<Resource<Pollable>> {
        let pollable = self.table_mut().get(&this)?.pollable();
        self.table_mut().push_child(pollable, &this)
    }

    fn drop(&mut self, handle: Resource<InputStream>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl streams::HostOutputStream for Invocation {
    /// Write every byte, at most 4096, waiting for room as it goes, then until
    /// what was written has left for the host.
    fn blocking_write_and_flush(
        &mut self,
        this: Resource<OutputStream>,
        contents: Vec<u8>,
    ) -> Result<(), StreamError> {
        if contents.len() > MAX_BLOCKING_WRITE {
            return Err(wasmtime::Error::msg(
                "the guest handed a blocking write more than 4096 bytes",
            )
            .into());
        }
        self.write_and_flush(&this, &contents)
    }

    /// `len` zeroes, written as `blocking-write-and-flush` writes bytes.
    fn blocking_write_zeroes_and_flush(
        &mut self,
        this: Resource<OutputStream>,
        len: u64,
    ) -> Result<(), StreamError> {
        // One past the cap is enough to refuse, so a vast `len` allocates no
        // more than that.
        let len = usize::try_from(len).map_or(MAX_BLOCKING_WRITE + 1, |len| {
            len.min(MAX_BLOCKING_WRITE + 1)
        });
        streams::HostOutputStream::blocking_write_and_flush(self, this, vec![0; len])
    }

    /// Wait until what was written has left, as the flush of
    /// `blocking-write-and-flush` does.
    fn blocking_flush(&mut self, this: Resource<OutputStream>) -> Result<(), StreamError> {
        self.within_open(&this, |host| {
            let stream = host.table_mut().get(&this)?.stream.clone();
            host.drain(&stream)
        })
    }

    /// How many bytes a write takes now, zero while the stream is full or a
    /// flush is under way; a failed stream answers its failure.
    fn check_write(&mut self, this: Resource<OutputStream>) -> Result<u64, StreamError> {
        self.within_open(&this, |host| {
            let stream = host.table_mut().get(&this)?.stream.clone();
            stream.write(&[])?;
            let output = host.table_mut().get_mut(&this)?;
            if OutputStream::is_flushing(&stream, &output.flushing) {
                output.permit = 0;
                return Ok(0);
            }
            output.flushing.store(false, Ordering::Release);
            output.permit = stream.room();
            Ok(output.permit as u64)
        })
    }

    /// Write what `check-write` permitted; more than it permits traps, as
    /// `io.wit` says a write past the permit must. The permit is for the next
    /// write only, so a write spends all of it; an empty one leaves it, as
    /// wasmtime's does.
    fn write(
        &mut self,
        this: Resource<OutputStream>,
        contents: Vec<u8>,
    ) -> Result<(), StreamError> {
        self.write_permitted(&this, &contents)
    }

    /// `len` zeroes, written as `write` writes bytes, so more than
    /// `check-write` permits traps.
    fn write_zeroes(&mut self, this: Resource<OutputStream>, len: u64) -> Result<(), StreamError> {
        // Every zero there is runs one past any permit, so a vast `len` traps.
        let len = usize::try_from(len).map_or(ZEROES.len(), |len| len.min(ZEROES.len()));
        self.write_permitted(&this, &ZEROES[..len])
    }

    /// What `src` holds now, as much as `dst` takes now and at most `len`,
    /// moved without waiting, answering how many bytes moved; as
    /// wasmtime-wasi-io's does, nothing is read while `dst` takes nothing.
    fn splice(
        &mut self,
        this: Resource<OutputStream>,
        src: Resource<InputStream>,
        len: u64,
    ) -> Result<u64, StreamError> {
        let permit =
            streams::HostOutputStream::check_write(self, Resource::new_borrow(this.rep()))?;
        let len = len.min(permit);
        if len == 0 {
            return Ok(0);
        }
        let contents = streams::HostInputStream::read(self, src, len)?;
        if contents.is_empty() {
            return Ok(0);
        }
        let len = contents.len() as u64;
        streams::HostOutputStream::write(self, this, contents)?;
        Ok(len)
    }

    /// As `splice`, waiting first for `dst` to take something and then for
    /// `src` to hold something, and writing as `blocking-write-and-flush`
    /// does, as wasmtime-wasi-io's does.
    fn blocking_splice(
        &mut self,
        this: Resource<OutputStream>,
        src: Resource<InputStream>,
        len: u64,
    ) -> Result<u64, StreamError> {
        let permit = loop {
            let pollable = self.output_pollable(&this)?;
            self.poll_ready(vec![pollable])?;
            match streams::HostOutputStream::check_write(self, Resource::new_borrow(this.rep()))? {
                0 => trap_if_fatal()?,
                permit => break permit,
            }
        };
        let len = len.min(permit);
        if len == 0 {
            return Ok(0);
        }
        let contents = streams::HostInputStream::blocking_read(self, src, len)?;
        if contents.is_empty() {
            return Ok(0);
        }
        self.write_and_flush(&this, &contents)?;
        Ok(contents.len() as u64)
    }

    /// Start a flush, which completes once what was written has left for the
    /// host; `check-write` answers zero until then, as `io.wit` asks.
    fn flush(&mut self, this: Resource<OutputStream>) -> Result<(), StreamError> {
        self.within_open(&this, |host| {
            let stream = host.table_mut().get(&this)?.stream.clone();
            stream.write(&[])?;
            host.table_mut()
                .get(&this)?
                .flushing
                .store(true, Ordering::Release);
            Ok(())
        })
    }

    /// A pollable ready once the stream polls writable and no flush is still
    /// under way, or at once on a closed stream, the stream its parent, as
    /// `io.wit` makes it a child.
    fn subscribe(&mut self, this: Resource<OutputStream>) -> wasmtime::Result<Resource<Pollable>> {
        let pollable = self.output_pollable(&this)?;
        self.table_mut().push_child(pollable, &this)
    }

    fn drop(&mut self, handle: Resource<OutputStream>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl error::Host for Invocation {}

impl error::HostError for Invocation {
    /// The failure's POSIX name, so no host text reaches the guest.
    fn to_debug_string(&mut self, this: Resource<Error>) -> wasmtime::Result<String> {
        let err = &self.table_mut().get(&this)?.0;
        Ok(err.answered_posix_name().to_string())
    }

    fn drop(&mut self, handle: Resource<Error>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl poll::HostPollable for Invocation {
    /// Whether `poll` of it alone would answer at once, as Linux's `poll`
    /// with no timeout answers; nothing waits.
    fn ready(&mut self, this: Resource<Pollable>) -> wasmtime::Result<bool> {
        let pollable = self.table_mut().get(&this)?.clone();
        let producer = pollable.is_producer();
        Ok(pollable.for_wait(self.profile(), producer).is_ready(None))
    }

    fn block(&mut self, this: Resource<Pollable>) -> wasmtime::Result<()> {
        let pollable = self.table_mut().get(&this)?.clone();
        self.poll_ready(vec![pollable]).map(drop)
    }

    fn drop(&mut self, handle: Resource<Pollable>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl poll::Host for Invocation {
    /// The indices of the pollables ready, once one is, in the order the
    /// guest listed them, as WASI's `poll` answers; an empty list traps, as
    /// WASI says it does. A handle listed more than once waits once and
    /// answers at each of its indices, as wasmtime waits once per resource,
    /// so a long list of one handle costs no more waiters than the handle
    /// alone.
    fn poll(&mut self, r#in: Vec<Resource<Pollable>>) -> wasmtime::Result<Vec<u32>> {
        if r#in.is_empty() {
            return Err(wasmtime::Error::msg("poll was handed no pollable"));
        }
        let mut indices_of = BTreeMap::<u32, Vec<u32>>::new();
        for (index, handle) in (0u32..).zip(&r#in) {
            indices_of.entry(handle.rep()).or_default().push(index);
        }
        let pollables = indices_of
            .keys()
            .map(|handle| {
                self.table_mut()
                    .get(&Resource::<Pollable>::new_borrow(*handle))
                    .cloned()
            })
            .collect::<wasmtime::Result<Vec<_>>>()?;
        let ready = self.poll_ready(pollables)?;
        let lists = indices_of.into_values().collect::<Vec<_>>();
        let mut answer = ready
            .into_iter()
            .flat_map(|at| lists[at as usize].iter().copied())
            .collect::<Vec<_>>();
        answer.sort_unstable();
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use kobako_runtime::filesystem::{FMode, child_pipe};
    use kobako_runtime::sched::{FatalSignal, Task};

    use super::super::bindings::wasi::cli::{stdin::Host as _, stdout::Host as _};
    use super::super::bindings::wasi::clocks::monotonic_clock::Host as _;
    use super::super::bindings::wasi::io::poll::{Host as _, HostPollable};
    use super::super::bindings::wasi::io::streams::{HostInputStream, HostOutputStream};
    use super::super::guest::{call, guest, guest_of, invocation, read};
    use super::super::table::again;
    use super::*;
    use crate::config::Config;
    use crate::run_task;
    use crate::waits::{INTERRUPTIBLE, MAX_WAIT, count_waits, wait_until};
    use crate::wasi::Wasi;

    // @behavior RT-338
    #[test]
    fn a_clock_wait_on_the_hermetic_profile_ends_at_once() {
        let (mut store, instance) = guest(Profile::Hermetic, None);
        let pollable =
            call::<(i64,), (i32,)>(&mut store, &instance, "subscribe", (10_000_000_000,))
                .expect("a pollable");
        let waits = crate::waits::count_waits();
        call::<(i32,), ()>(&mut store, &instance, "block", pollable).expect("the wait answers");
        assert_eq!(
            waits.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "pollable.block on ten seconds of subscribe-duration on the hermetic profile must \
             return without the host waiting"
        );
    }

    // @behavior RT-371
    #[test]
    fn a_hermetic_poll_on_two_clocks_finds_both_ready() {
        let (mut store, _) = guest(Profile::Hermetic, None);
        let guest = store.data_mut();
        let clocks =
            [1_000_000_000, 2_000_000_000].map(|nanos| guest.subscribe_duration(nanos).unwrap());
        let ready = guest.poll(clocks.iter().map(again).collect()).unwrap();
        assert_eq!(
            ready,
            [0, 1],
            "poll on a one- and a two-second subscribe-duration at the hermetic profile must \
             find both ready at once"
        );
    }

    // @behavior RT-454
    #[test]
    fn a_pollable_answers_whether_it_is_ready_without_waiting() {
        let ready_in_a_minute = |profile| {
            let (mut store, _) = guest(profile, None);
            let guest = store.data_mut();
            let clock = guest.subscribe_duration(60_000_000_000).unwrap();
            guest.ready(clock).unwrap()
        };
        let start = Instant::now();
        let answers = (
            ready_in_a_minute(Profile::Permissive),
            ready_in_a_minute(Profile::Hermetic),
        );
        assert_eq!(
            (answers, start.elapsed() < MAX_WAIT),
            ((false, true), true),
            "pollable.ready of a clock due in a minute must answer at once: not ready at the \
             permissive profile, and ready at the hermetic one, where a wait on it alone is due \
             at once"
        );
    }

    // @behavior RT-387
    #[test]
    fn a_pollable_listed_twice_answers_at_each_index() {
        let (mut store, _) = guest(Profile::Permissive, None);
        let guest = store.data_mut();
        let far = guest.subscribe_duration(60_000_000_000).unwrap();
        let near = guest.subscribe_duration(1_000_000).unwrap();
        let ready = guest
            .poll(vec![again(&far), again(&near), far, near])
            .unwrap();
        assert_eq!(
            ready,
            [1, 3],
            "poll on a list naming a far and a near clock twice each must answer both indices of \
             the near clock"
        );
    }

    // @behavior RT-339
    #[test]
    fn a_poll_on_a_clock_waits_until_it_is_due() {
        let (mut store, instance) = guest(Profile::Permissive, None);
        let start = Instant::now();
        let (pollable,) = call::<(i64,), (i32,)>(&mut store, &instance, "subscribe", (50_000_000,))
            .expect("a pollable");
        run_task(Some(start + MAX_WAIT), || {
            call::<(i32, i32), ()>(&mut store, &instance, "poll", (pollable, 1))
        })
        .expect("the poll answers");
        let elapsed = start.elapsed();
        let answer = read(&mut store, &instance, 32, 8);
        let (at, len) = (
            u32::from_le_bytes(answer[..4].try_into().unwrap()) as usize,
            u32::from_le_bytes(answer[4..].try_into().unwrap()),
        );
        let index = u32::from_le_bytes(read(&mut store, &instance, at, 4).try_into().unwrap());
        assert!(
            (len, index) == (1, 0)
                && elapsed >= Duration::from_millis(50)
                && elapsed < Duration::from_secs(5),
            "poll of one pollable on fifty milliseconds of subscribe-duration on the permissive \
             profile must answer [0] once they pass, got {len} index {index} after {elapsed:?}"
        );
    }

    // @behavior RT-440
    #[test]
    fn a_poll_a_signal_that_is_not_fatal_ends_waits_again_until_it_is_due() {
        let (mut store, instance) = guest(Profile::Permissive, None);
        let sleeps = count_waits();
        INTERRUPTIBLE.with(|interruptible| interruptible.set(true));
        // Read before the pollable sets its deadline, so the poll's wait
        // lies wholly inside what is measured.
        let start = Instant::now();
        let (pollable,) =
            call::<(i64,), (i32,)>(&mut store, &instance, "subscribe", (300_000_000,))
                .expect("a pollable");
        let result = run_task(Some(start + MAX_WAIT), || {
            let task = Task::current();
            let signaller = std::thread::spawn(move || {
                wait_until("the poll's wait to sleep", || {
                    sleeps.load(Ordering::SeqCst) > 0
                });
                task.signal();
            });
            let result = call::<(i32, i32), ()>(&mut store, &instance, "poll", (pollable, 1));
            signaller.join().expect("the signalling thread finishes");
            result
        });
        let elapsed = start.elapsed();
        assert!(
            result.is_ok() && elapsed >= Duration::from_millis(300),
            "poll on three hundred milliseconds of subscribe-duration, its interruptible wait ended \
             by a signal that is not fatal, must wait again and answer once they pass; got \
             {result:?} after {elapsed:?}"
        );
    }

    // @behavior RT-382
    #[test]
    fn a_clock_past_what_the_host_counts_waits_until_the_deadline() {
        let (mut store, _) = guest(Profile::Permissive, None);
        let guest = store.data_mut();
        let start = Instant::now();
        let result = run_task(Some(start + Duration::from_millis(100)), || {
            let clock = guest.subscribe_duration(u64::MAX)?;
            guest.block(clock)
        });
        assert!(
            result.is_err() && start.elapsed() >= Duration::from_millis(100),
            "subscribe-duration of the largest duration through a permissive guest must hand out \
             a clock that only the deadline ends"
        );
    }

    // @behavior RT-340
    #[test]
    fn a_poll_of_no_pollable_traps() {
        let (mut store, instance) = guest(Profile::Hermetic, None);
        assert!(
            call::<(i32, i32), ()>(&mut store, &instance, "poll", (0, 0)).is_err(),
            "poll of an empty list must trap"
        );
    }

    // @behavior RT-341
    #[test]
    fn a_view_takes_no_file_of_the_open_file_limit() {
        let mut config = Config::for_profile(Profile::Hermetic);
        config.limits.open_file_limit = Some(3);
        config.limits.memory_limit = None;
        let (mut store, instance) = guest_of(&config);
        let first = call::<(i64,), (i32,)>(&mut store, &instance, "subscribe", (0,));
        let guest = store.data_mut();
        let capacity = wasmtime::component::ResourceTable::new().max_capacity();
        let count = (1..capacity)
            .map(|_| guest.subscribe_duration(0))
            .take_while(Result::is_ok)
            .count();
        let past = guest.subscribe_duration(0);
        assert_eq!(
            (first.is_ok(), count, past.is_err()),
            (true, capacity - 4, true),
            "subscribe-duration with no memory limit and the open file limit filled by the \
             standard streams must hand out pollables until the table, the three streams \
             included, holds a million handles, then trap"
        );
    }

    // @behavior RT-073
    #[test]
    fn a_hermetic_wait_ends_without_the_host_waiting() {
        let waits = count_waits();
        let mut guest = invocation(Profile::Hermetic);
        let clock = guest
            .subscribe_duration(10_000_000_000)
            .expect("a pollable");
        let ready = guest.poll(vec![clock]).ok();
        assert_eq!(
            (ready, waits.load(Ordering::SeqCst)),
            (Some(vec![0]), 0),
            "poll on ten seconds of subscribe-duration through a hermetic guest must answer it \
             ready without the host waiting"
        );
    }

    // @behavior RT-074
    #[test]
    fn a_permissive_wait_ends_at_the_deadline_as_a_timeout() {
        let mut guest = invocation(Profile::Permissive);
        let start = Instant::now();
        let result = run_task(Some(start + Duration::from_millis(50)), || {
            let clock = guest.subscribe_duration(10_000_000_000)?;
            guest.poll(vec![clock])
        });
        let elapsed = start.elapsed();
        assert!(
            result.as_ref().err().is_some_and(|trap| matches!(
                crate::trap::to_trap(trap),
                kobako_runtime::error::Trap::Timeout(_)
            )) && elapsed >= Duration::from_millis(50)
                && elapsed < Duration::from_secs(5),
            "poll on ten seconds of subscribe-duration through a permissive guest whose run's \
             deadline is fifty milliseconds away must end the run as a timeout at the deadline; \
             got {:?} after {elapsed:?}",
            result.map_err(|trap| trap.to_string())
        );
    }

    // @behavior RT-337
    #[test]
    fn an_interrupted_wait_ends_its_run_at_once() {
        let mut guest = invocation(Profile::Permissive);
        let start = Instant::now();
        let result = run_task(Some(start + Duration::from_secs(20)), || {
            let waits = count_waits();
            let task = Task::current();
            let interrupter = std::thread::spawn(move || {
                wait_until("the clock wait going to sleep", || {
                    waits.load(Ordering::SeqCst) == 1
                });
                task.interrupt();
            });
            let clock = guest.subscribe_duration(10_000_000_000)?;
            let result = guest.poll(vec![clock]);
            interrupter
                .join()
                .expect("the interrupting thread finishes");
            result
        });
        let elapsed = start.elapsed();
        assert!(
            result
                .as_ref()
                .err()
                .is_some_and(|trap| crate::trap::signal_of(trap) == Some(FatalSignal::Interrupt))
                && elapsed < Duration::from_secs(10),
            "poll on ten seconds of subscribe-duration through a permissive guest, its thread \
             interrupted as it sleeps, must end the run as interrupted, not wait out the clock; \
             got {:?} after {elapsed:?}",
            result.map_err(|trap| trap.to_string())
        );
    }

    /// A hermetic invocation whose standard streams are `pipes`.
    fn invocation_with_pipes(pipes: kobako_runtime::ChildPipes) -> Invocation {
        let config = Config::for_profile(Profile::Hermetic);
        let process = crate::wasi::Process {
            argv: Vec::new(),
            pipes,
        };
        let wasi = Wasi::for_invocation(&config, &[], Some(process))
            .unwrap_or_else(|_| panic!("the context must make"));
        Invocation::new(wasi)
    }

    // @behavior RT-442
    #[test]
    fn a_preview2_read_of_an_empty_stdin_pipe_answers_nothing_at_once() {
        let (reader, writer) = child_pipe(FMode::READ).expect("the host must make a pipe");
        let mut guest = invocation_with_pipes(kobako_runtime::ChildPipes {
            stdin: Some(reader),
            ..Default::default()
        });
        // Ends a read that waits, so a regression fails instead of hanging.
        let closer = std::thread::spawn(move || {
            std::thread::sleep(MAX_WAIT);
            drop(writer);
        });
        let stdin = guest.get_stdin().expect("wasi:cli hands out stdin");
        let read = guest.read(stdin, 16).ok();
        assert_eq!(
            read,
            Some(Vec::new()),
            "input-stream.read of get-stdin's stream over a pipe the host app holds open and \
             empty must answer no bytes at once, as io.wit makes a read non-blocking"
        );
        drop(closer);
    }

    // @behavior RT-445
    #[test]
    fn a_preview2_write_to_a_full_stdout_pipe_is_offered_nothing_instead_of_waiting() {
        let (reader, writer) = child_pipe(FMode::WRITE).expect("the host must make a pipe");
        let mut guest = invocation_with_pipes(kobako_runtime::ChildPipes {
            stdout: Some(writer),
            ..Default::default()
        });
        let stdout = guest.get_stdout().expect("wasi:cli hands out stdout");
        // A write that waits holds this thread until the test fails and its
        // unread end drops, which ends the write with EPIPE.
        let offerer = std::thread::spawn(move || {
            let mut offers = Vec::new();
            while let Ok(offer) = guest.check_write(again(&stdout)) {
                offers.push(offer);
                if offer == 0 || offers.len() > 1 << 10 {
                    break;
                }
                let result = HostOutputStream::write(
                    &mut guest,
                    again(&stdout),
                    vec![7; usize::try_from(offer).expect("an offer fits memory")],
                );
                if result.is_err() {
                    break;
                }
            }
            offers
        });
        wait_until(
            "the writes check-write offered, each taken without waiting, until it offered nothing",
            || offerer.is_finished(),
        );
        let offers = offerer.join().expect("the offering thread must not panic");
        drop(reader);
        let (last, earlier) = offers.split_last().expect("check-write must answer");
        assert_eq!(
            (*last, earlier.iter().all(|&offer| offer > 0)),
            (0, true),
            "output-stream.check-write on get-stdout's stream over a pipe the host app does not \
             read must offer what fits until the pipe is full, then nothing, and the writes it \
             offered must never wait, as io.wit makes a write non-blocking"
        );
    }
}
