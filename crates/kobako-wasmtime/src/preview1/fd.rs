//! The 21 `fd_*` calls over kobako's descriptor table.
//!
//! The runtime's open file decides each answer, so this keeps only what
//! preview1 itself defines: which file a number stands for, its rights, a
//! preopen's name, and what wasi-testsuite asks of a directory's position.
//! It also keeps what a Linux syscall entry checks before the VFS: which
//! descriptor a call takes, the order of its errors, and the caller's buffer.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kobako_runtime::cred::Cred;
use kobako_runtime::filesystem::{FileType, Iattr, Kstat, SetTime};
use kobako_runtime::vfs::{self, verify_dirent_name, DirContext, DirEmit, File, Whence};
use wiggle::{GuestMemory as WitxMemory, GuestPtr, GuestType};

use super::descriptors::{Descriptor, FileRef, FileRefMut};
use super::errno::{Answer, Errno};
use super::memory::GuestMemory;
use super::types::{self, Fdflags, Filetype, Fstflags, Rights};
use crate::preview2::{filesystem, try_to_nanos};
use crate::wasi::Wasi;

/// What a preopen allows itself: every path call, as wasmtime-wasi hands
/// most userlands.
fn preopen_rights() -> Rights {
    Rights::PATH_CREATE_DIRECTORY
        | Rights::PATH_CREATE_FILE
        | Rights::PATH_LINK_SOURCE
        | Rights::PATH_LINK_TARGET
        | Rights::PATH_OPEN
        | Rights::FD_READDIR
        | Rights::PATH_READLINK
        | Rights::PATH_RENAME_SOURCE
        | Rights::PATH_RENAME_TARGET
        | Rights::PATH_FILESTAT_GET
        | Rights::PATH_FILESTAT_SET_TIMES
        | Rights::FD_FILESTAT_GET
        | Rights::FD_FILESTAT_SET_TIMES
        | Rights::PATH_SYMLINK
        | Rights::PATH_REMOVE_DIRECTORY
        | Rights::PATH_UNLINK_FILE
}

/// What a file opened beneath a directory may hold. Reading and writing are
/// both inherited whatever the Mount's access or the directory's own mode,
/// since wasi-libc intersects them before asking and Linux takes an open's
/// mode from its flags alone: a read-only Mount answers a write itself, as
/// `ROFS`.
fn directory_rights_inheriting() -> Rights {
    preopen_rights()
        | Rights::FD_DATASYNC
        | Rights::FD_READ
        | Rights::FD_SEEK
        | Rights::FD_FDSTAT_SET_FLAGS
        | Rights::FD_SYNC
        | Rights::FD_TELL
        | Rights::FD_WRITE
        | Rights::FD_ADVISE
        | Rights::FD_ALLOCATE
        | Rights::FD_FILESTAT_SET_SIZE
        | Rights::POLL_FD_READWRITE
}

/// What `fd` stands for, a file that stands only for its path included, as
/// `fdget_raw` takes one.
fn get_descriptor(wasi: &Wasi, fd: u32) -> Answer<&Descriptor> {
    wasi.descriptors().get(fd).ok_or_else(|| Errno::Badf.into())
}

/// The file `fd` stands for, one that stands only for its path included, as
/// `fdget_raw` takes one.
fn get_raw_file(wasi: &Wasi, fd: u32) -> Answer<FileRef<'_>> {
    wasi.file(fd).ok_or_else(|| Errno::Badf.into())
}

/// The open file `fd` stands for, refusing one that stands only for its path,
/// as `fdget` does.
pub(crate) fn get_file(wasi: &Wasi, fd: u32) -> Answer<FileRef<'_>> {
    match wasi.file(fd) {
        Some(file) if !file.is_path() => Ok(file),
        _ => Err(Errno::Badf.into()),
    }
}

/// The open file `fd` stands for, to change, refusing one that stands only for
/// its path, as `fdget` does.
fn get_file_mut(wasi: &mut Wasi, fd: u32) -> Answer<FileRefMut<'_>> {
    match wasi.file_mut(fd) {
        Some(file) if !file.is_path() => Ok(file),
        _ => Err(Errno::Badf.into()),
    }
}

/// The open file `fd` stands for, in a call about its position. wasi-testsuite
/// has a directory refuse one, where Linux would seek it.
fn get_seekable(wasi: &mut Wasi, fd: u32) -> Answer<FileRefMut<'_>> {
    match get_file_mut(wasi, fd)? {
        file if file.is_directory() => Err(Errno::Badf.into()),
        file => Ok(file),
    }
}

/// A call any file or directory answers, which preview1 refuses for
/// stdio.
fn refuse_stream(wasi: &Wasi, fd: u32) -> Answer {
    match get_raw_file(wasi, fd)?.is_stream() {
        true => Err(Errno::Badf.into()),
        false => Ok(()),
    }
}

/// `file_type` as a preview1 `filetype`, which has no code for a FIFO and two
/// for the one kind `st_mode` names a socket.
impl From<FileType> for Filetype {
    fn from(file_type: FileType) -> Self {
        match file_type {
            FileType::Dir => Self::Directory,
            FileType::Symlink => Self::SymbolicLink,
            FileType::RegFile => Self::RegularFile,
            FileType::Sock => Self::SocketStream,
            FileType::Blkdev => Self::BlockDevice,
            FileType::Chrdev => Self::CharacterDevice,
            _ => Self::Unknown,
        }
    }
}

/// A `filestat` for what a Filesystem reports a path names, as `cred` sees
/// it, at time zero where it keeps no time.
pub(crate) fn to_filestat(cred: &Cred, stat: Kstat) -> Answer<types::Filestat> {
    let stat = vfs::cp_new_stat(cred, stat)?;
    Ok(types::Filestat {
        dev: stat.dev,
        ino: stat.ino,
        filetype: stat.file_type.into(),
        nlink: stat.nlink,
        size: stat.size,
        atim: to_timestamp(stat.atime)?,
        mtim: to_timestamp(stat.mtime)?,
        ctim: to_timestamp(stat.ctime)?,
    })
}

/// `time` as a preview1 `timestamp`, nanoseconds since the Unix epoch, and
/// zero for none or one before it. One past what the `u64` holds answers
/// `OVERFLOW`, as wasmtime-wasi's conversion from a `datetime` does.
fn to_timestamp(time: Option<SystemTime>) -> Answer<u64> {
    let Some(since) = time.and_then(|time| time.duration_since(UNIX_EPOCH).ok()) else {
        return Ok(0);
    };
    try_to_nanos(since).map_err(|_| Errno::Overflow.into())
}

/// Set the times `flags` ask through `call`, answering before it looks at the
/// name or the descriptor where they ask none, as Linux's `utimensat` does
/// for both. Setting a timestamp and setting it to now are exclusive: asking
/// both is `INVAL`.
pub(crate) fn utimensat(
    atim: types::Timestamp,
    mtim: types::Timestamp,
    flags: Fstflags,
    call: impl FnOnce(&Iattr) -> Answer,
) -> Answer {
    match to_iattr(atim, mtim, flags)? {
        Some(times) => call(&times),
        None => Ok(()),
    }
}

/// The times `flags` ask to set, `None` where they ask none.
fn to_iattr(
    atim: types::Timestamp,
    mtim: types::Timestamp,
    flags: Fstflags,
) -> Answer<Option<Iattr<'static>>> {
    let time = |at, set, now| match (flags.contains(set), flags.contains(now)) {
        (true, true) => Err(Errno::Inval),
        (true, false) => Ok(Some(SetTime::At(UNIX_EPOCH + Duration::from_nanos(at)))),
        (false, true) => Ok(Some(SetTime::Now)),
        (false, false) => Ok(None),
    };
    let atime = time(atim, Fstflags::ATIM, Fstflags::ATIM_NOW)?;
    let mtime = time(mtim, Fstflags::MTIM, Fstflags::MTIM_NOW)?;
    Ok((atime.is_some() || mtime.is_some()).then(|| Iattr::for_times(atime, mtime)))
}

pub(crate) fn advise(wasi: &mut Wasi, fd: u32, offset: u64, len: u64) -> Answer {
    Ok(get_file_mut(wasi, fd)?.fadvise(offset, len)?)
}

pub(crate) fn allocate(wasi: &mut Wasi, fd: u32, offset: u64, len: u64) -> Answer {
    Ok(get_file_mut(wasi, fd)?.fallocate(offset, len)?)
}

pub(crate) fn close(wasi: &mut Wasi, fd: u32) -> Answer {
    match wasi.take(fd).ok_or(Errno::Badf)? {
        Some(file) => Ok(file.close()?),
        None => Ok(()),
    }
}

pub(crate) fn sync(wasi: &mut Wasi, fd: u32, datasync: bool) -> Answer {
    Ok(get_file_mut(wasi, fd)?.fsync(datasync)?)
}

pub(crate) fn fdstat_get(wasi: &Wasi, fd: u32) -> Answer<types::Fdstat> {
    let preopen = get_descriptor(wasi, fd)?.preopen_path.is_some();
    Ok(to_fdstat(&*get_raw_file(wasi, fd)?, preopen))
}

/// What `fd_fdstat_get` reports of `file`, a preopen's root when `preopen`.
fn to_fdstat(file: &File, preopen: bool) -> types::Fdstat {
    let mut fs_flags = Fdflags::empty();
    fs_flags.set(Fdflags::APPEND, file.is_append());
    fs_flags.set(Fdflags::NONBLOCK, file.is_nonblock());
    fs_flags.set(Fdflags::DSYNC, file.is_dsync());
    // Linux's `O_RSYNC` is `O_SYNC`, so a file opened to sync holds both.
    fs_flags.set(Fdflags::SYNC | Fdflags::RSYNC, file.is_sync());
    let (fs_rights_base, fs_rights_inheriting) = if file.is_stream() {
        let mut rights = Rights::empty();
        rights.set(Rights::FD_READ, file.is_readable());
        rights.set(Rights::FD_WRITE, file.is_writable());
        (rights, rights)
    } else if preopen {
        (preopen_rights(), directory_rights_inheriting())
    } else {
        let mut rights = Rights::all();
        if file.is_directory() {
            rights -=
                Rights::FD_SEEK | Rights::FD_FILESTAT_SET_SIZE | Rights::PATH_FILESTAT_SET_SIZE;
        }
        if !file.is_readable() {
            rights -= Rights::FD_READ | Rights::FD_READDIR;
        }
        if !file.is_writable() {
            rights -= Rights::FD_WRITE;
        }
        match file.is_directory() {
            true => (rights, directory_rights_inheriting()),
            false => (rights, rights),
        }
    };
    types::Fdstat {
        fs_filetype: file.file_type().into(),
        fs_flags,
        fs_rights_base,
        fs_rights_inheriting,
    }
}

pub(crate) fn fdstat_set_flags(wasi: &mut Wasi, fd: u32, flags: Fdflags) -> Answer {
    get_file_mut(wasi, fd)?.setfl(
        flags.contains(Fdflags::APPEND),
        flags.contains(Fdflags::NONBLOCK),
    );
    Ok(())
}

/// Rights only narrow at open, so a later change is unsupported.
pub(crate) fn fdstat_set_rights(wasi: &Wasi, fd: u32) -> Answer {
    refuse_stream(wasi, fd)?;
    Err(Errno::Notsup.into())
}

pub(crate) fn filestat_get(wasi: &Wasi, fd: u32) -> Answer<types::Filestat> {
    let stat = get_raw_file(wasi, fd)?.getattr()?;
    to_filestat(wasi.cred(), stat)
}

/// Refuse a size or offset Linux's signed `loff_t` reads as negative, before
/// the descriptor is looked for, as `ksys_ftruncate`, `ksys_pread64`, and
/// `ksys_pwrite64` check it before `fdget`.
fn ensure_offset(at: u64) -> Answer {
    match at > vfs::OFFSET_MAX {
        true => Err(Errno::Inval.into()),
        false => Ok(()),
    }
}

pub(crate) fn filestat_set_size(wasi: &mut Wasi, fd: u32, size: u64) -> Answer {
    ensure_offset(size)?;
    Ok(get_file_mut(wasi, fd)?.truncate(size)?)
}

pub(crate) fn filestat_set_times(wasi: &Wasi, fd: u32, times: &Iattr) -> Answer {
    let file = get_file(wasi, fd)?;
    Ok(filesystem::set_times(
        wasi.cred(),
        wasi.walk_guard(),
        &file,
        times,
    )?)
}

pub(crate) fn pread(
    wasi: &mut Wasi,
    mem: &mut GuestMemory<'_, '_>,
    fd: u32,
    iovs: types::IovecArray,
    offset: u64,
) -> Answer<types::Size> {
    ensure_offset(offset)?;
    let buf = mem.read_first_non_empty_iovec(iovs)?;
    let mut file = get_file_mut(wasi, fd)?;
    file.may_pread(offset)?;
    Ok(file.pread(mem.bytes_mut(buf)?, offset)?.try_into()?)
}

pub(crate) fn prestat_get(wasi: &Wasi, fd: u32) -> Answer<types::Prestat> {
    match &get_descriptor(wasi, fd)?.preopen_path {
        Some(at) => Ok(types::Prestat::Dir(types::PrestatDir {
            pr_name_len: at.len().try_into()?,
        })),
        None => Err(Errno::Badf.into()),
    }
}

pub(crate) fn prestat_dir_name(
    wasi: &Wasi,
    mem: &mut GuestMemory<'_, '_>,
    fd: u32,
    path: GuestPtr<u8>,
    path_len: u32,
) -> Answer {
    match &get_descriptor(wasi, fd)?.preopen_path {
        Some(at) => {
            let name = at.as_bytes();
            if name.len() > path_len as usize {
                return Err(Errno::Nametoolong.into());
            }
            mem.write_bytes(path, name)
        }
        None => Err(Errno::Notdir.into()),
    }
}

pub(crate) fn pwrite(
    wasi: &mut Wasi,
    mem: &mut GuestMemory<'_, '_>,
    fd: u32,
    ciovs: types::CiovecArray,
    offset: u64,
) -> Answer<types::Size> {
    ensure_offset(offset)?;
    let buf = mem.read_first_non_empty_ciovec(ciovs)?;
    let mut file = get_file_mut(wasi, fd)?;
    file.may_pwrite(offset)?;
    Ok(file.pwrite(mem.bytes(buf)?, offset)?.try_into()?)
}

pub(crate) fn read(
    wasi: &mut Wasi,
    mem: &mut GuestMemory<'_, '_>,
    fd: u32,
    iovs: types::IovecArray,
) -> Answer<types::Size> {
    let buf = mem.read_first_non_empty_iovec(iovs)?;
    let mut file = get_file_mut(wasi, fd)?;
    file.may_read()?;
    // Bounded before the file is asked, as a trap takes no bytes from a pipe.
    Ok(file.read(mem.bytes_mut(buf)?)?.try_into()?)
}

/// The `dirent` header ahead of one entry's name, its `d_next` left for the
/// listing to fill in once it knows it.
fn to_dirent_header(emit: &DirEmit<'_>, d_ino: u64) -> Answer<Vec<u8>> {
    let mut header = vec![0; types::Dirent::guest_size() as usize];
    WitxMemory::Unshared(&mut header).write(
        GuestPtr::new(0),
        types::Dirent {
            d_next: 0,
            d_ino,
            d_namlen: emit.name.len().try_into()?,
            d_type: emit.file_type.into(),
        },
    )?;
    Ok(header)
}

/// One entry as a preview1 `dirent` at `used` bytes into the buffer, cut off
/// where it ends, answering where its header stands when it fit whole.
fn write_dirent(
    mem: &mut GuestMemory<'_, '_>,
    buf: (GuestPtr<u8>, u32),
    used: &mut u32,
    cred: &Cred,
    emit: &DirEmit<'_>,
) -> Answer<Option<u32>> {
    let (start, capacity) = buf;
    let at = *used;
    let header = to_dirent_header(emit, vfs::ino_of(cred, emit.identity)?)?;
    let mut whole = true;
    for part in [&header[..], emit.name.as_bytes()] {
        let room = (capacity - *used) as usize;
        let take = part.len().min(room);
        if take > 0 {
            mem.write_bytes(start.add(*used)?, &part[..take])?;
        }
        *used += u32::try_from(take)?;
        whole &= take == part.len();
    }
    Ok(whole.then_some(at))
}

/// Where a listing goes on from past the entry whose header stands at `at`,
/// as `filldir64` writes `prev->d_off` once the next entry or the listing's end
/// says, `d_next` leading each header.
fn write_d_next(
    mem: &mut GuestMemory<'_, '_>,
    start: GuestPtr<u8>,
    at: u32,
    d_next: u64,
) -> Answer {
    mem.write_bytes(start.add(at)?, &d_next.to_le_bytes())?;
    Ok(())
}

/// A directory's entries from the `cookie`th on, cut off where the buffer
/// ends.
pub(crate) fn readdir(
    wasi: &mut Wasi,
    mem: &mut GuestMemory<'_, '_>,
    fd: u32,
    start: GuestPtr<u8>,
    capacity: u32,
    cookie: u64,
) -> Answer<types::Size> {
    let cred = wasi.cred().clone();
    let mut dir = get_file_mut(wasi, fd)?;
    // preview1 names where a listing goes on by its cookie, as wasi-libc's
    // `seekdir` moves a directory's position before `getdents`; a listing going
    // on from where the last one stopped needs no seek.
    if cookie != dir.pos() {
        let cookie = i64::try_from(cookie).map_err(|_| kobako_runtime::Errno::InvalidInput)?;
        dir.llseek(cookie, Whence::Set)?;
    }
    let mut used: u32 = 0;
    let mut write_error = None;
    let mut last_whole = None;
    let mut actor = |emit: &DirEmit<'_>| {
        let outcome = verify_dirent_name(emit.name)
            .map_err(Into::into)
            .and_then(|()| match last_whole.take() {
                Some(at) => write_d_next(mem, start, at, emit.offset),
                None => Ok(()),
            })
            .and_then(|()| write_dirent(mem, (start, capacity), &mut used, &cred, emit));
        match outcome {
            Ok(whole) => {
                last_whole = whole;
                whole.is_some()
            }
            Err(error) => {
                write_error = Some(error);
                false
            }
        }
    };
    let answer = dir.iterate_dir(&mut DirContext::new(0, &mut actor));
    // The last entry written whole goes on from where the listing stopped,
    // as `getdents64` sets the last `d_off` from `f_pos`.
    if let Some(at) = last_whole {
        write_d_next(mem, start, at, dir.pos())?;
    }
    // preview1 reads a count short of the buffer as the directory's end, so a
    // listing an error stopped answers the error over what it wrote. Linux's
    // `getdents64` answers the bytes and leaves the error to the next call,
    // which a preview1 guest never makes.
    match answer.err().map(Into::into).or(write_error) {
        Some(error) => Err(error),
        None => Ok(used),
    }
}

/// preview1 renumbering moves `from` onto `to`, both already open, then
/// closes what stood at `to`, ignoring how its close answers, as Linux's
/// `do_dup2` installs the file before `filp_close` of the one it replaced.
pub(crate) fn renumber(wasi: &mut Wasi, from: u32, to: u32) -> Answer {
    if wasi.descriptors().get(from).is_none() || wasi.descriptors().get(to).is_none() {
        return Err(Errno::Badf.into());
    }
    if from == to {
        return Ok(());
    }
    let tofree = wasi.take(to).expect("found open above");
    let descriptors = wasi.descriptors_mut();
    let file = descriptors.remove(from).expect("found open above");
    descriptors.place(to, file);
    if let Some(file) = tofree {
        let _ = file.close();
    }
    Ok(())
}

pub(crate) fn seek(wasi: &mut Wasi, fd: u32, offset: i64, whence: types::Whence) -> Answer<u64> {
    let whence = match whence {
        types::Whence::Set => Whence::Set,
        types::Whence::Cur => Whence::Cur,
        types::Whence::End => Whence::End,
    };
    Ok(get_seekable(wasi, fd)?.llseek(offset, whence)?)
}

pub(crate) fn tell(wasi: &mut Wasi, fd: u32) -> Answer<u64> {
    seek(wasi, fd, 0, types::Whence::Cur)
}

pub(crate) fn write(
    wasi: &mut Wasi,
    mem: &mut GuestMemory<'_, '_>,
    fd: u32,
    ciovs: types::CiovecArray,
) -> Answer<types::Size> {
    let buf = mem.read_first_non_empty_ciovec(ciovs)?;
    let mut file = get_file_mut(wasi, fd)?;
    file.may_write()?;
    Ok(file.write(mem.bytes(buf)?)?.try_into()?)
}

#[cfg(test)]
mod tests {
    //! Witness that renumbering onto an open file closes it as `fd_close`
    //! does, so its Filesystem learns of the close and may refuse it.
    use std::sync::Arc;

    use super::Filetype;

    // @behavior RT-195
    #[test]
    fn a_special_files_kind_reads_as_preview1_names_it() {
        assert_eq!(
            [
                FileType::Sock,
                FileType::Blkdev,
                FileType::Chrdev,
                FileType::Fifo,
                FileType::Unknown,
            ]
            .map(Filetype::from),
            [
                Filetype::SocketStream,
                Filetype::BlockDevice,
                Filetype::CharacterDevice,
                Filetype::Unknown,
                Filetype::Unknown,
            ],
            "a filestat must name a socket as a stream, each device as itself, and a FIFO, which \
             preview1 has no code for, as unknown"
        );
    }

    use super::{
        fdstat_get, fdstat_set_flags, filestat_set_size, filestat_set_times, readdir, renumber,
        seek, sync, tell, utimensat, Answer, Errno, Fdflags, Fstflags,
    };

    /// `fd_filestat_set_times` of `fd` setting both times to zero as `flags`
    /// ask, as the dispatcher answers it.
    fn set_times(wasi: &Wasi, fd: u32, flags: Fstflags) -> Answer {
        utimensat(0, 0, flags, |times| filestat_set_times(wasi, fd, times))
    }
    use crate::preview1::memory::GuestMemory;
    use crate::preview1::path::{
        create_directory, filestat_set_times as path_set_times, open as path_open, readlink,
        rename, symlink, PathOpen,
    };
    use crate::preview1::types::{self, Rights, Whence};
    use crate::wasi::Wasi;
    use kobako_runtime::filesystem::{
        FileOperations, FileType, Filesystem, InodeOperations, Kstat, Lookup,
    };
    use kobako_runtime::mount::{Access, Mount};
    use kobako_runtime::security::prepare_creds;
    use kobako_runtime::vfs::{self, Dentry, File, Inode, OpenHow, Path, PATH_MAX};
    use wiggle::{GuestPtr, GuestType};

    /// What `do_file_open` takes for an open `how` asks.
    fn flags_of(how: &OpenHow) -> vfs::OpenFlags {
        vfs::build_open_flags(how).expect("the flags must mean an open")
    }

    /// A context holding the three standard streams and `mounts`, at most
    /// `limit` descriptors open, as a Driver makes one.
    fn wasi_of(mounts: Vec<Mount>, limit: Option<usize>) -> Wasi {
        Wasi::with_mounts(mounts, limit).unwrap_or_else(|_| panic!("the context must make"))
    }

    /// A context holding only the three standard streams.
    fn standard_streams() -> Wasi {
        wasi_of(Vec::new(), None)
    }

    /// The code a call answered, if it answered one.
    fn errno<T>(answer: Answer<T>) -> Option<Errno> {
        answer.err().and_then(|err| err.downcast().ok())
    }

    // @behavior RT-401
    #[test]
    fn a_standard_streams_descriptor_holds_its_pipe_apart_from_preview2s_handles() {
        use crate::invocation::Invocation;
        use crate::preview2::bindings::wasi_io_streams_0_2_12::{InputStream, OutputStream};
        use crate::preview2::bindings::IoHost as _;

        let config = crate::config::Config::for_profile(kobako_runtime::profile::Profile::Hermetic);
        let mut guest = Invocation::new(Wasi::with_stdin(&config, b"hi".to_vec()));
        let read = guest.streams_input_stream_read(InputStream(1), 16).ok();
        let dropped_while_open = guest.streams_output_stream_drop(OutputStream(2)).is_ok();
        let closed = errno(super::close(guest.wasi_mut(), 1));
        let dropped_once_closed = guest.streams_output_stream_drop(OutputStream(2)).is_ok();
        assert_eq!(
            (read, dropped_while_open, closed, dropped_once_closed),
            (Some(b"hi".to_vec()), false, None, true),
            "stdin's bytes must read through preview2's input-stream under handle 1, as \
             wasi:cli's get-stdin hands it; dropping stdout's output-stream must trap while \
             descriptor 1 stands over it, as the Canonical ABI traps a drop of a lent handle, and \
             succeed once fd_close closed descriptor 1"
        );
    }

    // @behavior RT-442
    #[test]
    fn a_preview2_read_of_an_empty_stdin_pipe_answers_nothing_at_once() {
        use crate::invocation::Invocation;
        use crate::preview2::bindings::wasi_io_streams_0_2_12::InputStream;
        use crate::preview2::bindings::IoHost as _;
        use crate::waits::MAX_WAIT;
        use crate::wasi::Process;

        let config = crate::config::Config::for_profile(kobako_runtime::profile::Profile::Hermetic);
        let (reader, writer) = std::io::pipe().expect("the host must make a pipe");
        let process = Process {
            argv: Vec::new(),
            pipes: kobako_runtime::ChildPipes {
                stdin: Some(reader),
                ..Default::default()
            },
        };
        let wasi = Wasi::for_invocation(&config, &[], Some(process))
            .unwrap_or_else(|_| panic!("the context must make"));
        let mut guest = Invocation::new(wasi);
        // Ends a read that waits, so a regression fails instead of hanging.
        let closer = std::thread::spawn(move || {
            std::thread::sleep(MAX_WAIT);
            drop(writer);
        });
        let read = guest.streams_input_stream_read(InputStream(1), 16).ok();
        assert_eq!(
            read,
            Some(Vec::new()),
            "a preview2 read of a stdin pipe the host app holds open and empty must answer no \
             bytes at once, as io.wit makes a read non-blocking"
        );
        drop(closer);
    }

    // @behavior RT-445
    #[test]
    fn a_preview2_write_to_a_full_stdout_pipe_is_offered_nothing_instead_of_waiting() {
        use crate::invocation::Invocation;
        use crate::preview2::bindings::wasi_io_streams_0_2_12::OutputStream;
        use crate::preview2::bindings::IoHost as _;
        use crate::waits::wait_until;
        use crate::wasi::Process;

        let config = crate::config::Config::for_profile(kobako_runtime::profile::Profile::Hermetic);
        let (reader, writer) = std::io::pipe().expect("the host must make a pipe");
        let process = Process {
            argv: Vec::new(),
            pipes: kobako_runtime::ChildPipes {
                stdout: Some(writer),
                ..Default::default()
            },
        };
        let wasi = Wasi::for_invocation(&config, &[], Some(process))
            .unwrap_or_else(|_| panic!("the context must make"));
        let mut guest = Invocation::new(wasi);
        // A write that waits holds this thread until the test fails and its
        // unread end drops, which ends the write with EPIPE.
        let offerer = std::thread::spawn(move || {
            let mut offers = Vec::new();
            while let Ok(offer) = guest.streams_output_stream_check_write(OutputStream(2)) {
                offers.push(offer);
                if offer == 0 || offers.len() > 1 << 10 {
                    break;
                }
                let written = guest.streams_output_stream_write(
                    OutputStream(2),
                    vec![7; usize::try_from(offer).expect("an offer fits memory")],
                );
                if written.is_err() {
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
            "preview2 check-write on a stdout pipe the host app does not read must offer what \
             fits until the pipe is full, then nothing, and the writes it offered must never wait, \
             as io.wit makes a write non-blocking"
        );
    }

    // @behavior RT-177
    #[test]
    fn a_standard_stream_answers_as_a_pipe_does() {
        let mut wasi = standard_streams();
        assert_eq!(
            [
                errno(sync(&mut wasi, 1, false)),
                errno(filestat_set_size(&mut wasi, 1, 0)),
                errno(tell(&mut wasi, 0)),
                errno(tell(&mut wasi, 1)),
            ],
            [
                Some(Errno::Inval),
                Some(Errno::Inval),
                Some(Errno::Spipe),
                Some(Errno::Spipe)
            ],
            "fd_sync and fd_filestat_set_size on a standard stream through preview1 must answer \
             EINVAL, and a call about its position ESPIPE, as Linux answers for a pipe"
        );
    }

    /// A file whose Filesystem refuses to close it.
    struct RefusesClose;

    impl FileOperations for RefusesClose {
        fn flush(&mut self) -> Result<(), kobako_runtime::Errno> {
            Err(kobako_runtime::Errno::PermissionDenied)
        }
    }

    /// A file its Filesystem opens with no position.
    struct LacksPosition;

    impl FileOperations for LacksPosition {
        fn is_stream(&self) -> bool {
            true
        }
    }

    /// A directory holding at every name an entry of the kind it names, whose
    /// open answers what its function makes.
    struct Holds(FileType, fn() -> Box<dyn FileOperations>);

    /// A directory holding a file its Filesystem refuses to close.
    const HOLDS_REFUSES_CLOSE: Holds = Holds(FileType::RegFile, || Box::new(RefusesClose));

    impl kobako_runtime::filesystem::FileSystemType for Holds {
        fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), kobako_runtime::Errno> {
            sb.d_make_root(kobako_runtime::vfs::Inode::new(
                &kobako_runtime::Kstat::new(kobako_runtime::FileType::Dir, 0),
                self,
            ));
            Ok(())
        }
    }

    impl InodeOperations for Holds {
        fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, kobako_runtime::Errno> {
            Ok(Kstat::new(FileType::Dir, 0))
        }

        fn lookup(&self, _dentry: &Dentry) -> Result<Lookup, kobako_runtime::Errno> {
            let found = Kstat::new(self.0, 0);
            Ok(Lookup::Found(Inode::new(
                &found,
                Arc::new(Self(self.0, self.1)),
            )))
        }

        fn open(
            &self,
            _dentry: &Dentry,
            _options: &OpenHow,
        ) -> Result<Box<dyn FileOperations>, kobako_runtime::Errno> {
            Ok((self.1)())
        }
    }

    /// The file `holds` holds, opened as `how` asks beneath a Mount that
    /// writes when `how` does.
    fn open_held(holds: Holds, how: &OpenHow) -> File {
        let access = match how.write {
            true => Access::ReadWrite,
            false => Access::Read,
        };
        let mount = Mount::new(
            "/",
            Filesystem::new(holds).expect("the instance must stand"),
            access,
        )
        .expect("/ is a guest path");
        let start = Path::root(mount.mnt());
        vfs::do_file_open(&prepare_creds(&[], None), &start, "file", &flags_of(how))
            .unwrap_or_else(|_| panic!("the file must open"))
    }

    fn open_file() -> File {
        let mut how = OpenHow::default();
        how.read = true;
        open_held(HOLDS_REFUSES_CLOSE, &how)
    }

    // @behavior RT-176
    #[test]
    fn a_file_without_fsync_refuses_a_sync() {
        let mut wasi = standard_streams();
        let fd = wasi.push_file(open_file()).expect("a descriptor to sync");
        assert_eq!(
            errno(sync(&mut wasi, fd, false)),
            Some(Errno::Inval),
            "fd_sync on a file whose Filesystem has no fsync must answer EINVAL"
        );
    }

    // @behavior RT-129
    #[test]
    fn a_file_set_not_to_block_reports_it() {
        let mut wasi = standard_streams();
        let fd = wasi.push_file(open_file()).expect("a descriptor to set");
        let flags = |wasi: &Wasi| {
            fdstat_get(wasi, fd)
                .unwrap_or_else(|_| panic!("the file must report its flags"))
                .fs_flags
        };
        assert!(
            fdstat_set_flags(&mut wasi, fd, Fdflags::NONBLOCK | Fdflags::SYNC).is_ok(),
            "fd_fdstat_set_flags asking not to block and to sync must succeed, as Linux's setfl"
        );
        assert_eq!(
            flags(&wasi),
            Fdflags::NONBLOCK,
            "fd_fdstat_get after fd_fdstat_set_flags must report not blocking and, as Linux's \
             setfl ignores it, no sync"
        );
    }

    // A pipe end is open one way only, so a stream open both ways comes from
    // a Filesystem's open.
    // @behavior RT-275
    #[test]
    fn a_stream_reports_what_it_was_opened_and_set_for() {
        let mut wasi = standard_streams();
        let mut how = OpenHow::default();
        how.read = true;
        how.write = true;
        let fd = wasi
            .push_file(open_held(
                Holds(FileType::RegFile, || Box::new(LacksPosition)),
                &how,
            ))
            .expect("a descriptor to set");
        assert!(
            fdstat_set_flags(&mut wasi, fd, Fdflags::APPEND | Fdflags::NONBLOCK).is_ok(),
            "fd_fdstat_set_flags asking a stream to append and not to block must succeed"
        );
        let stat = fdstat_get(&wasi, fd).unwrap_or_else(|_| panic!("the stream must report"));
        assert_eq!(
            (
                stat.fs_flags,
                stat.fs_rights_base
                    .contains(Rights::FD_READ | Rights::FD_WRITE)
            ),
            (Fdflags::APPEND | Fdflags::NONBLOCK, true),
            "fd_fdstat_get on a stream open to read and write, set to append and not to block, \
             must report both flags and both rights, as Linux's F_GETFL reports a pipe's"
        );
    }

    // @behavior RT-276
    #[test]
    fn a_descriptor_reports_the_kind_its_file_is() {
        let mut wasi = standard_streams();
        let fd = wasi
            .push_file(open_held(
                Holds(FileType::Chrdev, || Box::new(RefusesClose)),
                &OpenHow::default(),
            ))
            .expect("a descriptor to ask about");
        assert_eq!(
            fdstat_get(&wasi, fd)
                .unwrap_or_else(|_| panic!("the device must report"))
                .fs_filetype,
            types::Filetype::CharacterDevice,
            "fd_fdstat_get on a character device opened for its path alone must report a \
             character device, as fd_filestat_get does"
        );
    }

    // wasi-testsuite's dir_fd_op_failures names these answers and writes that
    // they part from POSIX, where a directory seeks.
    // @behavior RT-184
    #[test]
    fn a_directory_refuses_a_call_about_its_position() {
        let mount = Mount::new(
            "/",
            Filesystem::new(HOLDS_REFUSES_CLOSE).expect("the instance must stand"),
            Access::Read,
        )
        .expect("/ is a guest path");
        let mut wasi = wasi_of(vec![mount], None);
        assert_eq!(
            (
                errno(tell(&mut wasi, 3)),
                errno(seek(&mut wasi, 3, 0, Whence::Set)),
            ),
            (Some(Errno::Badf), Some(Errno::Badf)),
            "fd_tell and fd_seek on a directory through preview1 must answer EBADF, as \
             wasi-testsuite requires"
        );
    }

    // @behavior RT-392
    #[test]
    fn a_descriptor_reports_how_far_it_was_opened_to_sync() {
        let tmpfs: kobako_runtime::filesystem::Tmpfs = [("f", "x")].into_iter().collect();
        let mount = Mount::new(
            "/",
            Filesystem::new(tmpfs).expect("the instance must stand"),
            Access::ReadWrite,
        )
        .expect("/ is a guest path");
        let mut wasi = wasi_of(vec![mount], None);
        let mut bytes = b"f".to_vec();
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mem = GuestMemory::new(&mut memory, 64);
        let mut reported = |fdflags| {
            let call = PathOpen {
                dirflags: types::Lookupflags::empty(),
                oflags: types::Oflags::empty(),
                rights_base: Rights::FD_WRITE,
                fdflags,
            };
            let fd = path_open(&mut wasi, &mem, 3, GuestPtr::new((0, 1)), &call)
                .unwrap_or_else(|_| panic!("the file must open"));
            let Ok(stat) = fdstat_get(&wasi, fd.into()) else {
                panic!("the descriptor must report itself");
            };
            stat.fs_flags & (Fdflags::DSYNC | Fdflags::SYNC | Fdflags::RSYNC)
        };
        let every = Fdflags::DSYNC | Fdflags::SYNC | Fdflags::RSYNC;
        assert_eq!(
            [
                reported(Fdflags::DSYNC),
                reported(Fdflags::SYNC),
                reported(Fdflags::RSYNC)
            ],
            [Fdflags::DSYNC, every, every],
            "fd_fdstat_get must report DSYNC alone for a file path_open opened O_DSYNC, and DSYNC, \
             SYNC, and RSYNC for one opened O_SYNC or O_RSYNC, as Linux's O_RSYNC is O_SYNC"
        );
    }

    /// Allows every path, counting each it is asked about.
    #[derive(Default)]
    struct CountsAsks(std::sync::atomic::AtomicUsize);

    impl kobako_runtime::policy::Policy<kobako_runtime::mount::MountRequest<'_>> for CountsAsks {
        fn allows(&self, _request: &kobako_runtime::mount::MountRequest<'_>) -> bool {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            true
        }
    }

    // The guard sits in the Driver rather than the VFS, so only this call shows
    // that setting a descriptor's times asks it.
    // @behavior RT-201
    #[test]
    fn setting_a_descriptors_times_asks_whether_it_still_stands() {
        use std::sync::atomic::Ordering;
        let policy = Arc::new(CountsAsks::default());
        let tmpfs: kobako_runtime::filesystem::Tmpfs = [("f", "x")].into_iter().collect();
        let mount = Mount::new(
            "/",
            Filesystem::new(tmpfs).expect("the instance must stand"),
            Access::ReadWrite,
        )
        .expect("/ is a guest path")
        .with_policy(policy.clone());
        let root = Path::root(mount.mnt());
        let mut wasi = wasi_of(vec![mount], None);
        let cred = wasi.cred().clone();
        let mut read = OpenHow::default();
        read.read = true;
        let opened = vfs::do_file_open(&cred, &root, "f", &flags_of(&read))
            .unwrap_or_else(|_| panic!("the file must open"));
        let fd = wasi
            .push_file(opened)
            .unwrap_or_else(|| panic!("the table must have room"));
        vfs::filename_unlinkat(&cred, &root, "f").unwrap_or_else(|_| panic!("the name must go"));
        policy.0.store(0, Ordering::SeqCst);
        assert_eq!(
            (
                errno(set_times(&wasi, fd, Fstflags::ATIM_NOW)),
                policy.0.load(Ordering::SeqCst)
            ),
            (Some(Errno::Noent), 0),
            "fd_filestat_set_times through a descriptor of a file whose name is gone, beneath a \
             Policy, must answer ENOENT without asking the Policy about the path it stood at"
        );
    }

    // @behavior RT-186 RT-187
    #[test]
    fn setting_a_descriptors_times_answers_as_a_paths_do() {
        let mount = Mount::new(
            "/",
            Filesystem::new(HOLDS_REFUSES_CLOSE).expect("the instance must stand"),
            Access::Read,
        )
        .expect("/ is a guest path");
        let wasi = wasi_of(vec![mount], None);
        assert_eq!(
            (
                errno(set_times(&wasi, 3, Fstflags::MTIM)),
                errno(set_times(&wasi, 3, Fstflags::empty())),
                errno(set_times(&wasi, 3, Fstflags::MTIM | Fstflags::MTIM_NOW)),
            ),
            (Some(Errno::Rofs), None, Some(Errno::Inval)),
            "fd_filestat_set_times beneath a read-only Mount through preview1 must answer EROFS, \
             a call asking no time must succeed, and one asking a time and now EINVAL"
        );
    }

    // @behavior RT-185
    #[test]
    fn a_path_call_starting_from_a_file_is_not_a_directory() {
        let mut wasi = standard_streams();
        let fd = wasi
            .push_file(open_file())
            .expect("a descriptor to start from");
        let mut bytes = *b"a";
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mem = GuestMemory::new(&mut memory, 1);
        assert_eq!(
            errno(create_directory(&wasi, &mem, fd, GuestPtr::new((0, 1)))),
            Some(Errno::Notdir),
            "path_create_directory starting from a file through preview1 must answer ENOTDIR, as \
             Linux refuses a walk starting there"
        );
    }

    // Linux reads the flags and the path before it looks at where a walk starts,
    // so a Driver checking the start first would hide each of these.
    // @behavior RT-225 RT-230 RT-231 RT-232
    #[test]
    fn a_call_no_walk_can_take_answers_before_where_it_starts() {
        let mut wasi = standard_streams();
        let fd = wasi
            .push_file(open_file())
            .expect("a descriptor to start from");
        let mut bytes = vec![b'a'; PATH_MAX];
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mem = GuestMemory::new(&mut memory, 2 * PATH_MAX);
        let call = PathOpen {
            dirflags: types::Lookupflags::empty(),
            oflags: types::Oflags::CREAT | types::Oflags::DIRECTORY,
            rights_base: Rights::FD_READ,
            fdflags: Fdflags::empty(),
        };
        let path = |len: usize| GuestPtr::new((0, u32::try_from(len).expect("a guest length")));
        assert_eq!(
            (
                errno(path_open(&mut wasi, &mem, fd, path(1), &call)),
                errno(create_directory(&wasi, &mem, fd, path(0))),
                errno(create_directory(&wasi, &mem, fd, path(PATH_MAX))),
                errno(utimensat(0, 0, Fstflags::empty(), |times| path_set_times(
                    &wasi,
                    &mem,
                    fd,
                    types::Lookupflags::empty(),
                    path(1),
                    times
                ))),
            ),
            (
                Some(Errno::Inval),
                Some(Errno::Noent),
                Some(Errno::Nametoolong),
                None
            ),
            "path_open with O_CREAT and O_DIRECTORY, and path_create_directory of an empty and of \
             an overlong path, starting from a file through preview1 must answer EINVAL, ENOENT, \
             and ENAMETOOLONG, and path_filestat_set_times setting no time must succeed"
        );
    }

    // Linux reads the flags and the name before `path_init` takes the
    // descriptor, so a number naming nothing answers only once both are fine.
    // @behavior RT-257 RT-258
    #[test]
    fn a_call_no_walk_can_take_answers_before_the_descriptor_it_names() {
        let mut wasi = standard_streams();
        let mut bytes = vec![b'a'; PATH_MAX];
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mem = GuestMemory::new(&mut memory, 2 * PATH_MAX);
        let call = |oflags| PathOpen {
            dirflags: types::Lookupflags::empty(),
            oflags,
            rights_base: Rights::FD_READ,
            fdflags: Fdflags::empty(),
        };
        let path = |len: usize| GuestPtr::new((0, u32::try_from(len).expect("a guest length")));
        let unopened = 99;
        let create_dir = call(types::Oflags::CREAT | types::Oflags::DIRECTORY);
        assert_eq!(
            (
                errno(path_open(&mut wasi, &mem, unopened, path(1), &create_dir)),
                errno(create_directory(&wasi, &mem, unopened, path(0))),
                errno(create_directory(&wasi, &mem, unopened, path(PATH_MAX))),
                errno(create_directory(&wasi, &mem, unopened, path(1))),
            ),
            (
                Some(Errno::Inval),
                Some(Errno::Noent),
                Some(Errno::Nametoolong),
                Some(Errno::Badf)
            ),
            "path_open with O_CREAT and O_DIRECTORY, and path_create_directory of an empty and of \
             an overlong path, from a descriptor number naming nothing through preview1 must \
             answer EINVAL, ENOENT, and ENAMETOOLONG, and a path a walk can take EBADF"
        );
    }

    // Standard output is a pipe's end, so a walk from it answers ENOTDIR; the
    // second path is wrong too, so only the order picks which answers.
    // @behavior RT-286
    #[test]
    fn a_call_naming_two_paths_answers_for_its_first_before_its_second() {
        let wasi = standard_streams();
        let mut bytes = vec![b'a'; PATH_MAX];
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mem = GuestMemory::new(&mut memory, 2 * PATH_MAX);
        let path = |len: usize| GuestPtr::new((0, u32::try_from(len).expect("a guest length")));
        let (stdout, unopened) = (1, 99);
        assert_eq!(
            (
                errno(rename(
                    &wasi,
                    &mem,
                    (stdout, path(1)),
                    (stdout, path(PATH_MAX))
                )),
                errno(rename(&wasi, &mem, (stdout, path(1)), (unopened, path(1)))),
            ),
            (Some(Errno::Notdir), Some(Errno::Notdir)),
            "path_rename from standard output to a path past PATH_MAX, or to a descriptor \
             number naming nothing, through preview1 must answer ENOTDIR for the first path"
        );
    }

    // @behavior RT-287
    #[test]
    fn an_absolute_path_answers_before_the_descriptor_it_names() {
        let wasi = standard_streams();
        let mut bytes = b"/a".to_vec();
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mem = GuestMemory::new(&mut memory, 16);
        assert_eq!(
            errno(create_directory(&wasi, &mem, 99, GuestPtr::new((0, 2)))),
            Some(Errno::Notcapable),
            "path_create_directory of an absolute path from a descriptor number naming nothing \
             through preview1 must answer ENOTCAPABLE, as path_init looks at no descriptor"
        );
    }

    // @behavior RT-277
    #[test]
    fn a_readlink_into_no_room_is_invalid() {
        let wasi = standard_streams();
        let mut bytes = vec![0u8; 8];
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mut mem = GuestMemory::new(&mut memory, 16);
        assert_eq!(
            errno(readlink(
                &wasi,
                &mut mem,
                99,
                GuestPtr::new((0, 0)),
                GuestPtr::new(0),
                0
            )),
            Some(Errno::Inval),
            "path_readlink into a buffer of no bytes, of an empty path from a descriptor number \
             naming nothing, through preview1 must answer EINVAL, as do_readlinkat refuses the \
             size first"
        );
    }

    // Linux's `do_readlinkat` takes its name with `LOOKUP_EMPTY`, so an empty
    // path names the descriptor itself: one naming nothing answers as
    // `path_init` does, and a file, which is no link, as not found. The file
    // also shows the start need not be a directory.
    // @behavior RT-289
    #[test]
    fn a_readlink_of_an_empty_path_answers_for_its_descriptor() {
        let mut wasi = standard_streams();
        let fd = wasi
            .push_file(open_file())
            .expect("a descriptor to start from");
        let mut bytes = vec![0u8; 8];
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mut mem = GuestMemory::new(&mut memory, 16);
        let mut empty_from = |start| {
            errno(readlink(
                &wasi,
                &mut mem,
                start,
                GuestPtr::new((0, 0)),
                GuestPtr::new(0),
                8,
            ))
        };
        assert_eq!(
            (empty_from(99), empty_from(fd)),
            (Some(Errno::Badf), Some(Errno::Noent)),
            "path_readlink of an empty path through preview1 must answer EBADF from a descriptor \
             number naming nothing and ENOENT from a file, as do_readlinkat reads the descriptor \
             itself"
        );
    }

    // Linux's `utimensat` answers a call asking no time before it takes the
    // name or the descriptor, so a number naming nothing never shows.
    // @behavior RT-271
    #[test]
    fn a_call_asking_no_time_succeeds_whatever_descriptor_it_names() {
        let wasi = standard_streams();
        let mut bytes = *b"a";
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mem = GuestMemory::new(&mut memory, 1);
        let unopened = 99;
        assert_eq!(
            (
                errno(set_times(&wasi, unopened, Fstflags::empty())),
                errno(utimensat(0, 0, Fstflags::empty(), |times| path_set_times(
                    &wasi,
                    &mem,
                    unopened,
                    types::Lookupflags::empty(),
                    GuestPtr::new((0, 1)),
                    times
                ))),
            ),
            (None, None),
            "fd_filestat_set_times and path_filestat_set_times asking no time through preview1 \
             must succeed from a descriptor number naming nothing"
        );
    }

    // Linux's `do_sys_openat2` reads the flags before `FD_ADD` reserves a
    // descriptor, and the name before the walk looks at where it starts.
    // @behavior RT-259
    #[test]
    fn a_full_table_answers_after_the_flags_and_before_the_start() {
        let mut wasi = wasi_of(Vec::new(), Some(3));
        let mut bytes = *b"a";
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mem = GuestMemory::new(&mut memory, 1);
        let call = |oflags| PathOpen {
            dirflags: types::Lookupflags::empty(),
            oflags,
            rights_base: Rights::FD_READ,
            fdflags: Fdflags::empty(),
        };
        let unopened = 99;
        let path = GuestPtr::new((0, 1));
        assert_eq!(
            (
                errno(path_open(
                    &mut wasi,
                    &mem,
                    unopened,
                    path,
                    &call(types::Oflags::CREAT | types::Oflags::DIRECTORY)
                )),
                errno(path_open(
                    &mut wasi,
                    &mem,
                    unopened,
                    path,
                    &call(types::Oflags::empty())
                )),
            ),
            (Some(Errno::Inval), Some(Errno::Mfile)),
            "path_open with no descriptor left through preview1 must answer EINVAL for O_CREAT \
             with O_DIRECTORY, and EMFILE from a descriptor number naming nothing"
        );
    }

    /// A directory listing `ok` and then `bad`, whatever `bad` is.
    struct ListsNames(&'static str);

    impl kobako_runtime::filesystem::FileSystemType for ListsNames {
        fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), kobako_runtime::Errno> {
            sb.d_make_root(kobako_runtime::vfs::Inode::new(
                &kobako_runtime::Kstat::new(kobako_runtime::FileType::Dir, 0),
                self,
            ));
            Ok(())
        }
    }

    impl InodeOperations for ListsNames {
        fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, kobako_runtime::Errno> {
            Ok(Kstat::new(FileType::Dir, 0))
        }

        fn open(
            &self,
            _dentry: &Dentry,
            _options: &OpenHow,
        ) -> Result<Box<dyn FileOperations>, kobako_runtime::Errno> {
            Ok(Box::new(Self(self.0)))
        }
    }

    impl FileOperations for ListsNames {
        fn has_iterate_shared(&self) -> bool {
            true
        }

        fn iterate_shared(
            &mut self,
            dentry: &Dentry,
            ctx: &mut vfs::DirContext<'_>,
        ) -> Result<(), kobako_runtime::Errno> {
            let entries = vec![
                vfs::DirEntry::new("ok", FileType::RegFile),
                vfs::DirEntry::new(self.0, FileType::RegFile),
            ];
            kobako_runtime::filesystem::Rdir::default().iterate_shared(dentry, ctx, || Ok(entries))
        }
    }

    /// Each whole `dirent` in `bytes`, as its name and its `d_next`.
    fn dirents(bytes: &[u8]) -> Vec<(String, u64)> {
        let header = types::Dirent::guest_size() as usize;
        let mut seen = Vec::new();
        let mut at = 0;
        while at + header <= bytes.len() {
            let field = |from: usize, len: usize| &bytes[at + from..at + from + len];
            let d_next = u64::from_le_bytes(field(0, 8).try_into().expect("eight bytes"));
            let namlen = u32::from_le_bytes(field(16, 4).try_into().expect("four bytes")) as usize;
            if at + header + namlen > bytes.len() {
                break;
            }
            let name = String::from_utf8_lossy(field(header, namlen)).into_owned();
            seen.push((name, d_next));
            at += header + namlen;
        }
        seen
    }

    // The first buffer holds `.` and `..` exactly, so `..` learns where the
    // listing goes on only from the entry refused after it, as `filldir64`
    // writes `prev->d_off`, and the last entry of the second from where the
    // listing stopped, as `getdents64` sets it from `f_pos`.
    // @behavior RT-182
    #[test]
    fn each_listed_entry_names_where_the_listing_goes_on() {
        let mount = Mount::new(
            "/",
            Filesystem::new(ListsNames("bb")).expect("the instance must stand"),
            Access::Read,
        )
        .expect("/ is a guest path");
        let mut wasi = wasi_of(vec![mount], None);
        let header = types::Dirent::guest_size();
        let dots = 2 * header + 3;
        let mut bytes = vec![0u8; 256];
        let used = {
            let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
            let mut mem = GuestMemory::new(&mut memory, 256);
            let first = readdir(&mut wasi, &mut mem, 3, GuestPtr::new(0), dots, 0);
            let rest = readdir(&mut wasi, &mut mem, 3, GuestPtr::new(128), 128, 2);
            (first.ok(), rest.ok())
        };
        let entry = |name: &str, d_next| (name.to_string(), d_next);
        assert_eq!(
            (
                used,
                dirents(&bytes[..dots as usize]),
                dirents(&bytes[128..128 + 2 * (header as usize + 2)])
            ),
            (
                (Some(dots), Some(2 * (header + 2))),
                vec![entry(".", 1), entry("..", 2)],
                vec![entry("ok", 3), entry("bb", 4)],
            ),
            "fd_readdir through preview1 must give each whole entry the cookie a listing goes on \
             from past it, the one filling the buffer included, and the last the position the \
             listing stopped at"
        );
    }

    // A built-in Filesystem cannot hold such a name, so only one that hands it
    // over shows the listing refuses it. A plain name comes before it, and the
    // call still answers the error.
    // @behavior RT-212
    #[test]
    fn a_listing_refuses_a_name_no_directory_can_hold() {
        let listed = |bad: &'static str| {
            let mount = Mount::new(
                "/",
                Filesystem::new(ListsNames(bad)).expect("the instance must stand"),
                Access::Read,
            )
            .expect("/ is a guest path");
            let mut wasi = wasi_of(vec![mount], None);
            let mut bytes = vec![0u8; 256];
            let answered = {
                let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
                let mut mem = GuestMemory::new(&mut memory, 256);
                errno(readdir(&mut wasi, &mut mem, 3, GuestPtr::new(0), 256, 0))
            };
            let handed_over = bytes.windows(bad.len().max(1)).any(|w| w == bad.as_bytes());
            (answered, handed_over && !bad.is_empty())
        };
        assert_eq!(
            (listed("../escape"), listed("")),
            ((Some(Errno::Io), false), (Some(Errno::Io), false)),
            "fd_readdir through preview1 of a Filesystem listing `ok` and then a name with a `/` or \
             an empty one must answer EIO, handing over no such name"
        );
    }

    /// A directory that would make any link it is asked to.
    struct MakesLinks;

    impl kobako_runtime::filesystem::FileSystemType for MakesLinks {
        fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), kobako_runtime::Errno> {
            sb.d_make_root(kobako_runtime::vfs::Inode::new(
                &kobako_runtime::Kstat::new(kobako_runtime::FileType::Dir, 0),
                self,
            ));
            Ok(())
        }
    }

    impl InodeOperations for MakesLinks {
        fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, kobako_runtime::Errno> {
            Ok(Kstat::new(FileType::Dir, 0))
        }

        fn lookup(&self, _dentry: &Dentry) -> Result<Lookup, kobako_runtime::Errno> {
            Ok(Lookup::Absent)
        }

        fn symlink(&self, _dentry: &Dentry, _target: &str) -> Result<(), kobako_runtime::Errno> {
            Ok(())
        }
    }

    // No built-in Filesystem makes a link, so only one that would shows the
    // call stopped here.
    // @behavior RT-202
    #[test]
    fn a_link_to_an_absolute_path_is_not_made() {
        let mount = Mount::new(
            "/",
            Filesystem::new(MakesLinks).expect("the instance must stand"),
            Access::ReadWrite,
        )
        .expect("/ is a guest path");
        let wasi = wasi_of(vec![mount], None);
        let mut bytes = *b"/trelative";
        let mut memory = wiggle::GuestMemory::Unshared(&mut bytes);
        let mem = GuestMemory::new(&mut memory, 64);
        let (absolute, relative, name) = (
            GuestPtr::new((0, 2)),
            GuestPtr::new((1, 1)),
            GuestPtr::new((2, 8)),
        );
        assert_eq!(
            (
                errno(symlink(&wasi, &mem, absolute, 3, name)),
                errno(symlink(&wasi, &mem, relative, 3, name)),
            ),
            (Some(Errno::Perm), None),
            "path_symlink through preview1 to an absolute target must answer EPERM, as \
             wasi-testsuite requires, and to a relative one must reach the Filesystem"
        );
    }

    // The replaced file refuses its close, so only a renumber that moves the
    // source before closing, and ignores that answer, succeeds.
    // @behavior RT-114
    #[test]
    fn renumbering_onto_an_open_file_replaces_it_whatever_its_close_answers() {
        let mut wasi = standard_streams();
        let from = wasi.push_file(open_file()).expect("a descriptor to move");
        let to = wasi
            .push_file(open_file())
            .expect("a descriptor to move onto");
        assert_eq!(
            (
                errno(renumber(&mut wasi, from, to)),
                wasi.descriptors().get(from).is_none(),
                wasi.descriptors().get(to).is_some()
            ),
            (None, true, true),
            "fd_renumber through preview1 onto a file whose Filesystem refuses the close must \
             succeed, the source now standing at the target and its own number free, as Linux's \
             do_dup2 ignores filp_close of the file it replaced"
        );
    }

    // @behavior RT-309
    #[test]
    fn renumbering_onto_a_number_not_open_answers_ebadf_and_keeps_the_source() {
        let mut wasi = standard_streams();
        let from = wasi.push_file(open_file()).expect("a descriptor to move");
        let to = from + 1;
        assert_eq!(
            (
                errno(renumber(&mut wasi, from, to)),
                wasi.descriptors().get(from).is_some(),
                wasi.descriptors().get(to).is_none()
            ),
            (Some(Errno::Badf), true, true),
            "fd_renumber through preview1 onto a number nothing stands at must answer EBADF and \
             leave the source at its own number, as wasmtime-wasi replaces only an open one"
        );
    }
}
