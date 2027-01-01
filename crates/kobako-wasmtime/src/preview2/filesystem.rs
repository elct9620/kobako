//! The `wasi:filesystem` host, and what it judges once a call walks from a
//! descriptor. A descriptor
//! is a shared Open File, so a stream over it keeps the file open as a
//! reference to one `struct file` does. A call on an open file asks the Open
//! File itself. Setting its times is the exception: Linux's `do_utimes_fd`
//! makes it through the file's path, so the guard judges that path first.

use std::collections::VecDeque;
use std::ops::Deref;
use std::ptr;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kobako_runtime::Errno;
use kobako_runtime::filesystem::{FileType, Iattr, Kstat, SetTime};
use kobako_runtime::security::WalkGuard;
use kobako_runtime::vfs::{self, DirContext, DirEmit, File, Identity, OpenHow, Whence};

use wasmtime::component::Resource;

use super::MAX_READ_SIZE_ALLOC;
use super::bindings::wasi::clocks::wall_clock::Datetime;
use super::bindings::wasi::filesystem::preopens;
use super::bindings::wasi::filesystem::types::{
    self, Advice, Descriptor, DescriptorFlags, DescriptorStat, DescriptorType, DirectoryEntry,
    ErrorCode, Filesize, MetadataHashValue, NewTimestamp, OpenFlags, PathFlags,
};
use super::error::FsError;
use super::io::{self, InputStream, OutputStream, SharedFile, Stream, StreamPosition, lock};
use crate::invocation::Invocation;

/// How many times a call is made before a guest is answered EAGAIN, as cap-std
/// makes `openat2` four times: any move on a Filesystem answers a `..` walking
/// it so, and nothing bounds how often one lands.
const MAX_ATTEMPTS: usize = 4;

/// What `call` answers once no move landed during its walk, made again at most
/// `MAX_ATTEMPTS` times in all, as cap-std retries `openat2` on EAGAIN.
pub(crate) fn retry_eagain<T>(mut call: impl FnMut() -> Result<T, Errno>) -> Result<T, Errno> {
    let mut answer = call();
    for _ in 1..MAX_ATTEMPTS {
        if !matches!(answer, Err(Errno::WouldBlock)) {
            break;
        }
        answer = call();
    }
    answer
}

/// Where the descriptor `file` finds stands, for a path to be walked from,
/// once `guard` answered for a directory there. The descriptor is found when
/// the VFS has taken the name, as Linux's `path_init` takes it. What is no
/// directory the walk itself refuses, and a move the guard meets is one a
/// walk meets, so `retry_eagain` makes the call again.
pub(crate) fn start_at<'a, F: Deref<Target = File>>(
    guard: &'a WalkGuard,
    file: impl Fn() -> Result<F, Errno> + 'a,
) -> impl vfs::Start + 'a {
    move || {
        let file = file()?;
        if file.is_directory() {
            guard.check(file.path())?;
        }
        Ok(file.path().clone())
    }
}

/// The entries of a directory as `read-directory` found them, `.` and `..`
/// left out, as `filesystem.wit` omits them.
pub struct DirectoryEntryStream {
    dir: Weak<Mutex<File>>,
    entries: VecDeque<(DirectoryEntry, Option<Identity>)>,
}

/// The entry a listing handed last, with the identity it was listed under.
/// `directory-entry` carries no inode number, where `getdents64` hands `d_ino`
/// beside the name, so wasi-libc asks `metadata-hash-at` of each name as it
/// reads it. Answered from here, a name gone meanwhile fails no listing.
pub(crate) struct ListedEntry {
    /// Weak, so the directory still closes with its last handle.
    dir: Weak<Mutex<File>>,
    name: String,
    identity: Option<Identity>,
}

impl ListedEntry {
    /// Whether this is what `path` names in the directory `dir`.
    fn is_at(&self, dir: &SharedFile, path: &str) -> bool {
        self.name == path && ptr::eq(self.dir.as_ptr(), Arc::as_ptr(dir))
    }
}

/// Where a walk from a descriptor starts, judged anew each time it is made.
type StartAt<'a> = &'a dyn Fn() -> Result<vfs::Path, Errno>;

impl Invocation {
    /// Make `call` once more each time a signal that is not fatal ended it,
    /// ending the run where the host gave the invocation up as it returns, as
    /// Linux restarts a syscall a signal interrupted.
    fn syscall<T>(
        &mut self,
        mut call: impl FnMut(&mut Self) -> Result<T, FsError>,
    ) -> Result<T, FsError> {
        loop {
            let answer = call(self);
            if let Some(trap) = self.syscall_exit_to_user_mode() {
                return Err(trap.into());
            }
            match answer {
                Err(err) if err.is_restart() => {}
                answer => return answer,
            }
        }
    }

    /// The Open File `this` stands for.
    fn descriptor(&self, this: &Resource<Descriptor>) -> wasmtime::Result<SharedFile> {
        Ok(self.wasi().table().get(this)?.clone())
    }

    /// What `call` answers for a walk starting at `this`, made again while a
    /// move lands during it, as the shared judgment has every walk. It gives up
    /// the entry a listing handed last, which the walk may remove or rename.
    fn walk<T>(
        &mut self,
        this: &Resource<Descriptor>,
        call: impl Fn(&Invocation, StartAt<'_>) -> Result<T, Errno>,
    ) -> Result<T, FsError> {
        self.wasi_mut().take_last_entry();
        let file = self.descriptor(this)?;
        self.syscall(|host| {
            let start = start_at(host.wasi().walk_guard(), || Ok(lock(&file)));
            Ok(retry_eagain(|| {
                call(host, &|| vfs::Start::path_init(&start))
            })?)
        })
    }

    /// What `call` answers of the Open File `this` stands for.
    fn on_file<T>(
        &mut self,
        this: &Resource<Descriptor>,
        mut call: impl FnMut(&Invocation, &mut File) -> Result<T, Errno>,
    ) -> Result<T, FsError> {
        let file = self.descriptor(this)?;
        self.syscall(|host| Ok(call(host, &mut lock(&file))?))
    }

    /// `stat` as the guest sees it, through the Cred its calls are made for.
    fn to_descriptor_stat(&self, stat: Kstat) -> Result<DescriptorStat, Errno> {
        let stat = vfs::cp_new_stat(self.wasi().cred(), stat)?;
        Ok(DescriptorStat {
            type_: to_descriptor_type(stat.file_type),
            link_count: stat.nlink,
            size: stat.size,
            data_access_timestamp: stat.atime.map(to_datetime),
            data_modification_timestamp: stat.mtime.map(to_datetime),
            status_change_timestamp: stat.ctime.map(to_datetime),
        })
    }

    /// The hash `metadata-hash` answers for `stat`: the inode number the guest
    /// sees in its lower half, which wasi-libc reads as `st_ino`, and the
    /// device number in its upper. The inode number already tells every
    /// entry apart, device included, so it stands as `stat` reports it.
    fn to_metadata_hash(&self, stat: Kstat) -> Result<MetadataHashValue, Errno> {
        let stat = vfs::cp_new_stat(self.wasi().cred(), stat)?;
        Ok(MetadataHashValue {
            lower: stat.ino,
            upper: stat.dev,
        })
    }
}

/// The kind `filesystem.wit` names for `file_type`.
fn to_descriptor_type(file_type: FileType) -> DescriptorType {
    match file_type {
        FileType::RegFile => DescriptorType::RegularFile,
        FileType::Dir => DescriptorType::Directory,
        FileType::Symlink => DescriptorType::SymbolicLink,
        FileType::Fifo => DescriptorType::Fifo,
        FileType::Sock => DescriptorType::Socket,
        FileType::Blkdev => DescriptorType::BlockDevice,
        FileType::Chrdev => DescriptorType::CharacterDevice,
        _ => DescriptorType::Unknown,
    }
}

/// `time` as a WASI `datetime`, one before the Unix epoch at the epoch.
fn to_datetime(time: SystemTime) -> Datetime {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    Datetime {
        seconds: since.as_secs(),
        nanoseconds: since.subsec_nanos(),
    }
}

/// The times a `set-times` asks to set, `None` where it asks none, which
/// Linux's `utimensat` answers before it looks at the name or the
/// descriptor. A time past what the host's clock holds is invalid, as a
/// `timespec` past its range is.
fn to_iattr(atime: NewTimestamp, mtime: NewTimestamp) -> Result<Option<Iattr<'static>>, Errno> {
    let time = |new| match new {
        NewTimestamp::NoChange => Ok(None),
        NewTimestamp::Now => Ok(Some(SetTime::Now)),
        NewTimestamp::Timestamp(at) => Duration::from_secs(at.seconds)
            .checked_add(Duration::from_nanos(at.nanoseconds.into()))
            .and_then(|since| UNIX_EPOCH.checked_add(since))
            .map(|at| Some(SetTime::At(at)))
            .ok_or(Errno::InvalidInput),
    };
    let (atime, mtime) = (time(atime)?, time(mtime)?);
    Ok((atime.is_some() || mtime.is_some()).then(|| Iattr::for_times(atime, mtime)))
}

/// How an `open-at` asks to open, as Linux's `openat2` takes a `struct
/// open_how`: neither reading nor writing asked opens to read, as `O_RDONLY`
/// is, and each sync flag asks its own `O_` flag.
fn to_open_how(path_flags: PathFlags, open_flags: OpenFlags, flags: DescriptorFlags) -> OpenHow {
    let mut how = OpenHow::default();
    how.write = flags.contains(DescriptorFlags::WRITE);
    how.read = flags.contains(DescriptorFlags::READ) || !how.write;
    how.create = open_flags.contains(OpenFlags::CREATE);
    how.exclusive = open_flags.contains(OpenFlags::EXCLUSIVE);
    how.truncate = open_flags.contains(OpenFlags::TRUNCATE);
    how.directory = open_flags.contains(OpenFlags::DIRECTORY);
    how.follow = path_flags.contains(PathFlags::SYMLINK_FOLLOW);
    how.dsync = flags.contains(DescriptorFlags::DATA_INTEGRITY_SYNC);
    how.sync = flags.contains(DescriptorFlags::FILE_INTEGRITY_SYNC)
        || flags.contains(DescriptorFlags::REQUESTED_WRITE_SYNC);
    how
}

/// The entries of `dir` from its start, `.` and `..` left out, as
/// `read-directory` starts a listing anew each time; a directory already at
/// its start needs no seek, as `getdents` asks none.
fn list(dir: &mut File) -> Result<VecDeque<(DirectoryEntry, Option<Identity>)>, Errno> {
    if dir.pos() != 0 {
        dir.llseek(0, Whence::Set)?;
    }
    let mut entries = VecDeque::new();
    let mut error = None;
    let mut actor = |emit: &DirEmit<'_>| {
        if let Err(err) = vfs::verify_dirent_name(emit.name) {
            error = Some(err);
            return false;
        }
        if emit.name != "." && emit.name != ".." {
            let entry = DirectoryEntry {
                type_: to_descriptor_type(emit.file_type),
                name: emit.name.to_string(),
            };
            entries.push_back((entry, emit.identity));
        }
        true
    };
    dir.iterate_dir(&mut DirContext::new(0, &mut actor))?;
    match error {
        Some(err) => Err(err),
        None => Ok(entries),
    }
}

/// The code a file's failure maps to, by the POSIX name `filesystem.wit`
/// gives each code; a walk out of the Mount is not permitted, as cap-std
/// refuses one. A name no code stands for, as EMFILE, answers `io`, as
/// wasmtime-wasi answers an error it has no code for.
impl From<&Errno> for ErrorCode {
    fn from(err: &Errno) -> Self {
        match err {
            Errno::PermissionDenied => Self::Access,
            Errno::WouldBlock => Self::WouldBlock,
            Errno::AlreadyInProgress => Self::Already,
            Errno::BadDescriptor => Self::BadDescriptor,
            Errno::ResourceBusy => Self::Busy,
            Errno::Deadlock => Self::Deadlock,
            Errno::QuotaExceeded => Self::Quota,
            Errno::AlreadyExists => Self::Exist,
            Errno::FileTooLarge => Self::FileTooLarge,
            Errno::IllegalSequence => Self::IllegalByteSequence,
            Errno::InProgress => Self::InProgress,
            Errno::Interrupted => Self::Interrupted,
            Errno::InvalidInput => Self::Invalid,
            Errno::IsADirectory => Self::IsDirectory,
            Errno::FilesystemLoop => Self::Loop,
            Errno::TooManyLinks => Self::TooManyLinks,
            Errno::MessageTooLong => Self::MessageSize,
            Errno::InvalidFilename => Self::NameTooLong,
            Errno::NoSuchDevice => Self::NoDevice,
            Errno::NoSuchDeviceOrAddress => Self::NoSuchDevice,
            Errno::NotFound => Self::NoEntry,
            Errno::OutOfMemory => Self::InsufficientMemory,
            Errno::StorageFull => Self::InsufficientSpace,
            Errno::NotADirectory => Self::NotDirectory,
            Errno::DirectoryNotEmpty => Self::NotEmpty,
            Errno::Unsupported => Self::Unsupported,
            Errno::ValueTooLarge => Self::Overflow,
            Errno::NotPermitted | Errno::Escape => Self::NotPermitted,
            Errno::BrokenPipe => Self::Pipe,
            Errno::ReadOnlyFilesystem => Self::ReadOnly,
            Errno::NotSeekable => Self::InvalidSeek,
            Errno::ExecutableFileBusy => Self::TextFileBusy,
            Errno::CrossesDevices => Self::CrossDevice,
            _ => Self::Io,
        }
    }
}

/// Each call asks the runtime's VFS, as a Linux syscall does, and a walk goes
/// through the judgments every encoding shares.
impl types::HostDescriptor for Invocation {
    /// A stream reading the file from `offset`, apart from any other
    /// stream's position. A directory has none, refused here as wasmtime-wasi
    /// refuses it rather than by the stream's first read.
    fn read_via_stream(
        &mut self,
        this: Resource<Descriptor>,
        offset: Filesize,
    ) -> Result<Resource<InputStream>, FsError> {
        let file = self.descriptor(&this)?;
        lock(&file).may_pread(offset)?;
        if lock(&file).file_type() == FileType::Dir {
            return Err(Errno::IsADirectory.into());
        }
        let stream = io::InputStream::new(Stream::At(file, StreamPosition::at(offset)));
        Ok(self.table_mut().share(stream, &this)?)
    }

    /// A stream writing the file from `offset`.
    fn write_via_stream(
        &mut self,
        this: Resource<Descriptor>,
        offset: Filesize,
    ) -> Result<Resource<OutputStream>, FsError> {
        let file = self.descriptor(&this)?;
        lock(&file).may_pwrite(offset)?;
        let stream = io::OutputStream::new(Stream::At(file, StreamPosition::at(offset)));
        Ok(self.table_mut().share(stream, &this)?)
    }

    /// A stream writing at the file's end, wherever that is as it writes.
    fn append_via_stream(
        &mut self,
        this: Resource<Descriptor>,
    ) -> Result<Resource<OutputStream>, FsError> {
        let file = self.descriptor(&this)?;
        lock(&file).may_write()?;
        let stream = io::OutputStream::new(Stream::At(file, StreamPosition::at_end()));
        Ok(self.table_mut().share(stream, &this)?)
    }

    fn advise(
        &mut self,
        this: Resource<Descriptor>,
        offset: Filesize,
        length: Filesize,
        _advice: Advice,
    ) -> Result<(), FsError> {
        self.on_file(&this, |_, file| file.fadvise(offset, length))
    }

    /// What the file was opened for, as `fcntl(F_GETFL)` reads back; Linux's
    /// `O_RSYNC` is `O_SYNC`, so a file opened for either reports both.
    fn get_flags(&mut self, this: Resource<Descriptor>) -> Result<DescriptorFlags, FsError> {
        self.on_file(&this, |_, file| {
            let mut flags = DescriptorFlags::empty();
            for (flag, set) in [
                (DescriptorFlags::READ, file.is_readable()),
                (DescriptorFlags::WRITE, file.is_writable()),
                (DescriptorFlags::FILE_INTEGRITY_SYNC, file.is_sync()),
                (DescriptorFlags::REQUESTED_WRITE_SYNC, file.is_sync()),
                (DescriptorFlags::DATA_INTEGRITY_SYNC, file.is_dsync()),
            ] {
                if set {
                    flags |= flag;
                }
            }
            Ok(flags)
        })
    }

    fn get_type(&mut self, this: Resource<Descriptor>) -> Result<DescriptorType, FsError> {
        self.on_file(&this, |_, file| Ok(to_descriptor_type(file.file_type())))
    }

    fn set_size(&mut self, this: Resource<Descriptor>, size: Filesize) -> Result<(), FsError> {
        self.on_file(&this, |_, file| file.truncate(size))
    }

    /// Set the file's times through its path, as Linux's `do_utimes_fd`
    /// does, once the guard answered for where it stands.
    fn set_times(
        &mut self,
        this: Resource<Descriptor>,
        data_access_timestamp: NewTimestamp,
        data_modification_timestamp: NewTimestamp,
    ) -> Result<(), FsError> {
        let Some(times) = to_iattr(data_access_timestamp, data_modification_timestamp)? else {
            return Ok(());
        };
        self.on_file(&this, |host, file| {
            retry_eagain(|| {
                host.wasi().walk_guard().check(file.path())?;
                vfs::do_utimes_fd(host.wasi().cred(), file.path(), &times)
            })
        })
    }

    /// Up to `length` bytes from `offset`, and whether the file ended there,
    /// as wasmtime-wasi reads none as the end.
    fn read(
        &mut self,
        this: Resource<Descriptor>,
        length: Filesize,
        offset: Filesize,
    ) -> Result<(Vec<u8>, bool), FsError> {
        let len =
            usize::try_from(length).map_or(MAX_READ_SIZE_ALLOC, |len| len.min(MAX_READ_SIZE_ALLOC));
        self.on_file(&this, |_, file| {
            let mut buf = vec![0; len];
            let read = file.pread(&mut buf, offset)?;
            buf.truncate(read);
            Ok((buf, read == 0))
        })
    }

    fn write(
        &mut self,
        this: Resource<Descriptor>,
        buffer: Vec<u8>,
        offset: Filesize,
    ) -> Result<Filesize, FsError> {
        self.on_file(&this, |_, file| Ok(file.pwrite(&buffer, offset)? as u64))
    }

    /// The directory's names, read whole. They take a descriptor of their
    /// own, since a guest may ask one descriptor for any number of listings.
    fn read_directory(
        &mut self,
        this: Resource<Descriptor>,
    ) -> Result<Resource<DirectoryEntryStream>, FsError> {
        let fd = self.wasi().table().reserve_file()?;
        let entries = self.on_file(&this, |_, dir| list(dir))?;
        let dir = Arc::downgrade(&self.descriptor(&this)?);
        let stream = DirectoryEntryStream { dir, entries };
        Ok(self.table_mut().install(fd, stream))
    }

    fn sync_data(&mut self, this: Resource<Descriptor>) -> Result<(), FsError> {
        self.on_file(&this, |_, file| file.fsync(true))
    }

    fn sync(&mut self, this: Resource<Descriptor>) -> Result<(), FsError> {
        self.on_file(&this, |_, file| file.fsync(false))
    }

    fn create_directory_at(
        &mut self,
        this: Resource<Descriptor>,
        path: String,
    ) -> Result<(), FsError> {
        self.walk(&this, |host, start| {
            vfs::filename_mkdirat(host.wasi().cred(), &start, &path)
        })
    }

    fn stat(&mut self, this: Resource<Descriptor>) -> Result<DescriptorStat, FsError> {
        self.on_file(&this, |host, file| host.to_descriptor_stat(file.getattr()?))
    }

    fn stat_at(
        &mut self,
        this: Resource<Descriptor>,
        path_flags: PathFlags,
        path: String,
    ) -> Result<DescriptorStat, FsError> {
        let follow = path_flags.contains(PathFlags::SYMLINK_FOLLOW);
        self.walk(&this, |host, start| {
            let stat = vfs::vfs_fstatat(host.wasi().cred(), &start, &path, follow)?;
            host.to_descriptor_stat(stat)
        })
    }

    fn set_times_at(
        &mut self,
        this: Resource<Descriptor>,
        path_flags: PathFlags,
        path: String,
        data_access_timestamp: NewTimestamp,
        data_modification_timestamp: NewTimestamp,
    ) -> Result<(), FsError> {
        let Some(times) = to_iattr(data_access_timestamp, data_modification_timestamp)? else {
            return Ok(());
        };
        let follow = path_flags.contains(PathFlags::SYMLINK_FOLLOW);
        self.walk(&this, |host, start| {
            vfs::do_utimes_path(host.wasi().cred(), &start, &path, follow, &times)
        })
    }

    fn link_at(
        &mut self,
        this: Resource<Descriptor>,
        old_path_flags: PathFlags,
        old_path: String,
        new_descriptor: Resource<Descriptor>,
        new_path: String,
    ) -> Result<(), FsError> {
        let follow = old_path_flags.contains(PathFlags::SYMLINK_FOLLOW);
        let to = self.descriptor(&new_descriptor)?;
        self.walk(&this, |host, from| {
            let to = start_at(host.wasi().walk_guard(), || Ok(lock(&to)));
            vfs::filename_linkat(host.wasi().cred(), &from, &old_path, &to, &new_path, follow)
        })
    }

    fn readlink_at(&mut self, this: Resource<Descriptor>, path: String) -> Result<String, FsError> {
        self.walk(&this, |host, start| {
            vfs::do_readlinkat(host.wasi().cred(), &start, &path)
        })
    }

    /// Make a link at `new_path` pointing at `old_path`. A link to an
    /// absolute path is refused once the start is found, as cap-std refuses
    /// one beneath wasmtime's filesystem host, so no program outside the
    /// guest follows it out of the Mount.
    fn symlink_at(
        &mut self,
        this: Resource<Descriptor>,
        old_path: String,
        new_path: String,
    ) -> Result<(), FsError> {
        self.walk(&this, |host, start| {
            let start = || {
                let start = start()?;
                if old_path.starts_with('/') {
                    Err(Errno::NotPermitted)
                } else {
                    Ok(start)
                }
            };
            vfs::filename_symlinkat(host.wasi().cred(), &old_path, &start, &new_path)
        })
    }

    /// Open what `path` names from `this`. Linux's `do_sys_openat2` builds the
    /// flags, then reserves a descriptor before the walk answers for the name,
    /// so a full table answers whatever the path names.
    fn open_at(
        &mut self,
        this: Resource<Descriptor>,
        path_flags: PathFlags,
        path: String,
        open_flags: OpenFlags,
        flags: DescriptorFlags,
    ) -> Result<Resource<Descriptor>, FsError> {
        let op = vfs::build_open_flags(&to_open_how(path_flags, open_flags, flags))?;
        let fd = self.wasi().table().reserve_file()?;
        let file = self.walk(&this, |host, start| {
            vfs::do_file_open(host.wasi().cred(), &start, &path, &op)
        })?;
        Ok(self.table_mut().install(fd, Arc::new(Mutex::new(file))))
    }

    fn remove_directory_at(
        &mut self,
        this: Resource<Descriptor>,
        path: String,
    ) -> Result<(), FsError> {
        self.walk(&this, |host, start| {
            vfs::filename_rmdir(host.wasi().cred(), &start, &path)
        })
    }

    fn rename_at(
        &mut self,
        this: Resource<Descriptor>,
        old_path: String,
        new_descriptor: Resource<Descriptor>,
        new_path: String,
    ) -> Result<(), FsError> {
        let to = self.descriptor(&new_descriptor)?;
        self.walk(&this, |host, from| {
            let to = start_at(host.wasi().walk_guard(), || Ok(lock(&to)));
            vfs::filename_renameat2(host.wasi().cred(), &from, &old_path, &to, &new_path)
        })
    }

    fn unlink_file_at(&mut self, this: Resource<Descriptor>, path: String) -> Result<(), FsError> {
        self.walk(&this, |host, start| {
            vfs::filename_unlinkat(host.wasi().cred(), &start, &path)
        })
    }

    fn metadata_hash(&mut self, this: Resource<Descriptor>) -> Result<MetadataHashValue, FsError> {
        self.on_file(&this, |host, file| host.to_metadata_hash(file.getattr()?))
    }

    /// Whether both name one file, as Linux tells by the device and inode
    /// `fstat` answers. A descriptor that cannot be stat'ed traps, as
    /// wasmtime-wasi's does, since `is-same-object` has no error to answer.
    fn is_same_object(
        &mut self,
        this: Resource<Descriptor>,
        other: Resource<Descriptor>,
    ) -> wasmtime::Result<bool> {
        let mut identity = |descriptor| match self.metadata_hash(descriptor) {
            Ok(hash) => Ok((hash.lower, hash.upper)),
            Err(FsError::Trap(trap)) => Err(trap),
            Err(FsError::Error(code)) => Err(wasmtime::Error::msg(format!(
                "is-same-object could not stat a descriptor: {code:?}"
            ))),
        };
        Ok(identity(this)? == identity(other)?)
    }

    /// The entry a listing handed last answers from what it was listed under,
    /// once, as `getdents64` hands `d_ino`; anything else is walked to.
    fn metadata_hash_at(
        &mut self,
        this: Resource<Descriptor>,
        path_flags: PathFlags,
        path: String,
    ) -> Result<MetadataHashValue, FsError> {
        let follow = path_flags.contains(PathFlags::SYMLINK_FOLLOW);
        let dir = self.descriptor(&this)?;
        if let Some(entry) = self.wasi_mut().take_last_entry()
            && !follow
            && entry.is_at(&dir, &path)
        {
            return Ok(MetadataHashValue {
                lower: vfs::ino_of(self.wasi().cred(), entry.identity)?,
                upper: 0,
            });
        }
        self.walk(&this, |host, start| {
            let stat = vfs::vfs_fstatat(host.wasi().cred(), &start, &path, follow)?;
            host.to_metadata_hash(stat)
        })
    }

    /// Give the descriptor up; the file closes once no stream holds it, as
    /// the last reference to a `struct file` closes it.
    fn drop(&mut self, handle: Resource<Descriptor>) -> wasmtime::Result<()> {
        let file = self.table_mut().delete(handle)?;
        if let Ok(file) = Arc::try_unwrap(file) {
            let _ = file
                .into_inner()
                .unwrap_or_else(PoisonError::into_inner)
                .close();
        }
        Ok(())
    }
}

impl types::HostDirectoryEntryStream for Invocation {
    fn read_directory_entry(
        &mut self,
        this: Resource<DirectoryEntryStream>,
    ) -> Result<Option<DirectoryEntry>, FsError> {
        let stream = self.table_mut().get_mut(&this)?;
        let Some((entry, identity)) = stream.entries.pop_front() else {
            return Ok(None);
        };
        let last_entry = ListedEntry {
            dir: stream.dir.clone(),
            name: entry.name.clone(),
            identity,
        };
        self.wasi_mut().set_last_entry(last_entry);
        Ok(Some(entry))
    }

    fn drop(&mut self, handle: Resource<DirectoryEntryStream>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl types::Host for Invocation {
    /// The code a stream's failure on a file maps to.
    fn filesystem_error_code(
        &mut self,
        err: Resource<io::Error>,
    ) -> wasmtime::Result<Option<ErrorCode>> {
        Ok(Some((&self.table_mut().get(&err)?.0).into()))
    }

    fn convert_error_code(&mut self, err: FsError) -> wasmtime::Result<ErrorCode> {
        err.downcast()
    }
}

impl preopens::Host for Invocation {
    /// The guest's root as the one preopen, `/`, a new descriptor on it each
    /// time it is asked, as wasmtime-wasi hands out a new one each time. Each
    /// is a view of the root the guest started with, which already counts
    /// toward its open files, as a standard stream's view does.
    fn get_directories(&mut self) -> wasmtime::Result<Vec<(Resource<Descriptor>, String)>> {
        let Some(root) = self.wasi().root() else {
            return Ok(Vec::new());
        };
        Ok(vec![(self.table_mut().push(root)?, "/".to_string())])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `retry_eagain` answers when the first `moves` calls each had a move
    /// land in them, and how many calls it made.
    fn retry_after_moves(moves: usize) -> (Result<(), Errno>, usize) {
        let mut calls = 0;
        let answer = retry_eagain(|| {
            calls += 1;
            if calls <= moves {
                Err(Errno::WouldBlock)
            } else {
                Ok(())
            }
        });
        (answer, calls)
    }

    // A move lands during a walk only between two of its steps, which no guest
    // call can time, so the retry itself witnesses it.
    // @behavior RT-256
    #[test]
    fn a_path_call_a_move_landed_in_is_made_again_four_times_at_most() {
        assert_eq!(
            [
                retry_after_moves(0),
                retry_after_moves(3),
                retry_after_moves(4)
            ],
            [(Ok(()), 1), (Ok(()), 4), (Err(Errno::WouldBlock), 4),],
            "a path_* call answered EAGAIN must be made again until it answers otherwise, four \
             times in all at most, as cap-std makes openat2"
        );
    }

    // @behavior RT-450
    #[test]
    fn a_special_files_kind_reads_as_wasi_0_2_names_it() {
        assert_eq!(
            [
                FileType::Sock,
                FileType::Blkdev,
                FileType::Chrdev,
                FileType::Fifo,
                FileType::Unknown,
            ]
            .map(to_descriptor_type),
            [
                DescriptorType::Socket,
                DescriptorType::BlockDevice,
                DescriptorType::CharacterDevice,
                DescriptorType::Fifo,
                DescriptorType::Unknown,
            ],
            "a descriptor-stat must name a socket, each device, and a FIFO as itself, and a kind \
             no platform names as unknown"
        );
    }
}
