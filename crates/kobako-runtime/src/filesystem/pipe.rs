//! The in-memory pipes an invocation's standard streams run over, as Linux's
//! pipefs holds anonymous pipes. Any ABI a Wasm Driver encodes reads the Preamble
//! and writes a Channel through them, so none brings its own, and a pipe's two
//! ends are open files like any other.

mod child_pipe;
mod host;

pub use child_pipe::child_pipe;
pub use host::{host_pipe_reader, host_pipe_writer};

use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::Errno;
use crate::cred::Cred;
use crate::vfs::{
    Dentry, FMode, File, FileOperations, FileSystemType, FileType, Inode, InodeOperations, Kiocb,
    Kstat, OpenHow, PollMask, SuperBlock, VfsMount, alloc_file_pseudo,
};
use crate::wait::PollTable;

/// The most bytes one write to a pipe puts whole, as Linux's `PIPE_BUF`; a
/// pipe polled writable takes that many without waiting.
pub const PIPE_BUF: usize = 4096;

/// The one Filesystem every pipe stands on, as Linux's `pipe_mnt`. No path
/// reaches it: a pipe is only ever open.
static PIPE_MNT: LazyLock<Arc<VfsMount>> = LazyLock::new(|| {
    let sb = SuperBlock::new(PipeFs).expect("pipefs fills in nothing that can fail");
    VfsMount::kern_mount(sb)
});

/// A pipe reports what it is and no length, as `get_pipe_inode` makes one.
struct PipeFs;

impl FileSystemType for PipeFs {
    fn fill_super(self: Arc<Self>, sb: &mut SuperBlock) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

impl InodeOperations for PipeFs {
    fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, Errno> {
        Ok(Kstat::new(FileType::Fifo, 0))
    }
}

/// What a pipe holds, as Linux's `pipe_inode_info`: what was written and not
/// yet read, up to a capacity.
pub struct PipeInodeInfo {
    state: Mutex<PipeState>,
    capacity: usize,
}

struct PipeState {
    bytes: Vec<u8>,
    read: usize,
    /// Whether a write found too little room for all it carried.
    overflowed: bool,
}

impl PipeInodeInfo {
    /// An empty pipe holding at most `capacity` bytes.
    pub fn new(capacity: usize) -> Arc<Self> {
        Self::with_bytes(Vec::new(), capacity)
    }

    /// A pipe already holding `bytes`, as the Preamble's stream does, with no
    /// room for more.
    pub fn from_bytes(bytes: Vec<u8>) -> Arc<Self> {
        let capacity = bytes.len();
        Self::with_bytes(bytes, capacity)
    }

    fn with_bytes(bytes: Vec<u8>, capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(PipeState {
                bytes,
                read: 0,
                overflowed: false,
            }),
            capacity,
        })
    }

    /// Everything written so far, taken out for a Channel's capture, which
    /// reads it back once the run is over, so a large capture is never
    /// copied. The pipe reads empty after, as one a reader drained does.
    pub fn take_contents(&self) -> Vec<u8> {
        let mut state = self.state();
        state.read = 0;
        std::mem::take(&mut state.bytes)
    }

    /// Whether a write found too little room for all it carried, as a
    /// capture marks its cap passed: the same write that answers short or
    /// EPIPE in the guest.
    pub fn overflowed(&self) -> bool {
        self.state().overflowed
    }

    fn state(&self) -> std::sync::MutexGuard<'_, PipeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What answers for either end of a pipe, as Linux's `pipeanon_fops`.
struct AnonPipe(Arc<PipeInodeInfo>);

impl FileOperations for AnonPipe {
    /// A pipe has no offsets, so a read takes what comes next. A drained pipe
    /// reads nothing, as a closed writer's does, and so does a read into no
    /// room, as `pipe_read` answers one.
    fn read_iter(&mut self, _iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        let mut state = self.0.state();
        let start = state.read;
        let rest = &state.bytes[start..];
        let take = rest.len().min(buf.len());
        buf[..take].copy_from_slice(&rest[..take]);
        state.read += take;
        Ok(take)
    }

    /// A pipe has no offsets, so a write lands after the last. A write past
    /// the capacity keeps what fit and marks the pipe overflowed, and one
    /// into a full pipe answers EPIPE, as wasmtime-wasi's capped output pipe
    /// answers closed once full.
    fn write_iter(&mut self, _iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        let mut state = self.0.state();
        let take = buf.len().min(self.0.capacity - state.bytes.len());
        state.overflowed |= take < buf.len();
        if take == 0 && !buf.is_empty() {
            return Err(Errno::BrokenPipe);
        }
        state.bytes.extend_from_slice(&buf[..take]);
        Ok(take)
    }

    /// Each end is ready for what it was opened for, as `pipe_poll` reads
    /// `f_mode`; nothing here waits for the other end.
    fn poll(&self, mode: FMode, _table: Option<&mut PollTable>) -> PollMask {
        if mode.contains(FMode::READ) {
            PollMask::IN
        } else {
            PollMask::OUT
        }
    }

    /// Neither end takes a position, as `create_pipe_files` calls
    /// `stream_open` on both.
    fn is_stream(&self) -> bool {
        true
    }
}

/// The read and the write end of `pipe`, opened as `cred`, as Linux's
/// `create_pipe_files` opens both on one inode as the calling task. Neither
/// takes a position.
pub fn create_pipe_files(pipe: &Arc<PipeInodeInfo>, cred: &Arc<Cred>) -> (File, File) {
    let inode = Inode::new(&Kstat::new(FileType::Fifo, 0), Arc::new(PipeFs));
    let write = alloc_file_pseudo(
        inode,
        &PIPE_MNT,
        &OpenHow {
            write: true,
            ..OpenHow::default()
        },
        Box::new(AnonPipe(pipe.clone())),
        cred,
    );
    let read = write.alloc_file_clone(
        &OpenHow {
            read: true,
            ..OpenHow::default()
        },
        Box::new(AnonPipe(pipe.clone())),
    );
    (read, write)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taking_the_contents_hands_over_what_was_written_and_leaves_the_pipe_drained() {
        let pipe = PipeInodeInfo::from_bytes(b"abcd".to_vec());
        let (mut reader, _) = create_pipe_files(&pipe, &Arc::default());
        let mut buf = [0; 2];
        reader
            .read(&mut buf)
            .expect("a pipe holding bytes reads them");
        let buffer = pipe.state().bytes.as_ptr();
        let contents = pipe.take_contents();
        assert_eq!(
            (contents.as_ptr(), contents, reader.read(&mut buf)),
            (buffer, b"abcd".to_vec(), Ok(0)),
            "a pipe's contents through take_contents must be the buffer its writes landed in, \
             leaving a pipe that reads nothing more"
        );
    }

    #[test]
    fn a_reader_reads_in_order_then_nothing() {
        let (mut reader, _) =
            create_pipe_files(&PipeInodeInfo::from_bytes(b"abc".to_vec()), &Arc::default());
        let mut buf = [0; 2];
        assert_eq!(
            (
                reader.read(&mut buf),
                buf,
                reader.read(&mut buf),
                reader.read(&mut buf)
            ),
            (Ok(2), *b"ab", Ok(1), Ok(0)),
            "File::read of a pipe's read end holding three bytes in steps of two must take them \
             in order, then nothing"
        );
    }

    // @behavior RT-217
    #[test]
    fn a_read_into_no_room_reads_nothing() {
        let (mut reader, _) =
            create_pipe_files(&PipeInodeInfo::from_bytes(b"a".to_vec()), &Arc::default());
        let mut byte = [0];
        assert_eq!(
            (reader.read(&mut []), reader.read(&mut byte), byte),
            (Ok(0), Ok(1), *b"a"),
            "File::read of a pipe into no room must read nothing and leave its bytes for the next"
        );
    }

    #[test]
    fn a_writer_keeps_what_fits_and_fails_past_its_capacity() {
        let pipe = PipeInodeInfo::new(3);
        let (_, mut writer) = create_pipe_files(&pipe, &Arc::default());
        assert_eq!(
            (
                writer.write(b"ab"),
                pipe.overflowed(),
                writer.write(b"cd"),
                pipe.overflowed(),
                writer.write(b"e"),
                pipe.take_contents()
            ),
            (
                Ok(2),
                false,
                Ok(1),
                true,
                Err(Errno::BrokenPipe),
                b"abc".to_vec()
            ),
            "File::write past a pipe's capacity must keep what fit and mark the pipe \
             overflowed, then answer EPIPE once full, and PipeInodeInfo::contents must read \
             what was written"
        );
    }

    #[test]
    fn a_writer_filling_the_capacity_exactly_does_not_overflow() {
        let pipe = PipeInodeInfo::new(3);
        let (_, mut writer) = create_pipe_files(&pipe, &Arc::default());
        assert_eq!(
            (writer.write(b"abc"), writer.write(b""), pipe.overflowed()),
            (Ok(3), Ok(0), false),
            "File::write of exactly a pipe's capacity, then of nothing, must take it all \
             without marking the pipe overflowed"
        );
    }

    #[test]
    fn a_pipe_takes_no_position() {
        let ends = create_pipe_files(&PipeInodeInfo::new(1), &Arc::default());
        for end in <[_; 2]>::from(ends) {
            assert!(
                end.is_stream() && !end.mode().contains(FMode::LSEEK),
                "create_pipe_files must open each end as a stream with no position"
            );
        }
    }

    // @behavior RT-198
    #[test]
    fn a_pipe_reports_a_fifo() {
        let (reader, _writer) = create_pipe_files(&PipeInodeInfo::new(1), &Arc::default());
        assert_eq!(
            reader.getattr().map(|metadata| metadata.file_type).ok(),
            Some(FileType::Fifo),
            "File::getattr of an end create_pipe_files made must report a FIFO"
        );
    }
}
