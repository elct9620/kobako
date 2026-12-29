//! A pipe whose far end the Host App holds, as a parent holds the far ends of
//! a child's standard streams. The guest meets the pipe's own buffer, sized as
//! Linux sizes a pipe, so how much the host's pipe holds never shows. The
//! bytes move between that buffer and the host pipe off the guest's thread:
//! the reactor moves them on Unix, and a thread of the pipe's own on Windows,
//! where mio watches named pipes alone.

use std::collections::VecDeque;
use std::io::{self, PipeReader, PipeWriter};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{PIPE_BUF, PIPE_MNT, PipeFs};
use crate::Errno;
use crate::cred::Cred;
use crate::sched::Resource;
use crate::vfs::{
    FMode, File, FileOperations, FileType, Inode, Kiocb, Kstat, OpenHow, PollMask,
    alloc_file_pseudo,
};
use crate::wait::{self, PollTable, WaitQueueHead};

/// What a host pipe's buffer holds at most, Linux's default pipe of sixteen
/// pages.
const PIPE_DEF_SIZE: usize = 16 * 4096;

/// The most one move takes from the host pipe at a time.
const HOST_CHUNK: usize = 16 * 1024;

/// The guest's file reading what the Host App writes into `reader`'s pipe,
/// opened as `cred`, as a child's standard input reads its parent's pipe.
pub fn host_pipe_reader(reader: PipeReader, cred: &Arc<Cred>) -> io::Result<File> {
    let pipe = HostPipe::new(FMode::READ);
    backend::attach(&pipe, backend::HostEnd::Read(reader))?;
    Ok(open(pipe, cred))
}

/// The guest's file writing into `writer`'s pipe, which the Host App reads,
/// opened as `cred`, as a child's standard output writes its parent's pipe.
pub fn host_pipe_writer(writer: PipeWriter, cred: &Arc<Cred>) -> io::Result<File> {
    let pipe = HostPipe::new(FMode::WRITE);
    backend::attach(&pipe, backend::HostEnd::Write(writer))?;
    Ok(open(pipe, cred))
}

fn open(pipe: Arc<HostPipe>, cred: &Arc<Cred>) -> File {
    let read = pipe.mode.contains(FMode::READ);
    let inode = Inode::new(&Kstat::new(FileType::Fifo, 0), Arc::new(PipeFs));
    alloc_file_pseudo(
        inode,
        &PIPE_MNT,
        &OpenHow {
            read,
            write: !read,
            ..OpenHow::default()
        },
        Box::new(HostPipeFile(pipe)),
        cred,
    )
}

/// One host pipe and the buffer the guest meets, as Linux's
/// `pipe_inode_info` holds a pipe's buffers and its wait queue.
struct HostPipe {
    /// Which end the guest holds: `FMode::READ` or `FMode::WRITE`.
    mode: FMode,
    state: Mutex<State>,
    wait: Arc<WaitQueueHead>,
    /// Where the Windows thread waits for room to fill or bytes to send.
    #[cfg(windows)]
    wake: std::sync::Condvar,
}

#[derive(Default)]
struct State {
    buffer: VecDeque<u8>,
    /// The far end closed: the Host App's writer for a read end, which reads
    /// the end of file once the buffer drains, and its reader for a write
    /// end, which fails each write with EPIPE, as a pipe with no reader does.
    ended: bool,
    /// What the host pipe failed with, which each call answers from then on.
    failure: Option<Errno>,
    /// Whether the guest closed its end.
    released: bool,
    #[cfg(unix)]
    host: Option<backend::Host>,
    /// A write end the guest closed holds itself until its bytes left, as
    /// a closed pipe's buffers wait for its reader.
    #[cfg(unix)]
    orphan: Option<Arc<HostPipe>>,
    /// A write end's second handle on the host pipe, which asks it whether
    /// a reader is left while the thread holds the first; dropped as the
    /// guest closes its end, so the reader still meets the end of file.
    #[cfg(windows)]
    probe: Option<std::io::PipeWriter>,
    #[cfg(windows)]
    filler: Option<backend::Filler>,
}

impl State {
    /// Whether a read would take something or learn the pipe ended.
    fn is_readable(&self) -> bool {
        !self.buffer.is_empty() || self.ended || self.failure.is_some()
    }

    /// Whether a write of `len` bytes would put something or learn the pipe
    /// ended. One of at most `PIPE_BUF` bytes waits for room for all of
    /// them, so it is never split, as `pipe_write` keeps it atomic.
    fn is_writable(&self, len: usize) -> bool {
        let needed = if len <= PIPE_BUF { len } else { 1 };
        PIPE_DEF_SIZE - self.buffer.len() >= needed || self.ended || self.failure.is_some()
    }
}

impl HostPipe {
    fn new(mode: FMode) -> Arc<Self> {
        Arc::new(Self {
            mode,
            state: Mutex::default(),
            wait: Arc::default(),
            #[cfg(windows)]
            wake: std::sync::Condvar::new(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `step` once `ready` holds, moving what the host pipe can first,
    /// and waiting meanwhile on the pipe's queue, which counts as an I/O
    /// delay; one asked not to wait answers EAGAIN instead, as `pipe_read` and
    /// `pipe_write` do for `IOCB_NOWAIT`.
    fn wait_for<T>(
        &self,
        nowait: bool,
        ready: impl Fn(&State) -> bool,
        step: impl FnOnce(&mut State) -> T,
    ) -> Result<T, Errno> {
        loop {
            let mut state = self.state();
            backend::pump(&mut state);
            if ready(&state) {
                let answer = step(&mut state);
                backend::pump(&mut state);
                drop(state);
                backend::kick(self);
                return Ok(answer);
            }
            drop(state);
            if nowait {
                return Err(Errno::WouldBlock);
            }
            wait::wait_event(&self.wait, Resource::Io, || ready(&self.state()))?;
        }
    }

    /// What a poll of the guest's end finds, as `pipe_poll` reads the
    /// buffer and whether the far end is still there.
    fn poll(&self) -> PollMask {
        let mut state = self.state();
        backend::pump(&mut state);
        let mut mask = PollMask::default();
        let (ready, ready_mask, ended_mask) = if self.mode.contains(FMode::READ) {
            (!state.buffer.is_empty(), PollMask::IN, PollMask::HUP)
        } else {
            // Room for a `PIPE_BUF` write, as `pipe_poll` wants a free slot.
            (
                PIPE_DEF_SIZE - state.buffer.len() >= PIPE_BUF,
                PollMask::OUT,
                PollMask::ERR,
            )
        };
        if ready {
            mask = mask | ready_mask;
        }
        if state.ended {
            mask = mask | ended_mask;
        }
        if state.failure.is_some() {
            mask = mask | PollMask::ERR;
        }
        mask
    }
}

/// What answers for the guest's end of a host pipe.
struct HostPipeFile(Arc<HostPipe>);

impl FileOperations for HostPipeFile {
    /// Wait for bytes or the far end's close, taking what the buffer holds.
    fn read_iter(&mut self, iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        if buf.is_empty() {
            return Ok(0);
        }
        self.0.wait_for(iocb.nowait, State::is_readable, |state| {
            if state.buffer.is_empty() {
                return state.failure.clone().map_or(Ok(0), Err);
            }
            let take = state.buffer.len().min(buf.len());
            for (to, from) in buf.iter_mut().zip(state.buffer.drain(..take)) {
                *to = from;
            }
            Ok(take)
        })?
    }

    /// Put all of `buf`, waiting for room, as `pipe_write` does; one asked not
    /// to wait puts what fits, all or none of one no longer than `PIPE_BUF`. A
    /// pipe whose reader is gone fails with EPIPE, as one with no readers does
    /// where no signal is sent.
    fn write_iter(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        let mut done = 0;
        while done < buf.len() {
            let rest = buf.len() - done;
            let put = self.0.wait_for(
                iocb.nowait,
                |state| state.is_writable(rest),
                |state| {
                    if let Some(failure) = &state.failure {
                        return Err(failure.clone());
                    }
                    if state.ended {
                        return Err(Errno::BrokenPipe);
                    }
                    let take = (PIPE_DEF_SIZE - state.buffer.len()).min(buf.len() - done);
                    state.buffer.extend(&buf[done..done + take]);
                    // A reader found gone as these bytes leave fails this write.
                    backend::pump(state);
                    if state.ended {
                        Err(Errno::BrokenPipe)
                    } else {
                        Ok(take)
                    }
                },
            );
            match put {
                Ok(Ok(put)) => done += put,
                Ok(Err(err)) | Err(err) if done == 0 => return Err(err),
                Ok(Err(_)) | Err(_) => break,
            }
        }
        Ok(done)
    }

    fn poll(&self, _mode: FMode, table: Option<&mut PollTable>) -> PollMask {
        wait::poll_wait(&self.0.wait, table);
        self.0.poll()
    }

    /// A pipe takes no position, as `create_pipe_files` calls `stream_open`.
    fn is_stream(&self) -> bool {
        true
    }
}

impl Drop for HostPipeFile {
    /// The guest's end closes: a read end lets the host pipe go, and a write
    /// end lets it go once its bytes left.
    fn drop(&mut self) {
        backend::release(&self.0);
    }
}

#[cfg(unix)]
mod backend {
    use std::collections::VecDeque;
    use std::io::{self, PipeReader, PipeWriter, Read, Write};
    use std::os::fd::{AsRawFd, OwnedFd, RawFd};
    use std::sync::{Arc, Weak};

    use mio::unix::pipe::{Receiver, Sender};
    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    use super::{FMode, HOST_CHUNK, HostPipe, PIPE_DEF_SIZE, State};
    use crate::Errno;
    use crate::fork::CloseOnFork;
    use crate::reactor::{Reactor, Ready, Registration};
    use crate::vfs::PollMask;

    pub(super) enum HostEnd {
        Read(PipeReader),
        Write(PipeWriter),
    }

    /// The host pipe the reactor watches, which a forked child closes, as
    /// its parent's run alone writes or reads it.
    pub(super) struct Host {
        io: CloseOnFork<Io>,
        registration: Registration,
    }

    enum Io {
        Read(Receiver),
        Write(Sender),
    }

    impl AsRawFd for Io {
        fn as_raw_fd(&self) -> RawFd {
            match self {
                Io::Read(receiver) => receiver.as_raw_fd(),
                Io::Write(sender) => sender.as_raw_fd(),
            }
        }
    }

    /// Have the reactor watch `end` for `pipe`, non-blocking from now on.
    pub(super) fn attach(pipe: &Arc<HostPipe>, end: HostEnd) -> io::Result<()> {
        let mut io = CloseOnFork::new(match end {
            HostEnd::Read(reader) => Io::Read(Receiver::from(OwnedFd::from(reader))),
            HostEnd::Write(writer) => Io::Write(Sender::from(OwnedFd::from(writer))),
        });
        let reactor = Reactor::current()?;
        let ready = Arc::downgrade(pipe) as Weak<dyn Ready>;
        let registration = match &mut *io {
            Io::Read(receiver) => {
                receiver.set_nonblocking(true)?;
                reactor.register(receiver, ready, false)?
            }
            Io::Write(sender) => {
                sender.set_nonblocking(true)?;
                reactor.register(sender, ready, true)?
            }
        };
        pipe.state().host = Some(Host { io, registration });
        Ok(())
    }

    /// Move what the host pipe takes and holds now, without blocking: fill
    /// the buffer up to its size from a read end, and drain it into a write
    /// end. A failure either way is the pipe's end.
    pub(super) fn pump(state: &mut State) {
        let State {
            host: Some(host),
            buffer,
            ended,
            failure: failure @ None,
            ..
        } = state
        else {
            return;
        };
        let moved = match &mut *host.io {
            Io::Read(receiver) => fill(receiver, buffer, ended),
            Io::Write(sender) => drain(sender, buffer, ended),
        };
        if let Err(err) = moved {
            *failure = Some(Errno::from_io_error(&err));
        }
    }

    fn fill(
        receiver: &mut Receiver,
        buffer: &mut VecDeque<u8>,
        ended: &mut bool,
    ) -> io::Result<()> {
        let mut chunk = [0; HOST_CHUNK];
        while buffer.len() < PIPE_DEF_SIZE && !*ended {
            let room = (PIPE_DEF_SIZE - buffer.len()).min(HOST_CHUNK);
            match receiver.read(&mut chunk[..room]) {
                Ok(0) => *ended = true,
                Ok(n) => buffer.extend(&chunk[..n]),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }

    fn drain(sender: &mut Sender, buffer: &mut VecDeque<u8>, ended: &mut bool) -> io::Result<()> {
        while !buffer.is_empty() && !*ended {
            match sender.write(buffer.as_slices().0) {
                Ok(n) => {
                    buffer.drain(..n);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == io::ErrorKind::BrokenPipe => {
                    *ended = true;
                    buffer.clear();
                }
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }

    /// Nothing waits on the guest's moves: the reactor hears of the host
    /// pipe itself.
    pub(super) fn kick(_pipe: &HostPipe) {}

    /// Let a read end's host pipe go now, and a write end's once its
    /// buffer drained, holding the pipe until then.
    pub(super) fn release(pipe: &Arc<HostPipe>) {
        let mut state = pipe.state();
        state.released = true;
        pump(&mut state);
        if is_settled(pipe.mode, &state) {
            close(&mut state);
        } else {
            state.orphan = Some(pipe.clone());
        }
    }

    /// Whether a released end has nothing left to move.
    fn is_settled(mode: FMode, state: &State) -> bool {
        mode.contains(FMode::READ)
            || state.buffer.is_empty()
            || state.ended
            || state.failure.is_some()
    }

    /// End a write end whose reader left while it held nothing, which no
    /// write would find out: the host pipe's own poll reports it, as
    /// `pipe_poll` sets EPOLLERR once no reader is left, where mio reports
    /// the reader's close apart from the write end's.
    fn hear_reader_gone(state: &mut State) {
        let Some(Io::Write(sender)) = state.host.as_ref().map(|host| &*host.io) else {
            return;
        };
        if state.buffer.is_empty() && !state.ended && is_reader_gone(sender) {
            state.ended = true;
        }
    }

    fn is_reader_gone(sender: &Sender) -> bool {
        let mut fds = [PollFd::new(sender, PollFlags::OUT)];
        let now = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        poll(&mut fds, Some(&now)).is_ok()
            && fds[0].revents().intersects(PollFlags::ERR | PollFlags::HUP)
    }

    fn close(state: &mut State) {
        if let Some(mut host) = state.host.take() {
            match &mut *host.io {
                Io::Read(receiver) => host.registration.deregister(receiver),
                Io::Write(sender) => host.registration.deregister(sender),
            }
        }
    }

    impl Ready for HostPipe {
        /// Move what the host pipe allows, then wake whoever waits; a write
        /// end the guest closed lets go of itself once its bytes left.
        fn on_event(&self, _events: PollMask) {
            let mut state = self.state();
            hear_reader_gone(&mut state);
            pump(&mut state);
            let orphan = (state.released && is_settled(self.mode, &state)).then(|| {
                close(&mut state);
                state.orphan.take()
            });
            drop(state);
            self.wait.wake_up();
            drop(orphan);
        }

        /// The reactor stopped: nothing moves the host pipe again, so each
        /// call fails from now on.
        fn abort(&self) {
            let mut state = self.state();
            state.failure = Some(Errno::Other("the host pipe's watcher stopped".into()));
            close(&mut state);
            let orphan = state.orphan.take();
            drop(state);
            self.wait.wake_up();
            drop(orphan);
        }
    }
}

#[cfg(windows)]
mod backend {
    use std::io::{self, PipeReader, PipeWriter, Read, Write};
    use std::os::windows::io::AsRawHandle;
    use std::sync::{Arc, PoisonError};
    use std::thread;

    use windows_sys::Wdk::Storage::FileSystem::{
        FILE_MODE_INFORMATION, FILE_SYNCHRONOUS_IO_ALERT, FILE_SYNCHRONOUS_IO_NONALERT,
        FileModeInformation, NtQueryInformationFile,
    };
    use windows_sys::Win32::Foundation::{RtlNtStatusToDosError, STATUS_SUCCESS};
    use windows_sys::Win32::System::IO::{CancelIoEx, CancelSynchronousIo, IO_STATUS_BLOCK};

    use super::{HOST_CHUNK, HostPipe, PIPE_DEF_SIZE, State};
    use crate::Errno;

    pub(super) enum HostEnd {
        Read(PipeReader),
        Write(PipeWriter),
    }

    /// Move `end`'s bytes on a thread of the pipe's own, which blocks on the
    /// host pipe as the reactor cannot.
    pub(super) fn attach(pipe: &Arc<HostPipe>, end: HostEnd) -> io::Result<()> {
        let thread = pipe.clone();
        let spawn = thread::Builder::new().name("kobako-pipe".into());
        match end {
            HostEnd::Read(reader) => {
                // Asked before the thread reads, as the question waits for a
                // read under way on a pipe opened without overlapped.
                let overlapped = is_overlapped(&reader)?;
                let reader = Arc::new(reader);
                let read = reader.clone();
                let thread = spawn.spawn(move || fill(&thread, &read))?;
                pipe.state().filler = Some(Filler {
                    thread,
                    reader,
                    overlapped,
                });
            }
            HostEnd::Write(writer) => {
                pipe.state().probe = Some(writer.try_clone()?);
                spawn.spawn(move || drain(&thread, writer))?;
            }
        }
        Ok(())
    }

    /// A read end's thread, and the host pipe it reads, whose blocking read
    /// the guest's close cancels.
    pub(super) struct Filler {
        thread: thread::JoinHandle<()>,
        reader: Arc<PipeReader>,
        overlapped: bool,
    }

    /// Whether `reader`'s pipe was opened overlapped, asked as libuv's
    /// `uv__set_pipe_handle` does.
    fn is_overlapped(reader: &PipeReader) -> io::Result<bool> {
        let mut status = IO_STATUS_BLOCK::default();
        let mut mode = FILE_MODE_INFORMATION::default();
        let size_of_mode = u32::try_from(size_of_val(&mode)).map_err(io::Error::other)?;
        // SAFETY: `reader` keeps its handle open across the call, and both
        // blocks outlive it at the sizes given.
        let answer = unsafe {
            NtQueryInformationFile(
                reader.as_raw_handle(),
                &raw mut status,
                (&raw mut mode).cast(),
                size_of_mode,
                FileModeInformation,
            )
        };
        if answer != STATUS_SUCCESS {
            // SAFETY: the call reads its argument alone.
            let code = unsafe { RtlNtStatusToDosError(answer) };
            return Err(io::Error::from_raw_os_error(code.cast_signed()));
        }
        Ok(mode.Mode & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) == 0)
    }

    /// Read the host pipe into the buffer as room allows, until it ends or
    /// the guest closes its end.
    fn fill(pipe: &HostPipe, mut reader: &PipeReader) {
        let mut chunk = [0; HOST_CHUNK];
        loop {
            let read = match reader.read(&mut chunk) {
                Ok(0) => Ok(None),
                Ok(n) => Ok(Some(n)),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(None),
                Err(err) => Err(err),
            };
            let mut state = pipe.state();
            while matches!(read, Ok(Some(n)) if PIPE_DEF_SIZE - state.buffer.len() < n)
                && !state.released
            {
                state = pipe
                    .wake
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            let go_on = match read {
                _ if state.released => false,
                Ok(Some(n)) => {
                    state.buffer.extend(&chunk[..n]);
                    true
                }
                Ok(None) => {
                    state.ended = true;
                    false
                }
                Err(err) => {
                    state.failure = Some(Errno::from_io_error(&err));
                    false
                }
            };
            drop(state);
            pipe.wait.wake_up();
            if !go_on {
                return;
            }
        }
    }

    /// Write the buffer into the host pipe as it fills, until the reader is
    /// gone or the guest closed its end and the buffer drained.
    fn drain(pipe: &HostPipe, mut writer: PipeWriter) {
        loop {
            let bytes: Vec<u8> = {
                let mut state = pipe.state();
                while state.buffer.is_empty() && !state.released {
                    state = pipe
                        .wake
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                if state.buffer.is_empty() {
                    return;
                }
                state.buffer.iter().take(HOST_CHUNK).copied().collect()
            };
            let wrote = writer.write(&bytes);
            let mut state = pipe.state();
            let go_on = match wrote {
                Ok(n) => {
                    state.buffer.drain(..n);
                    true
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => true,
                Err(err) if err.kind() == io::ErrorKind::BrokenPipe => {
                    state.ended = true;
                    state.buffer.clear();
                    false
                }
                Err(err) => {
                    state.failure = Some(Errno::from_io_error(&err));
                    false
                }
            };
            drop(state);
            pipe.wait.wake_up();
            if !go_on {
                return;
            }
        }
    }

    /// The thread moves the host pipe itself. A write end holding nothing
    /// learns its reader left from a write of no bytes, which Windows
    /// refuses with ERROR_NO_DATA once no reader is left, as `pipe_poll`
    /// reports EPOLLERR then; nothing else tells the waiting thread.
    pub(super) fn pump(state: &mut State) {
        if !state.buffer.is_empty() || state.ended {
            return;
        }
        let Some(probe) = &mut state.probe else {
            return;
        };
        if matches!(probe.write(&[]), Err(err) if err.kind() == io::ErrorKind::BrokenPipe) {
            state.ended = true;
            state.probe = None;
        }
    }

    /// Tell the thread the buffer changed.
    pub(super) fn kick(pipe: &HostPipe) {
        pipe.wake.notify_all();
    }

    /// The thread lets the host pipe go: at once for a read end, and once
    /// the buffer drained for a write end. A read end's thread may block
    /// on a host pipe the Host App neither writes nor closes, so its read
    /// is cancelled until the thread ends, since a cancel landing before
    /// the read starts misses it. `CancelIoEx` ends a read on a pipe opened
    /// overlapped, as Ruby opens its own, and `CancelSynchronousIo` one on
    /// a pipe opened without, as libuv ends each: `CancelIoEx` may never
    /// return while a thread reads a pipe opened without.
    pub(super) fn release(pipe: &Arc<HostPipe>) {
        let mut state = pipe.state();
        state.released = true;
        state.probe = None;
        let filler = state.filler.take();
        drop(state);
        pipe.wake.notify_all();
        let Some(filler) = filler else {
            return;
        };
        while !filler.thread.is_finished() {
            // SAFETY: `filler` owns the thread and shares the reader, so
            // both handles stay open across the calls.
            unsafe {
                if filler.overlapped {
                    CancelIoEx(filler.reader.as_raw_handle(), std::ptr::null());
                } else {
                    CancelSynchronousIo(filler.thread.as_raw_handle());
                }
            }
            thread::yield_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    use std::thread;

    use super::*;
    use crate::sched::testing::{MAX_WAIT, count_waits, join, wait_until};

    #[test]
    fn a_read_takes_what_the_host_app_wrote_then_the_end_once_it_closed() {
        let (reader, mut writer) = io::pipe().unwrap();
        let mut file = host_pipe_reader(reader, &Arc::default()).unwrap();
        writer.write_all(b"hi").unwrap();
        drop(writer);
        let reads = join(
            "the reads of the Host App's bytes and its end",
            thread::spawn(move || {
                let mut buf = [0; 8];
                let first = file.read(&mut buf).map(|n| buf[..n].to_vec());
                (first, file.read(&mut buf))
            }),
        );
        assert_eq!(
            reads,
            (Ok(b"hi".to_vec()), Ok(0)),
            "File::read of a host pipe's read end must take what the Host App wrote, then \
             read the end of file once the Host App closed its end"
        );
    }

    #[test]
    fn a_read_waits_for_bytes_still_to_come() {
        let (reader, mut writer) = io::pipe().unwrap();
        let mut file = host_pipe_reader(reader, &Arc::default()).unwrap();
        let before = file.read_nowait(&mut [0; 1]);
        let (waits_tx, waits_rx) = mpsc::channel();
        let read = thread::spawn(move || {
            let _ = waits_tx.send(count_waits());
            let mut buf = [0; 1];
            file.read(&mut buf).map(|n| buf[..n].to_vec())
        });
        let waits = waits_rx
            .recv_timeout(MAX_WAIT)
            .expect("the reading thread never started");
        // The Host App writes only once the read sleeps on the empty pipe.
        wait_until("the read sleeping on the empty host pipe", || {
            waits.load(Ordering::SeqCst) > 0
        });
        writer.write_all(b"x").unwrap();
        assert_eq!(
            (before, join("the read woken by the Host App's byte", read)),
            (Err(Errno::WouldBlock), Ok(b"x".to_vec())),
            "File::read_nowait of an empty host pipe must answer EAGAIN, and File::read wait for \
             the Host App's bytes"
        );
    }

    #[test]
    fn what_the_guest_wrote_reaches_the_host_app_after_it_closed_its_end() {
        let (mut reader, writer) = io::pipe().unwrap();
        let mut file = host_pipe_writer(writer, &Arc::default()).unwrap();
        // Writing while a poll finds room fills the host pipe and the guest's
        // buffer whatever the host pipe holds, so bytes are still on the way
        // as the guest's end closes. A poll finding room keeps a write of at
        // most `PIPE_BUF` from waiting.
        const MORE_THAN_FITS: usize = 64 << 20;
        let mut sent = 0;
        while sent < MORE_THAN_FITS && file.poll(None).contains(PollMask::OUT) {
            sent += file.write(&[7; 1024]).unwrap();
        }
        let filled = sent < MORE_THAN_FITS;
        drop(file);
        let got = join(
            "the Host App's read to the end of what the guest wrote",
            thread::spawn(move || {
                let mut got = Vec::new();
                reader.read_to_end(&mut got).map_err(|err| err.kind())
            }),
        );
        assert_eq!(
            (filled, got),
            (true, Ok(sent)),
            "File::write of a host pipe until a poll finds no room, then closing the guest's end, \
             must still bring the Host App every byte and then the end of file"
        );
    }

    // @behavior RT-443
    #[test]
    fn a_write_within_pipe_buf_puts_nothing_once_the_reader_left_it_no_room() {
        let (reader, writer) = io::pipe().unwrap();
        let mut file = host_pipe_writer(writer, &Arc::default()).unwrap();
        let (waits_tx, waits_rx) = mpsc::channel();
        // The pipe's room is no multiple of the chunk, so the write that
        // waits finds some room, though less than it needs.
        let writes = thread::spawn(move || {
            let _ = waits_tx.send(count_waits());
            loop {
                match file.write(&[7; 3000]) {
                    Ok(3000) => {}
                    ended => return ended,
                }
            }
        });
        let waits = waits_rx
            .recv_timeout(MAX_WAIT)
            .expect("the writing thread never started");
        wait_until("a write sleeping on the full host pipe", || {
            waits.load(Ordering::SeqCst) > 0
        });
        drop(reader);
        assert_eq!(
            join("the write the closed reader ends", writes),
            Err(Errno::BrokenPipe),
            "File::write of 3000 bytes waiting for room in a host pipe must answer EPIPE once \
             the Host App closes its end, never a count of part of them, as Linux's PIPE_BUF keeps"
        );
    }

    // @behavior RT-459
    #[test]
    fn a_write_asked_not_to_wait_answers_eagain_where_the_pipe_is_full() {
        const MORE_THAN_FITS: usize = 64 << 20;
        let (_reader, writer) = io::pipe().unwrap();
        let pipe = HostPipe::new(FMode::WRITE);
        backend::attach(&pipe, backend::HostEnd::Write(writer)).unwrap();
        let mut file = HostPipeFile(pipe);
        // A thread of its own, so a write that waits fails the test by name.
        let writes = thread::spawn(move || {
            let mut nowait = Kiocb::new(0);
            nowait.nowait = true;
            for _ in 0..MORE_THAN_FITS / 3000 {
                match file.write_iter(&mut nowait, &[7; 3000]) {
                    Ok(3000) => {}
                    ended => return ended,
                }
            }
            Ok(MORE_THAN_FITS)
        });
        assert_eq!(
            join("the write the full pipe refuses", writes),
            Err(Errno::WouldBlock),
            "FileOperations::write_iter of 3000 bytes with Kiocb::nowait set must put them whole \
             while a host pipe has room, then answer EAGAIN, never wait or put part of them"
        );
    }

    // @behavior RT-447
    // Another test's forked child can hold the reader for its short life, so
    // the probe is retried until no reader is left.
    #[test]
    fn a_read_end_the_guest_closed_lets_the_host_pipe_go_though_nothing_came() {
        // Linux's `pipe_write` answers a write of no bytes before it looks for
        // a reader; Windows refuses one with ERROR_NO_DATA once none is left,
        // the probe a host pipe's write end itself sends.
        #[cfg(unix)]
        const PROBE: &[u8] = b"x";
        #[cfg(windows)]
        const PROBE: &[u8] = &[];
        let pipes = [("std's anonymous", io::pipe().unwrap())].into_iter();
        #[cfg(windows)]
        let pipes = pipes.chain([("Ruby's overlapped", overlapped_pipe())]);
        for (kind, (reader, mut writer)) in pipes {
            let file = host_pipe_reader(reader, &Arc::default()).unwrap();
            join(
                &format!(
                    "closing a host pipe's read end over {kind} pipe the Host App neither wrote \
                     nor closed, which ends the host pipe's blocked read,"
                ),
                thread::spawn(move || drop(file)),
            );
            let refused = join(
                "a probe of the Host App's writer meeting no reader",
                thread::spawn(move || {
                    loop {
                        match writer.write(PROBE) {
                            Ok(_) => thread::yield_now(),
                            refused => break refused.map_err(|err| err.kind()),
                        }
                    }
                }),
            );
            assert_eq!(
                refused,
                Err(io::ErrorKind::BrokenPipe),
                "closing a host pipe's read end over {kind} pipe must let the host pipe go, so \
                 the Host App's writer meets no reader"
            );
        }
    }

    /// A pipe opened overlapped at both ends, as Ruby's `IO.pipe` opens one
    /// on Windows: a named pipe's server end to read, its client to write.
    #[cfg(windows)]
    fn overlapped_pipe() -> (io::PipeReader, io::PipeWriter) {
        use std::os::windows::ffi::OsStrExt;
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        use std::sync::atomic::{AtomicU32, Ordering};

        use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
            PIPE_ACCESS_DUPLEX,
        };
        use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS};

        static SERIAL: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            r"\\.\pipe\kobako-test-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        );
        let name: Vec<u16> = std::ffi::OsStr::new(&name)
            .encode_wide()
            .chain([0])
            .collect();
        // SAFETY: `name` is NUL-terminated and outlives both calls, and each
        // handle returned valid is owned once.
        unsafe {
            let read = CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                65536,
                65536,
                0,
                std::ptr::null(),
            );
            assert_ne!(read, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
            let write = CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            );
            assert_ne!(
                write,
                INVALID_HANDLE_VALUE,
                "{}",
                io::Error::last_os_error()
            );
            (
                OwnedHandle::from_raw_handle(read).into(),
                OwnedHandle::from_raw_handle(write).into(),
            )
        }
    }

    // Another test's forked child can hold the reader a moment longer, so
    // the poll is retried until no reader is left.
    // @behavior RT-446
    #[test]
    fn a_write_end_polls_err_once_its_reader_closed_though_nothing_was_written() {
        let (reader, writer) = io::pipe().unwrap();
        let file = host_pipe_writer(writer, &Arc::default()).unwrap();
        drop(reader);
        let unread = join(
            "a poll of the write end finding ERR",
            thread::spawn(move || {
                loop {
                    let mask = file.poll(None);
                    if mask.contains(PollMask::ERR) {
                        break mask;
                    }
                    thread::yield_now();
                }
            }),
        );
        assert_eq!(
            unread,
            PollMask::OUT | PollMask::ERR,
            "File::poll of a host pipe's write end whose reader closed must answer OUT and ERR \
             before anything is written, as pipe_poll does"
        );
    }

    // @behavior RT-444
    #[test]
    fn a_poll_of_a_host_pipe_reads_as_linux_pipe_poll() {
        let (reader, mut writer) = io::pipe().unwrap();
        let file = host_pipe_reader(reader, &Arc::default()).unwrap();
        writer.write_all(b"hi").unwrap();
        drop(writer);
        let mut file = join(
            "the host pipe's end reaching the guest's buffer through its pump",
            thread::spawn(move || {
                while !file.poll(None).contains(PollMask::HUP) {
                    thread::yield_now();
                }
                file
            }),
        );
        let holding = file.poll(None);
        let mut buf = [0; 8];
        let _ = file.read(&mut buf);
        let drained = file.poll(None);

        let (reader, writer) = io::pipe().unwrap();
        let mut file = host_pipe_writer(writer, &Arc::default()).unwrap();
        drop(reader);
        let refused = join(
            "a write to the write end failing once its reader closed",
            thread::spawn(move || {
                while file.write(b"x").is_ok() {
                    thread::yield_now();
                }
                file.poll(None)
            }),
        );
        assert_eq!(
            (holding, drained, refused),
            (
                PollMask::IN | PollMask::HUP,
                PollMask::HUP,
                PollMask::OUT | PollMask::ERR
            ),
            "File::poll of a host pipe must answer as pipe_poll: a read end holding bytes after \
             its writer closed is IN and HUP, an empty one HUP alone, and a write end whose \
             reader closed OUT and ERR"
        );
    }

    // Another test's forked child can hold the reader for its short life, as
    // any process holding a pipe's reader keeps a write going, so the write
    // is retried until no reader is left.
    #[test]
    fn a_write_after_the_host_app_closed_its_end_fails_with_epipe() {
        let (reader, writer) = io::pipe().unwrap();
        let mut file = host_pipe_writer(writer, &Arc::default()).unwrap();
        drop(reader);
        let refused = join(
            "a write to the host pipe failing once its reader closed",
            thread::spawn(move || {
                loop {
                    match file.write(b"x") {
                        Ok(_) => thread::yield_now(),
                        refused => break refused,
                    }
                }
            }),
        );
        assert_eq!(
            refused,
            Err(Errno::BrokenPipe),
            "File::write of a host pipe whose reader the Host App closed must fail with EPIPE"
        );
    }
}
