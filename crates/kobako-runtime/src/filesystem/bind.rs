//! `Bind`: a Filesystem over a host directory, from which nothing
//! outside it is reachable.
//!
//! The runtime hands a Bind one name at a time and follows every link
//! itself, so the VFS keeps the guest inside. Each name still resolves
//! through `cap_std::fs::Dir`, or the host's kernel where it confines a
//! path itself, which refuses a `..` or a link leading out of the
//! directory whatever a caller hands over, and answers alike on every
//! host, Windows among them.
//!
//! A Windows host differs from Linux in each row below, and a Bind answers
//! there as Linux does:
//!
//! | What Windows does apart | How a Bind answers | Where |
//! |---|---|---|
//! | spells names and link targets its own way | as a guest spells them | `unicode` |
//! | folds a name's case | the name the directory stores | `lookup` |
//! | names an entry by volume and file index | that pair as its identity | `to_kstat` |
//! | names no 64-bit index for a file, on ReFS | no identity | `file_index_to_ino` |
//! | keeps no time a status changed | no such time | `to_kstat` |
//! | removes a link to a directory only as a directory | the link removed as itself | `unlink` |
//! | appends only by one write at the end | one such write | `BindFile::append` |
//! | sets a time only through a handle granted to | a handle reopened for it | `set_file_times` |
//! | refuses a file another process holds unshared | permission denied | `to_error` |
//!
//! A directory a process holds open cannot move there, so what a guest
//! would see of one moved is never staged on Windows.

mod fid;
mod lookup;
mod unicode;
mod walk;

use std::any::Any;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt, SystemTimeSpec};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, OpenOptions as CapOpenOptions};

use super::rdir::Rdir;
use super::{
    DentryOperations, DirEntry, Errno, FileOperations, FileSystemType, FileType, Filesystem,
    Finish, Iattr, InodeOperations, Kiocb, Kstat, Lookup, OpenHow, RenameFlag, SetTime,
};
use crate::vfs::{
    generic_file_llseek, generic_read_dir, Dentry, DirContext, Identity, Inode, Whence,
};
use fid::{FidOwner, OpenDirFid, FIDS};
use unicode::{to_guest_name, to_guest_target, to_host_name};

/// A host directory and everything beneath it. What a guest writes lands
/// on the host and lasts as long as the directory does.
///
/// Every entry beneath it answers through a Bind too, finding what a call is
/// about through the dentry it is handed, as Linux's 9p does. A directory is
/// opened on the host when first asked, as 9p walks to a dentry's fid only
/// when a call needs one. One a guest holds open holds a host descriptor; the
/// others a walk asked about hold one only up to a bound every Bind shares.
#[derive(Clone)]
pub struct Bind {
    /// The host directory the Bind was made at, let go before what its walks
    /// kept.
    root: Arc<Dir>,
    fids: Arc<FidOwner>,
    /// Whether only the guest changes the directory, so a name it found
    /// stays as found without asking the host again.
    exclusive: bool,
}

impl Bind {
    /// Let go of every host directory the process's Binds keep for walks,
    /// as a process about to fork does, so the child inherits none of them.
    /// A directory a guest holds open stays with the guest.
    pub fn drop_kept_directories() {
        FIDS.drop_all();
    }

    /// Open the host directory at `path` now, the one place this Filesystem
    /// reaches outside itself, so it stays the directory standing there as
    /// it is made. One the host lets no one read is refused, so its root
    /// answers an open to read as any directory beneath it does, on every host
    /// alike. A host out of descriptors makes the directories Binds keep give
    /// way first; a refusal answers the host's own errno.
    pub fn new(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        let root = FIDS.open_or_give_way(
            || Dir::open_ambient_dir(path, ambient_authority()),
            is_host_out_of_descriptors,
        )?;
        FIDS.open_or_give_way(|| require_readable(&root), is_host_out_of_descriptors)?;
        Ok(Self {
            root: Arc::new(root),
            fids: Arc::default(),
            exclusive: false,
        })
    }

    /// This Bind trusting the entries it found when `exclusive`, the Host App
    /// vouching that only the guest changes the directory, as gVisor's
    /// exclusive mount skips revalidation. A change made on the host meanwhile
    /// may go unseen.
    pub fn with_exclusive(self, exclusive: bool) -> Self {
        Self { exclusive, ..self }
    }

    /// The host directory kept for `dentry`, if one is.
    fn find_fid(&self, dentry: &Dentry) -> Option<Arc<Dir>> {
        if dentry.is_root() {
            return Some(self.root.clone());
        }
        OpenDirFid::get(dentry).or_else(|| FIDS.get(dentry))
    }

    /// The host directory `dentry` names, as 9p's `v9fs_fid_lookup` finds a
    /// fid: the one kept for it, or the names beneath the nearest directory
    /// kept, read from the dentries as `build_path_from_dentry` reads them.
    /// 9p holds the rename lock through a walk; one here compares what it found
    /// with what the dentry recorded instead, as NFS compares a file handle.
    fn fid_lookup(&self, dentry: &Dentry) -> Result<Arc<Dir>, Errno> {
        if let Some(fid) = self.find_fid(dentry) {
            return Ok(fid);
        }
        let mut names = vec![dentry.name()];
        let mut at = dentry.parent();
        let above = loop {
            if let Some(fid) = self.find_fid(&at) {
                break fid;
            }
            names.push(at.name());
            at = at.parent();
        };
        names.reverse();
        let identity = dentry.inode().and_then(|inode| inode.identity());
        let stands = |dir: &Dir| {
            identity.is_none()
                || dir
                    .dir_metadata()
                    .is_ok_and(|found| Identity::of(&to_kstat(&found)) == identity)
        };
        FIDS.make_room();
        let dir = walk::walk(&above, &names)?;
        if !stands(&dir) {
            return Err(Errno::NotFound);
        }
        let dir = Arc::new(dir);
        FIDS.put(&self.fids, dentry, &dir);
        Ok(dir)
    }

    /// Answer `call` with the directory above `dentry` and the name it
    /// carries as the host spells it.
    fn at<T>(
        &self,
        dentry: &Dentry,
        call: impl FnOnce(&Dir, &str) -> Result<T, Errno>,
    ) -> Result<T, Errno> {
        let (parent, name) = dentry.parent_and_name();
        call(&*self.fid_lookup(&parent)?, to_host_name(&name)?)
    }

    /// Open the file `dentry` names and keep its descriptor on the inode, so
    /// the entry answers from it however its name changes, as 9p's
    /// `v9fs_open_fid_add` keeps an open fid. What this made is recorded
    /// first, as `->atomic_open` calls `d_instantiate`.
    fn open_file(
        &self,
        dentry: &Dentry,
        how: &OpenHow,
        create: bool,
    ) -> Result<Box<dyn FileOperations>, Errno> {
        let file = self.at(dentry, |dir, name| open_in(dir, name, how, create))?;
        let kstat = to_kstat(&cap_std::fs::Metadata::from_file(&file).map_err(to_error)?);
        match dentry.inode().map(|inode| inode.identity()) {
            None => dentry.add(Some(Inode::new(
                &kstat,
                Arc::new(BindRegular(self.clone())),
            ))),
            // A host path may by now hold another entry than the one judged,
            // which only what opened can tell, as NFS's open compares the file
            // handle it gets back.
            Some(Some(identity)) if Identity::of(&kstat) != Some(identity) => {
                return Err(Errno::NotFound)
            }
            Some(_) => {}
        }
        let file = Arc::new(file);
        let inode = dentry.inode().ok_or(Errno::NotFound)?;
        let data = inode
            .private()
            .get_or_init(|| Arc::new(OpenFids::default()))
            .clone();
        if let Ok(fids) = data.downcast::<OpenFids>() {
            let mut fids = fids.0.lock().unwrap_or_else(PoisonError::into_inner);
            fids.retain(|(fid, _)| fid.strong_count() > 0);
            fids.push((Arc::downgrade(&file), how.write || how.truncate));
        }
        Ok(Box::new(BindFile { file }))
    }

    /// Whether the entry `dentry` recorded still stands at its name in the
    /// directory above, as a walk asks each name once the one above it stood.
    /// A host may reuse an inode number for what it made in its place, so the
    /// kind must match too, as NFS compares a file handle's attributes.
    fn stands_as_recorded(&self, dentry: &Dentry) -> Result<bool, Errno> {
        let inode = dentry.inode();
        if inode
            .as_ref()
            .is_some_and(|inode| inode.identity().is_none())
        {
            return Ok(true);
        }
        let outcome = self.at(dentry, |dir, name| {
            dir.symlink_metadata(name).map_err(to_error)
        });
        match (outcome, inode) {
            (Ok(metadata), Some(inode)) => {
                let stat = to_kstat(&metadata);
                Ok(Identity::of(&stat) == inode.identity() && stat.file_type == inode.file_type())
            }
            (Ok(_), None) => Ok(false),
            (Err(Errno::NotFound), None) => Ok(true),
            (Err(Errno::NotFound | Errno::NotADirectory | Errno::FilesystemLoop), _) => Ok(false),
            (Err(err), _) => Err(err),
        }
    }
}

/// The names `dir` holds, each with the kind and the identity a stat names.
/// A Windows listing carries no file index, so there each name is asked of
/// a stat; one gone by then lists without an identity.
fn entries_of(dir: &Dir) -> Result<Vec<DirEntry>, Errno> {
    #[cfg(unix)]
    let dev = {
        use cap_std::fs::MetadataExt;
        dir.dir_metadata().map_err(to_error)?.dev()
    };
    FIDS.open(|| dir.entries().map_err(to_error))?
        .map(|entry| {
            crate::sched::stop_if_fatal()?;
            let entry = entry.map_err(to_error)?;
            let name = to_guest_name(entry.file_name())?;
            let dirent = DirEntry::new(name, to_file_type(entry.file_type().map_err(to_error)?));
            #[cfg(unix)]
            let dirent = {
                use std::os::unix::fs::DirEntryExt;
                dirent.with_identity(dev, entry.ino())
            };
            #[cfg(not(unix))]
            let dirent = match dir.symlink_metadata(&dirent.name) {
                Ok(metadata) => {
                    use cap_fs_ext::MetadataExt;
                    dirent.with_identity(metadata.dev(), file_index_to_ino(metadata.ino()))
                }
                Err(_) => dirent,
            };
            Ok(dirent)
        })
        .collect()
}

/// The directory `name` in `dir`, a link there refused as a loop, as
/// Linux's `RESOLVE_NO_SYMLINKS` refuses one, where the host names it no
/// directory.
fn open_dir_nofollow(dir: &Dir, name: &str) -> Result<Dir, Errno> {
    dir.open_dir_nofollow(name)
        .map_err(|err| nofollow_error(dir, name, err))
}

/// Why an open of `name` in `dir` that follows no link failed, a link there
/// named a loop, as Linux's `O_NOFOLLOW` answers `ELOOP`, where the host
/// names it otherwise.
fn nofollow_error(dir: &Dir, name: &str, err: io::Error) -> Errno {
    match dir.symlink_metadata(name) {
        Ok(metadata) if metadata.file_type().is_symlink() => Errno::FilesystemLoop,
        _ => to_error(err),
    }
}

/// The inode number a Windows file index stands for. A volume naming a file
/// by more than 64 bits, as ReFS may, answers every bit set for its index,
/// which Windows documents as a value to ignore. Such a file reports no
/// identity rather than sharing one with every other.
#[cfg(any(not(unix), test))]
fn file_index_to_ino(file_index: u64) -> u64 {
    match file_index {
        u64::MAX => 0,
        index => index,
    }
}

/// The Errno a host failure names. cap-std's own refusal of a path
/// leading out of the directory carries no OS code. A Bind hands it one name and
/// no `..`, so that refusal only says a move carried the name out of the
/// directory as it was opened, as `complete_walk` answers EXDEV, and nothing
/// stands at it now.
#[expect(
    clippy::needless_pass_by_value,
    reason = "a converter `map_err` takes by name, shaped as `From` is"
)]
fn to_error(err: io::Error) -> Errno {
    match err.kind() {
        io::ErrorKind::PermissionDenied if err.raw_os_error().is_none() => Errno::NotFound,
        _ => Errno::from_io_error(&err),
    }
}

fn to_file_type(host: cap_std::fs::FileType) -> FileType {
    if host.is_symlink() {
        FileType::Symlink
    } else if host.is_dir() {
        FileType::Dir
    } else if host.is_file() {
        FileType::RegFile
    } else {
        to_special_file_type(host)
    }
}

/// What a host entry neither a file, a directory, nor a link is, as `st_mode`
/// names it.
#[cfg(unix)]
fn to_special_file_type(host: cap_std::fs::FileType) -> FileType {
    use cap_std::fs::FileTypeExt;
    if host.is_fifo() {
        FileType::Fifo
    } else if host.is_socket() {
        FileType::Sock
    } else if host.is_block_device() {
        FileType::Blkdev
    } else if host.is_char_device() {
        FileType::Chrdev
    } else {
        FileType::Unknown
    }
}

/// Elsewhere a Bind names no kind.
#[cfg(not(unix))]
fn to_special_file_type(_host: cap_std::fs::FileType) -> FileType {
    FileType::Unknown
}

/// What a host entry is, with the size the host reports. The host names
/// its identity, link count, and times everywhere. Windows names the
/// identity by volume and file index, which cap-std reads from the handle
/// each of its stats opens, and keeps no time an entry's status changed.
fn to_kstat(metadata: &cap_std::fs::Metadata) -> Kstat {
    let file_type = to_file_type(metadata.file_type());
    let size = metadata.len();
    #[cfg(unix)]
    {
        use cap_std::fs::MetadataExt;
        Kstat::new(file_type, size)
            .with_identity(metadata.dev(), metadata.ino())
            .with_nlink(metadata.nlink())
            .with_times(
                unix_time(metadata.atime(), metadata.atime_nsec()),
                unix_time(metadata.mtime(), metadata.mtime_nsec()),
                unix_time(metadata.ctime(), metadata.ctime_nsec()),
            )
    }
    #[cfg(not(unix))]
    {
        use cap_fs_ext::MetadataExt;
        Kstat::new(file_type, size)
            .with_identity(metadata.dev(), file_index_to_ino(metadata.ino()))
            .with_nlink(metadata.nlink())
            .with_times(
                metadata.accessed().ok().map(|at| at.into_std()),
                metadata.modified().ok().map(|at| at.into_std()),
                None,
            )
    }
}

/// The time `seconds` and `nanoseconds` after the Unix epoch, as `stat`
/// reports one; `None` before the epoch, which no guest's clock reads.
#[cfg(unix)]
fn unix_time(seconds: i64, nanoseconds: i64) -> Option<std::time::SystemTime> {
    let seconds = u64::try_from(seconds).ok()?;
    let nanoseconds = u32::try_from(nanoseconds).ok()?;
    std::time::UNIX_EPOCH.checked_add(std::time::Duration::new(seconds, nanoseconds))
}

/// `time` as the host takes it, so a time of now is the host's own.
fn to_host_time(time: Option<SetTime>) -> Option<SystemTimeSpec> {
    time.map(|time| match time {
        SetTime::Now => SystemTimeSpec::SymbolicNow,
        SetTime::At(at) => SystemTimeSpec::Absolute(cap_std::time::SystemTime::from_std(at)),
    })
}

/// Set `times` on the open `file`, as `futimens` does on any open
/// descriptor.
#[cfg(unix)]
fn set_file_times(file: &std::fs::File, times: std::fs::FileTimes) -> io::Result<()> {
    file.set_times(times)
}

/// Set `times` on the open `file`, as `futimens` does on any open
/// descriptor. Windows sets a time only through a handle granted to change
/// attributes, which one opened to read lacks, so the time goes through a
/// handle reopened from `file` for that alone, reaching the same file
/// whatever now stands at its name.
#[cfg(windows)]
fn set_file_times(file: &std::fs::File, times: std::fs::FileTimes) -> io::Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        ReOpenFile, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES,
    };

    // SAFETY: `file` owns a live handle for the call's length; the handle
    // ReOpenFile answers is a new one, owned from here by the File made of it.
    let handle = unsafe {
        ReOpenFile(
            file.as_raw_handle(),
            FILE_WRITE_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_FLAG_BACKUP_SEMANTICS,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    unsafe { std::fs::File::from_raw_handle(handle) }.set_times(times)
}

/// The descriptors open on one file, and which were opened to write, as 9p
/// keeps open fids on `i_private`.
#[derive(Default)]
struct OpenFids(Mutex<Vec<(Weak<std::fs::File>, bool)>>);

/// A descriptor open on the file `dentry` records, one open to write where
/// `writable` asks, as 9p's `v9fs_fid_find_inode` finds one.
fn v9fs_fid_find_inode(dentry: &Dentry, writable: bool) -> Option<Arc<std::fs::File>> {
    let inode = dentry.inode()?;
    let fids = inode.private().get()?.clone().downcast::<OpenFids>().ok()?;
    let fids = fids.0.lock().unwrap_or_else(PoisonError::into_inner);
    fids.iter()
        .filter(|(_, opened_to_write)| *opened_to_write || !writable)
        .find_map(|(fid, _)| fid.upgrade())
}

/// Open `name` in `dir` as `how` asks, made first where `create` says,
/// refusing one that already stands.
fn open_in(dir: &Dir, name: &str, how: &OpenHow, create: bool) -> Result<std::fs::File, Errno> {
    FIDS.open(|| open_in_once(dir, name, how, create))
}

/// One try at `open_in`, which the host may refuse for want of descriptors.
fn open_in_once(
    dir: &Dir,
    name: &str,
    how: &OpenHow,
    create: bool,
) -> Result<std::fs::File, Errno> {
    let writes = how.write || how.truncate || create;
    #[cfg(target_os = "linux")]
    if !create {
        if let Some(file) = open_judged(dir, name, how.read, writes)? {
            return Ok(file);
        }
    }
    let mut open = CapOpenOptions::new();
    // The host refuses one that creates or truncates without writing; the
    // runtime decides what is written, so such opens write here.
    open.read(how.read).write(writes).create_new(create);
    // Only a file or a directory opens: a FIFO would wait for a peer
    // and a device would act on being opened. The host could swap an
    // entry in between, so what opened is checked again before its
    // first use, the open itself never waiting for a peer, nor following
    // a link swapped in, since the runtime follows a link itself.
    open.follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        use rustix::fs::OFlags;
        open.custom_flags((OFlags::NONBLOCK | OFlags::NOCTTY).bits().cast_signed());
    }
    let file = dir
        .open_with(name, &open)
        .map_err(|err| nofollow_error(dir, name, err))?;
    match to_file_type(file.metadata().map_err(to_error)?.file_type()) {
        FileType::RegFile => {}
        FileType::Dir => return Err(Errno::IsADirectory),
        _ => return Err(Errno::PermissionDenied),
    }
    #[cfg(unix)]
    {
        use rustix::fs::{fcntl_getfl, fcntl_setfl, OFlags};
        let flags = fcntl_getfl(&file)
            .map_err(io::Error::from)
            .map_err(to_error)?;
        fcntl_setfl(&file, flags - OFlags::NONBLOCK)
            .map_err(io::Error::from)
            .map_err(to_error)?;
    }
    Ok(file.into_std())
}

/// The file standing at `name` in `dir`, held by `O_PATH` first, which opens
/// nothing, and opened only once it stands as a file, through
/// `/proc/self/fd`, so what opens is the inode judged and no device swapped
/// in acts on being opened, as gVisor's directfs reopens its control
/// descriptor. None where the host has no `/proc` to reopen through.
#[cfg(target_os = "linux")]
fn open_judged(
    dir: &Dir,
    name: &str,
    read: bool,
    writes: bool,
) -> Result<Option<std::fs::File>, Errno> {
    use rustix::fs::{fstat, open, openat, FileType as HostType, Mode, OFlags};
    use std::os::fd::AsRawFd;

    let path_fd = openat(
        dir,
        name,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)
    .map_err(to_error)?;
    let stat = fstat(&path_fd).map_err(io::Error::from).map_err(to_error)?;
    match HostType::from_raw_mode(stat.st_mode) {
        HostType::RegularFile => {}
        HostType::Directory => return Err(Errno::IsADirectory),
        HostType::Symlink => return Err(Errno::FilesystemLoop),
        _ => return Err(Errno::PermissionDenied),
    }
    let access = match (read, writes) {
        (true, true) => OFlags::RDWR,
        (false, true) => OFlags::WRONLY,
        _ => OFlags::RDONLY,
    };
    let answer = open(
        format!("/proc/self/fd/{}", path_fd.as_raw_fd()).as_str(),
        access | OFlags::CLOEXEC | OFlags::NOCTTY,
        Mode::empty(),
    );
    match answer {
        Ok(fd) => Ok(Some(std::fs::File::from(fd))),
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(err) => Err(to_error(io::Error::from(err))),
    }
}

/// The host may move or remake what a dentry names behind the runtime's
/// back, so a dentry recording an identity is valid only while the same
/// entry stands at the path it stands for, as NFS compares the handle a
/// fresh lookup finds. One recording none has nothing to compare, so nothing
/// keeps it once its holder lets go.
impl FileSystemType for Bind {
    /// Its root reports the host directory it holds, as 9p's `fill_super` asks of
    /// the attached fid, and a host that cannot answer makes no instance.
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.set_default_d_op(self.clone());
        let root = to_kstat(&self.root.dir_metadata().map_err(to_error)?);
        sb.d_make_root(Inode::new(&root, self));
        Ok(())
    }
}

impl DentryOperations for Bind {
    fn revalidate(&self, _dir: &dyn InodeOperations, dentry: &Dentry) -> Result<bool, Errno> {
        if self.exclusive {
            Ok(true)
        } else {
            self.stands_as_recorded(dentry)
        }
    }

    /// An exclusive Bind keeps no name it found nothing at: a host folding
    /// names makes one by another spelling, which its `revalidate` cannot
    /// tell, so it keeps none, as xfs's `xfs_vn_ci_lookup` does.
    fn delete(&self, dentry: &Dentry) -> bool {
        match dentry.inode() {
            Some(inode) => inode.identity().is_none(),
            None => self.exclusive,
        }
    }
}

/// A file of a Bind, or an entry a host holds that is none of the others, as
/// `v9fs_file_inode_operations_dotl` answers for one.
struct BindRegular(Bind);

/// A link of a Bind, as `v9fs_symlink_inode_operations_dotl` answers for one.
struct BindLink(Bind);

/// What an entry standing at its name in the directory above reports.
fn stat_at(bind: &Bind, dentry: &Dentry) -> Result<Kstat, Errno> {
    bind.at(dentry, |dir, name| {
        Ok(to_kstat(&dir.symlink_metadata(name).map_err(to_error)?))
    })
}

impl InodeOperations for BindRegular {
    /// A file open anywhere answers from the descriptor that holds it, even
    /// once its name is gone.
    fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
        match v9fs_fid_find_inode(dentry, false) {
            Some(file) => Ok(to_kstat(
                &cap_std::fs::Metadata::from_file(&file).map_err(to_error)?,
            )),
            None => stat_at(&self.0, dentry),
        }
    }

    fn setattr(&self, dentry: &Dentry, attr: &Iattr) -> Result<(), Errno> {
        if let Some(len) = attr.size {
            // A truncate made through an open takes that open's descriptor, as
            // 9p takes `ia_file`'s fid; one made by name, one open to write
            // elsewhere.
            let through = attr
                .file
                .and_then(|file| (file as &dyn Any).downcast_ref::<BindFile>())
                .map(|bind_file| bind_file.file.clone());
            return match through.or_else(|| v9fs_fid_find_inode(dentry, true)) {
                Some(file) => file.set_len(len).map_err(to_error),
                None => Err(Errno::InvalidInput),
            };
        }
        // A file open anywhere takes them through what holds it, whatever stands
        // at its name by now.
        if let Some(file) = v9fs_fid_find_inode(dentry, false) {
            let mut times = std::fs::FileTimes::new();
            if let Some(atime) = attr.atime {
                times = times.set_accessed(attr.time_of(atime));
            }
            if let Some(mtime) = attr.mtime {
                times = times.set_modified(attr.time_of(mtime));
            }
            return set_file_times(&file, times).map_err(to_error);
        }
        let (atime, mtime) = (to_host_time(attr.atime), to_host_time(attr.mtime));
        self.0.at(dentry, |dir, name| {
            dir.set_symlink_times(name, atime, mtime).map_err(to_error)
        })
    }

    fn open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        self.0.open_file(dentry, how, false)
    }
}

impl InodeOperations for BindLink {
    fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
        stat_at(&self.0, dentry)
    }

    /// Where it points as the host holds it, even outside this directory,
    /// as `->get_link` answers, since the walk judges what a link leads to. A
    /// target that is no valid UTF-8 answers `IllegalSequence`, as a guest path
    /// is one.
    fn get_link(&self, dentry: &Dentry) -> Result<String, Errno> {
        self.0.at(dentry, |dir, name| {
            to_guest_target(
                dir.read_link_contents(name)
                    .map_err(to_error)?
                    .into_os_string(),
            )
        })
    }
}

impl InodeOperations for Bind {
    /// A directory answers from its own descriptor, which follows it wherever
    /// it moves and keeps its inode taken while it is open.
    fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
        Ok(to_kstat(
            &self.fid_lookup(dentry)?.dir_metadata().map_err(to_error)?,
        ))
    }

    /// A directory takes the times through the descriptor that holds it, as it
    /// answers for itself.
    fn setattr(&self, dentry: &Dentry, attr: &Iattr) -> Result<(), Errno> {
        let (atime, mtime) = (to_host_time(attr.atime), to_host_time(attr.mtime));
        self.fid_lookup(dentry)?
            .set_times(".", atime, mtime)
            .map_err(to_error)
    }

    /// What stands at the name `dentry` carries, spelled as the host spells
    /// it, as a lookup hands `d_splice_alias` the inode it found, so
    /// `revalidate` can tell a dentry the host replaced behind the
    /// runtime's back. That costs one host stat a name.
    fn lookup(&self, dentry: &Dentry) -> Result<Lookup, Errno> {
        self.at(dentry, |dir, name| {
            let stored_name = lookup::lookup(dir, name)?;
            match dir.symlink_metadata(&stored_name).map_err(to_error) {
                Ok(metadata) => {
                    let stat = to_kstat(&metadata);
                    let ops: Arc<dyn InodeOperations> = match stat.file_type {
                        FileType::Dir => Arc::new(self.clone()),
                        FileType::Symlink => Arc::new(BindLink(self.clone())),
                        _ => Arc::new(BindRegular(self.clone())),
                    };
                    let inode = Inode::new(&stat, ops);
                    if stored_name == name {
                        Ok(Lookup::Found(inode))
                    } else {
                        Ok(Lookup::Spelled {
                            name: stored_name,
                            inode,
                        })
                    }
                }
                Err(Errno::NotFound) => Ok(Lookup::Absent),
                Err(err) => Err(err),
            }
        })
    }

    fn open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        let fid = self.fid_lookup(dentry)?;
        if how.read {
            may_read_dir(&fid)?;
        }
        Ok(Box::new(BindDir {
            fid: OpenDirFid::hold(dentry, fid),
            cache: Rdir::default(),
        }))
    }

    /// A name still in lookup is looked up first, and any name is left to the
    /// VFS unless the open may make it and nothing stands there, as 9p's
    /// `v9fs_vfs_atomic_open_dotl` asks its server before it creates.
    fn atomic_open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Finish, Errno> {
        if dentry.in_lookup() {
            let lookup = self.lookup(dentry)?;
            if !how.create || !matches!(lookup, Lookup::Absent) {
                return Ok(Finish::Lookup(lookup));
            }
        }
        if !how.create {
            return Ok(Finish::NoOpen { created: false });
        }
        let file = self.open_file(dentry, how, true)?;
        Ok(Finish::Open {
            file,
            created: true,
        })
    }

    /// What this made is recorded on `dentry`, as 9p's `v9fs_vfs_mkdir_dotl`
    /// calls `d_instantiate`, so the next walk takes it without looking it up.
    fn mkdir(&self, dentry: &Dentry) -> Result<(), Errno> {
        let made = self.at(dentry, |dir, name| {
            dir.create_dir(name).map_err(to_error)?;
            dir.symlink_metadata(name).map_err(to_error)
        })?;
        dentry.add(Some(Inode::new(&to_kstat(&made), Arc::new(self.clone()))));
        Ok(())
    }

    /// The directory kept for walks goes first, as 9p's `v9fs_remove` clunks
    /// the fid it removes: a Windows host removes no directory held open.
    fn rmdir(&self, dentry: &Dentry) -> Result<(), Errno> {
        drop(FIDS.take(dentry));
        self.at(dentry, |dir, name| dir.remove_dir(name).map_err(to_error))
    }

    /// Whatever stands at the name and is no directory goes, a link to a
    /// directory included, which Windows removes as a directory.
    fn unlink(&self, dentry: &Dentry) -> Result<(), Errno> {
        self.at(dentry, |dir, name| {
            dir.remove_file_or_symlink(name).map_err(to_error)
        })
    }

    /// A host directory takes no lock the runtime's check of the source
    /// holds, so another process of the host's changing it in between is
    /// the host's to rule out. A link moves as itself, as `rename(2)`
    /// moves one.
    fn rename(
        &self,
        old: &Dentry,
        new_dir: &dyn InodeOperations,
        new: &Dentry,
        flags: Option<RenameFlag>,
    ) -> Result<(), Errno> {
        if flags.is_some() {
            return Err(Errno::InvalidInput);
        }
        let target = (new_dir as &dyn Any)
            .downcast_ref::<Self>()
            .ok_or(Errno::CrossesDevices)?;
        self.at(old, |old_dir, old_name| {
            target.at(new, |new_dir, new_name| {
                old_dir
                    .rename(old_name, new_dir, new_name)
                    .map_err(to_error)
            })
        })
    }
}

/// A host directory, open on the descriptor it holds, as 9p's `v9fs_dir_readdir`
/// reads the fid in `private_data`, so it follows the directory wherever it
/// moves.
struct BindDir {
    fid: Arc<Dir>,
    /// What a listing began with, as 9p's `fid->rdir` holds it.
    cache: Rdir,
}

impl FileOperations for BindDir {
    fn llseek(
        &mut self,
        dentry: &Dentry,
        pos: u64,
        offset: i64,
        whence: Whence,
    ) -> Result<u64, Errno> {
        generic_file_llseek(dentry, pos, offset, whence)
    }

    fn read_iter(&mut self, _iocb: &mut Kiocb, _buf: &mut [u8]) -> Result<usize, Errno> {
        generic_read_dir()
    }

    fn has_iterate_shared(&self) -> bool {
        true
    }

    /// What a listing began with stays on the open directory until it ends, as
    /// 9p's `fid->rdir` holds what the server sent.
    fn iterate_shared(&mut self, dentry: &Dentry, ctx: &mut DirContext<'_>) -> Result<(), Errno> {
        let dir = self.fid.clone();
        self.cache.iterate_shared(dentry, ctx, || entries_of(&dir))
    }

    /// Make the host directory's names durable. Windows syncs no directory, so
    /// there the host answers for them itself.
    fn fsync(&mut self, _datasync: bool) -> Result<(), Errno> {
        sync_dir(&self.fid)
    }
}

/// `dir` opened to read. cap-std holds a directory for its path alone on Linux,
/// which reads and syncs nothing, so the host judges reading it only here.
#[cfg(unix)]
fn open_to_read(dir: &Dir) -> Result<rustix::fd::OwnedFd, Errno> {
    FIDS.open(|| open_to_read_once(dir).map_err(to_error))
}

/// One try at `open_to_read`, answering the host's own error.
#[cfg(unix)]
fn open_to_read_once(dir: &Dir) -> io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{openat, Mode, OFlags};

    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    openat(dir, ".", flags, Mode::empty()).map_err(io::Error::from)
}

/// Fail with the host's own error unless the host lets `dir` be read.
#[cfg(unix)]
fn require_readable(dir: &Dir) -> io::Result<()> {
    open_to_read_once(dir).map(drop)
}

#[cfg(not(unix))]
fn require_readable(_dir: &Dir) -> io::Result<()> {
    Ok(())
}

/// Whether the host refused for want of descriptors, its process's or its
/// machine's.
fn is_host_out_of_descriptors(err: &io::Error) -> bool {
    matches!(
        Errno::from_io_error(err),
        Errno::TooManyOpenFiles | Errno::TooManyOpenFilesInSystem
    )
}

#[cfg(unix)]
fn sync_dir(dir: &Dir) -> Result<(), Errno> {
    rustix::fs::fsync(open_to_read(dir)?).map_err(|err| to_error(io::Error::from(err)))
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Dir) -> Result<(), Errno> {
    Ok(())
}

/// Refuse to open `dir` to read unless the host lets it be read, as `may_open`
/// asks `inode_permission`. A file holds it for what it was opened for, so a
/// directory reached only for its path answers no such question.
#[cfg(unix)]
fn may_read_dir(dir: &Dir) -> Result<(), Errno> {
    open_to_read(dir).map(drop)
}

#[cfg(not(unix))]
fn may_read_dir(_dir: &Dir) -> Result<(), Errno> {
    Ok(())
}

/// An open host file. The runtime names every offset, so each access seeks
/// first.
struct BindFile {
    file: Arc<std::fs::File>,
}

impl BindFile {
    /// The host places the write at the file's end: a write at the offset of
    /// all ones bits does, as a handle opened with `FILE_APPEND_DATA` would,
    /// so another writer's append lands before or after it, never over it.
    #[cfg(windows)]
    fn append(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        use std::os::windows::fs::FileExt;

        let written = self.file.seek_write(buf, u64::MAX).map_err(to_error)?;
        iocb.pos = (&*self.file).stream_position().map_err(to_error)?;
        Ok(written)
    }

    /// The host places the write at the file's end as `O_APPEND` does, so
    /// another writer's append lands before or after it, never over it.
    #[cfg(unix)]
    fn append(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        use rustix::fs::{fcntl_getfl, fcntl_setfl, OFlags};

        let mut file = &*self.file;
        let flags = fcntl_getfl(file)
            .map_err(io::Error::from)
            .map_err(to_error)?;
        fcntl_setfl(file, flags | OFlags::APPEND)
            .map_err(io::Error::from)
            .map_err(to_error)?;
        let written = file.write(buf);
        let end = file.stream_position();
        fcntl_setfl(file, flags)
            .map_err(io::Error::from)
            .map_err(to_error)?;
        let written = written.map_err(to_error)?;
        iocb.pos = end.map_err(to_error)?;
        Ok(written)
    }
}

impl FileOperations for BindFile {
    fn llseek(
        &mut self,
        dentry: &Dentry,
        pos: u64,
        offset: i64,
        whence: Whence,
    ) -> Result<u64, Errno> {
        generic_file_llseek(dentry, pos, offset, whence)
    }

    fn read_iter(&mut self, iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        let mut file = &*self.file;
        file.seek(SeekFrom::Start(iocb.pos)).map_err(to_error)?;
        let read = file.read(buf).map_err(to_error)?;
        iocb.pos += read as u64;
        Ok(read)
    }

    fn write_iter(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        let written = if iocb.append {
            self.append(iocb, buf)?
        } else {
            let mut file = &*self.file;
            file.seek(SeekFrom::Start(iocb.pos)).map_err(to_error)?;
            let written = file.write(buf).map_err(to_error)?;
            iocb.pos += written as u64;
            written
        };
        crate::vfs::generic_write_sync(self, iocb, written)
    }

    fn fsync(&mut self, datasync: bool) -> Result<(), Errno> {
        if datasync {
            self.file.sync_data()
        } else {
            self.file.sync_all()
        }
        .map_err(to_error)
    }

    /// Reserve the room on the host, as `v9fs_file_fallocate` asks its server. Only
    /// Linux grows a file in one step without shortening one a peer just grew, so
    /// elsewhere this refuses rather than take two steps a peer could land between.
    #[cfg(target_os = "linux")]
    fn fallocate(&mut self, offset: u64, len: u64) -> Result<(), Errno> {
        let flags = rustix::fs::FallocateFlags::empty();
        rustix::fs::fallocate(&*self.file, flags, offset, len)
            .map_err(|err| to_error(io::Error::from(err)))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::filesystem::testing::HostDir;
    use crate::vfs::kern_path::{kern_path, KernPath};

    /// A Bind reports times only where the host names them.
    mod set_times {
        use super::*;
        use crate::filesystem::{Overlay, Tmpfs};
        use crate::mount::{Access, Mount};
        use crate::vfs::{do_utimes_path, vfs_fstatat, Path as VfsPath};

        /// One second past the Unix epoch, which no clock is at.
        fn moment() -> std::time::SystemTime {
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(1)
        }

        fn set_modified() -> Iattr<'static> {
            Iattr::for_times(None, Some(SetTime::At(moment())))
        }

        /// The root of `filesystem` mounted to change.
        fn root_of(filesystem: Arc<dyn FileSystemType>) -> VfsPath {
            let mount = Mount::new(
                "/data",
                Filesystem::new(filesystem).expect("the instance must stand"),
                Access::ReadWrite,
            )
            .expect("/data is a guest path");
            VfsPath::root(mount.mnt())
        }

        /// An Overlay of `lower` beneath an empty upper.
        fn overlay_of(lower: Bind) -> Arc<Overlay> {
            Arc::new(
                Overlay::new(
                    vec![Filesystem::new(lower).expect("the instance must stand")],
                    Some(Filesystem::new(Tmpfs::new()).expect("the instance must stand")),
                )
                .unwrap_or_else(|_| panic!("the Overlay must stack")),
            )
        }

        /// What a stat of `path` beneath `root` reports as its modified time, once
        /// it was set.
        fn set_and_read_modified(root: &VfsPath, path: &str) -> Option<std::time::SystemTime> {
            do_utimes_path(&Arc::default(), root, path, false, &set_modified())
                .expect("the time must be set");
            vfs_fstatat(&Arc::default(), root, path, false)
                .ok()
                .and_then(|stat| stat.mtime)
        }

        /// When the host last changed what `path` holds.
        fn host_modified(path: &std::path::Path) -> Option<std::time::SystemTime> {
            fs::metadata(path).and_then(|found| found.modified()).ok()
        }

        /// A host directory holding `dir/file.txt`.
        fn host_with_a_file(name: &str) -> HostDir {
            let host = HostDir::new(&format!("directory-{name}"));
            fs::create_dir(host.0.join("dir")).expect("the host directory must be made");
            fs::write(host.0.join("dir/file.txt"), "x").expect("the host file must be written");
            host
        }

        fn bind_of(host: &HostDir) -> Bind {
            Bind::new(&host.0).expect("the host directory must open")
        }

        // @behavior FS-185
        #[test]
        fn a_built_in_filesystem_keeps_the_times_a_caller_sets() {
            let host = host_with_a_file("set-times");
            let tmpfs: Tmpfs = [("dir/file.txt", "x")].into_iter().collect();
            let roots = [
                root_of(Arc::new(tmpfs)),
                root_of(Arc::new(bind_of(&host))),
                root_of(overlay_of(bind_of(&host))),
            ];
            let answers = roots.map(|root| {
                (
                    set_and_read_modified(&root, "dir/file.txt"),
                    set_and_read_modified(&root, "dir"),
                )
            });
            let set = Some(moment());
            assert_eq!(
                (answers, host_modified(&host.0.join("dir/file.txt"))),
                ([(set, set); 3], set),
                "a modified time set on a file and a directory of a Tmpfs, a Bind, and an Overlay \
                 must read back from a stat, and a Bind's must reach its host entry"
            );
        }

        // @behavior FS-186
        #[test]
        fn a_directory_time_set_through_an_overlay_leaves_its_lower_layer() {
            let host = host_with_a_file("overlay-dir-time");
            let before = host_modified(&host.0.join("dir"));
            let seen = set_and_read_modified(&root_of(overlay_of(bind_of(&host))), "dir");
            assert_eq!(
            (seen, host_modified(&host.0.join("dir")) == before),
            (Some(moment()), true),
            "a modified time set on a directory through an Overlay must read back from a stat and \
             leave the lower Layer's directory as it was"
        );
        }

        // A guest sees nothing of a link but that it is one, so its times are no more
        // its to set than where it points is to read.
        // @behavior FS-187
        #[test]
        fn a_link_keeps_its_own_times() {
            let host = host_with_a_file("link-time");
            crate::filesystem::testing::symlink("dir", host.0.join("link"));
            assert_eq!(
                do_utimes_path(
                    &Arc::default(),
                    &root_of(Arc::new(bind_of(&host))),
                    "link",
                    false,
                    &set_modified(),
                ),
                Err(Errno::Unsupported),
                "setting the times of a Bind's link without following it must answer ENOTSUP"
            );
        }

        // Another file takes the name, so a time reaching it by name would be seen.
        // @behavior FS-188
        #[test]
        fn a_time_set_through_a_descriptor_reaches_the_file_it_holds() {
            use crate::vfs::kern_path::filp_open;
            use crate::vfs::{do_utimes_fd, OpenHow};

            let host = host_with_a_file("held-time");
            let root = root_of(Arc::new(bind_of(&host)));
            let how = OpenHow {
                read: true,
                ..OpenHow::default()
            };
            let held = filp_open(&Arc::default(), &root, "dir/file.txt", &how)
                .unwrap_or_else(|_| panic!("the file must open"));
            let file = host.0.join("dir/file.txt");
            fs::remove_file(&file).expect("the host removes the file");
            fs::write(&file, "y").expect("the host makes another");
            let other_before = host_modified(&file);
            let answer = do_utimes_fd(&Arc::default(), held.path(), &set_modified());
            let held_time = held.getattr().ok().and_then(|stat| stat.mtime);
            assert_eq!(
            (answer, held_time, host_modified(&file) == other_before),
            (Ok(()), Some(moment()), true),
            "a time set through a Bind's descriptor must reach the file it holds, and leave what \
             took its name"
        );
        }
    }

    /// The host directory at `path` as a Bind, reached through the
    /// VFS.
    fn bind_host(path: impl AsRef<Path>) -> KernPath {
        kern_path(Arc::new(
            Bind::new(path).expect("the host directory must open"),
        ))
    }

    /// A Bind over `depth` nested directories each named `d`, with the file
    /// `f` at the bottom, and the path to that file.
    fn nested_tree(host: &HostDir, depth: usize) -> (Arc<Bind>, String) {
        let path = vec!["d"; depth].join("/");
        fs::create_dir_all(host.0.join(&path)).expect("the host tree must be made");
        fs::write(host.0.join(&path).join("f"), "x").expect("the host file must be written");
        let bind = Arc::new(Bind::new(&host.0).expect("the host directory must open"));
        (bind, format!("{path}/f"))
    }

    // The same move behind each Bind, so the one told apart is what each
    // asks of the host again.
    // @behavior FS-207
    #[cfg(unix)]
    #[test]
    fn an_exclusive_bind_keeps_the_directory_it_found() {
        let size_after_a_move = |name: &str, exclusive: bool| {
            let host = HostDir::new(&format!("directory-{name}"));
            fs::create_dir(host.0.join("d")).expect("the host directory must be made");
            fs::write(host.0.join("d/f"), "x").expect("the host file must be written");
            let bind = Bind::new(&host.0)
                .expect("the host directory must open")
                .with_exclusive(exclusive);
            let root = kern_path(Arc::new(bind));
            root.vfs_lstat("d/f").expect("the file must stand");
            fs::rename(host.0.join("d"), host.0.join("moved")).expect("the host move must land");
            fs::create_dir(host.0.join("d")).expect("the host directory must be made");
            fs::write(host.0.join("d/f"), "xxxxx").expect("the host file must be written");
            root.vfs_lstat("d/f").map(|stat| stat.size)
        };
        // Another test may let every kept directory go, and a walk made again
        // finds the directory it recorded gone, so the move is made again
        // until none does.
        let kept = (0..100)
            .map(|attempt| size_after_a_move(&format!("exclusive-moved-{attempt}"), true))
            .find(|size| *size != Err(Errno::NotFound));
        assert_eq!(
            (kept, size_after_a_move("plain-moved", false)),
            (Some(Ok(1)), Ok(5)),
            "a walk through d/f after the host moved another d into place must reach the d it found \
             through an exclusive Bind, and the new d through one that is not"
        );
    }

    // @behavior FS-246
    #[test]
    fn an_exclusive_bind_reaches_a_directory_the_guest_made() {
        let host = HostDir::new("exclusive-mkdir");
        let bind = Bind::new(&host.0)
            .expect("the host directory must open")
            .with_exclusive(true);
        let root = kern_path(Arc::new(bind));
        let missing = root.vfs_lstat("d").map(|stat| stat.file_type);
        root.vfs_mkdir("d").expect("the directory must be made");
        assert_eq!(
            (
                missing,
                root.vfs_lstat("d").map(|stat| stat.file_type),
                root.vfs_mkdir("d/e")
            ),
            (Err(Errno::NotFound), Ok(FileType::Dir), Ok(())),
            "a directory the guest makes where an exclusive Bind found nothing must be reached by \
             the next walk, and take a directory made in it"
        );
    }

    // Counted on the cache, as a count of the process's descriptors would see
    // every other test's; the bound holds for whatever they keep. Past the
    // bound each walk still lands, so nothing a guest reaches depends on what
    // was kept.
    // @behavior FS-151
    #[test]
    fn the_binds_of_a_process_keep_a_bounded_number_of_host_directories_open() {
        use crate::vfs::{self, OpenHow, Path as VfsPath};
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        let hosts = [
            HostDir::new("directory-bounded-fids-a"),
            HostDir::new("directory-bounded-fids-b"),
        ];
        let opened = hosts.iter().map(|host| {
            let (bind, file) = nested_tree(host, 100);
            let mount = crate::mount::Mount::new(
                "/data",
                crate::filesystem::Filesystem::new(bind.clone()).expect("the instance must stand"),
                crate::mount::Access::Read,
            )
            .expect("/data is a guest path");
            let root = VfsPath::root(mount.mnt());
            let file = vfs::kern_path::filp_open(&Arc::default(), &root, &file, &read);
            (file.is_ok(), bind)
        });
        let (opened, binds): (Vec<_>, Vec<_>) = opened.unzip();
        assert!(
            opened.iter().all(|&opened| opened) && FIDS.len() <= 64,
            "an open of a file 100 directories beneath each of two binds must land, the process \
             keeping at most 64 of those directories open, keeping {}",
            FIDS.len()
        );
        drop(binds);
    }

    // @behavior FS-221
    #[test]
    fn a_bind_let_go_closes_the_directories_its_walks_kept() {
        let host = HostDir::new("directory-released-fids");
        let (bind, file) = nested_tree(&host, 8);
        let owner = bind.fids.id();
        let root = kern_path(bind);
        // Another test may let every kept directory go, so the walk is made
        // again until some of its own stay.
        let kept = (0..1000).any(|_| {
            root.vfs_lstat(&file).expect("the file must stand");
            FIDS.kept_by(owner) > 0
        });
        drop(root);
        assert_eq!(
            (kept, FIDS.kept_by(owner)),
            (true, 0),
            "a Bind let go after a walk 8 directories deep must close every directory it kept"
        );
    }

    // Only Windows refuses to remove a directory held open, so what every
    // host shows is whether the Bind still keeps it. Another test may let
    // every kept directory go, so the walk is made again until its own stays.
    // @behavior FS-243
    #[test]
    fn a_directory_removed_is_kept_open_no_longer() {
        let host = HostDir::new("directory-removed-fid");
        let (bind, _) = nested_tree(&host, 1);
        let owner = bind.fids.id();
        let root = kern_path(bind);
        fs::remove_file(host.0.join("d/f")).expect("the host file must go");
        let kept = (0..1000).any(|_| {
            root.vfs_lstat("d/f").expect_err("the file is gone");
            FIDS.kept_by(owner) == 1
        });
        let removed = root.vfs_rmdir("d");
        assert_eq!(
            (kept, removed, FIDS.kept_by(owner)),
            (true, Ok(()), 0),
            "vfs_rmdir of a Bind's directory a walk kept open must remove it and keep it open \
             no longer"
        );
    }

    // @behavior FS-196
    #[test]
    fn a_directory_of_each_built_in_filesystem_answers_its_read_as_a_directory() {
        use crate::vfs::File;
        let host = HostDir::new("directory-reads-directory");
        let read = |fs: Arc<dyn FileSystemType>| {
            let mount = crate::mount::Mount::new(
                "/data",
                Filesystem::new(fs).expect("the instance must stand"),
                crate::mount::Access::Read,
            )
            .expect("/data is a guest path");
            let mut dir = File::root(mount.mnt(), &Arc::default()).expect("the root opens");
            (dir.read(&mut [0; 1]).err(), dir.pread(&mut [0; 1], 0).err())
        };
        let overlay = crate::filesystem::Overlay::new(
            vec![
                Filesystem::new(crate::filesystem::Tmpfs::new()).expect("the instance must stand"),
                Filesystem::new(crate::filesystem::Tmpfs::new()).expect("the instance must stand"),
            ],
            None,
        )
        .expect("the Overlay must stack");
        let refused = Some(Errno::IsADirectory);
        for answer in [
            read(Arc::new(crate::filesystem::Tmpfs::new())),
            read(Arc::new(
                Bind::new(&host.0).expect("the host directory must open"),
            )),
            read(Arc::new(overlay)),
        ] {
            assert_eq!(
                answer,
                (refused.clone(), refused.clone()),
                "File::read and pread of a directory of each built-in Filesystem must answer \
                 EISDIR, as generic_read_dir does"
            );
        }
    }

    // Nothing holds `x` between the two stats, so what answers the second is the
    // negative dentry the first left, asked whether it still holds.
    // @behavior FS-193
    #[test]
    fn a_name_kept_as_absent_shows_what_the_host_made_there() {
        use crate::vfs::{self, Path as VfsPath};
        let host = HostDir::new("directory-kept-absent");
        let mount = crate::mount::Mount::new(
            "/data",
            crate::filesystem::Filesystem::new(
                Bind::new(&host.0).expect("the host directory must open"),
            )
            .expect("the instance must stand"),
            crate::mount::Access::ReadWrite,
        )
        .expect("/data is a guest path");
        let root = VfsPath::root(mount.mnt());
        let cred = Arc::default();
        let stat = || vfs::vfs_fstatat(&cred, &root, "x", false).err();
        let before = stat();
        fs::write(host.0.join("x"), "x").expect("the host file must be written");
        assert_eq!(
            (before, stat()),
            (Some(Errno::NotFound), None),
            "vfs::vfs_fstatat of a name kept as absent, once the host made a file there, must \
             find the file"
        );
    }

    // The Bind records nothing it makes, so what stands at the name is known only
    // to a lookup, which the absent dentry the walk kept must not answer for.
    // @behavior FS-194
    #[test]
    fn a_directory_made_where_a_name_was_kept_as_absent_is_found() {
        use crate::vfs::{self, Path as VfsPath};
        let host = HostDir::new("directory-made-at-absent");
        let mount = crate::mount::Mount::new(
            "/data",
            crate::filesystem::Filesystem::new(
                Bind::new(&host.0).expect("the host directory must open"),
            )
            .expect("the instance must stand"),
            crate::mount::Access::ReadWrite,
        )
        .expect("/data is a guest path");
        let root = VfsPath::root(mount.mnt());
        let cred = Arc::default();
        let before = vfs::vfs_fstatat(&cred, &root, "made", false).err();
        vfs::filename_mkdirat(&cred, &root, "made").expect("the directory must be made");
        let after = vfs::vfs_fstatat(&cred, &root, "made", false).map(|made| made.file_type);
        assert_eq!(
            (before, after),
            (Some(Errno::NotFound), Ok(FileType::Dir)),
            "vfs::filename_mkdirat at a name kept as absent must leave the next walk finding \
             the directory, as d_drop leaves a dentry nothing recorded on"
        );
    }

    // Nothing holds `x` between the two opens, so only a walk asking whether
    // the name it kept still stands finds the directory gone from beneath the
    // Mount, rather than following what it kept out through the moved one.
    // @behavior FS-161
    #[cfg(unix)]
    #[test]
    fn a_name_kept_for_the_next_walk_reaches_nothing_the_host_moved_out() {
        use crate::vfs::{self, OpenHow, Path as VfsPath};
        let host = HostDir::new("directory-kept-name");
        fs::create_dir_all(host.0.join("m/x")).expect("the host tree must be made");
        fs::create_dir(host.0.join("outside")).expect("the host tree must be made");
        fs::write(host.0.join("m/x/secret"), "s").expect("the host file must be written");
        let mount = crate::mount::Mount::new(
            "/data",
            crate::filesystem::Filesystem::new(
                Bind::new(host.0.join("m")).expect("the host directory must open"),
            )
            .expect("the instance must stand"),
            crate::mount::Access::Read,
        )
        .expect("/data is a guest path");
        let root = VfsPath::root(mount.mnt());
        let cred = crate::security::restrict_self(
            &crate::security::prepare_creds(&[], None),
            [&crate::grant::Grant::Mount(mount)],
        )
        .expect("every Mount stands");
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        let open = || vfs::kern_path::filp_open(&cred, &root, "x/secret", &read).err();
        let before = open();
        fs::rename(host.0.join("m/x"), host.0.join("outside/x")).expect("the host must move it");
        assert_eq!(
            (before, open()),
            (None, Some(Errno::NotFound)),
            "vfs::do_file_open through a name kept since the last walk, once the host moved it \
             out of the Mount, must answer ENOENT"
        );
    }

    // Another writer moves the name the Policy judges, then moves a refused
    // file onto where it went, between the judgement and the open, so only
    // telling what opened from what was judged keeps the open from reaching it.
    // @behavior FS-156
    #[test]
    fn an_open_reaches_only_the_entry_it_judged() {
        use crate::vfs::{self, OpenHow, Path as VfsPath};

        /// Runs what it holds once, as a Policy is asked, then allows it.
        struct RunsWhenAsked(std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>);

        impl crate::policy::Policy<crate::mount::MountRequest<'_>> for RunsWhenAsked {
            fn allows(&self, _request: &crate::mount::MountRequest<'_>) -> bool {
                let run = self.0.lock().expect("never poisoned").take();
                if let Some(run) = run {
                    run();
                }
                true
            }
        }

        let host = HostDir::new("directory-open-identity");
        for dir in ["public", "archive"] {
            fs::create_dir(host.0.join(dir)).expect("the host tree must be made");
        }
        fs::write(host.0.join("public/x"), "judged").expect("the host file must be written");
        fs::write(host.0.join("archive/secret"), "refused").expect("the host file must be written");
        let filesystem = crate::filesystem::Filesystem::new(
            Bind::new(&host.0).expect("the host directory must open"),
        )
        .expect("the instance must stand");
        let writer =
            crate::mount::Mount::new("/data", filesystem.clone(), crate::mount::Access::ReadWrite)
                .expect("/data is a guest path");
        let writer = VfsPath::root(writer.mnt());
        let swap = Box::new(move || {
            let cred = Arc::default();
            vfs::filename_renameat2(&cred, &writer, "public/x", &writer, "archive/x")
                .expect("the name must move");
            vfs::filename_renameat2(&cred, &writer, "archive/secret", &writer, "archive/x")
                .expect("the refused file must move onto it");
        });
        let mount = crate::mount::Mount::new("/data", filesystem, crate::mount::Access::Read)
            .expect("/data is a guest path")
            .with_policy(Arc::new(RunsWhenAsked(std::sync::Mutex::new(Some(swap)))));
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        let opened = vfs::kern_path::filp_open(
            &crate::security::restrict_self(
                &crate::security::prepare_creds(&[], None),
                [&crate::grant::Grant::Mount(mount.clone())],
            )
            .expect("every Mount stands"),
            &VfsPath::root(mount.mnt()),
            "public/x",
            &read,
        );
        assert_eq!(
            opened.err(),
            Some(Errno::NotFound),
            "vfs::do_file_open of a file another writer replaced after the Policy judged it must \
             answer ENOENT rather than open what stands there now"
        );
    }

    // Other walks push what the descriptor walked to out of the bound, so only
    // a descriptor keeping its own directory still reaches it once the host
    // moved it.
    // @behavior FS-152
    #[cfg(unix)]
    #[test]
    fn a_directory_held_open_keeps_its_host_directory_past_the_bound() {
        use crate::vfs::{self, OpenHow, Path as VfsPath};
        let host = HostDir::new("directory-held-past-bound");
        fs::create_dir_all(host.0.join("held")).expect("the host tree must be made");
        fs::write(host.0.join("held/f"), "x").expect("the host file must be written");
        let (bind, file) = nested_tree(&host, 100);
        let mount = crate::mount::Mount::new(
            "/data",
            crate::filesystem::Filesystem::new(bind).expect("the instance must stand"),
            crate::mount::Access::Read,
        )
        .expect("/data is a guest path");
        let root = VfsPath::root(mount.mnt());
        let cred = Arc::default();
        let directory = OpenHow {
            read: true,
            directory: true,
            ..OpenHow::default()
        };
        let Ok(held) = vfs::kern_path::filp_open(&cred, &root, "held", &directory) else {
            panic!("the directory must open");
        };
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        assert!(
            vfs::kern_path::filp_open(&cred, &root, &file, &read).is_ok(),
            "the deep file must open"
        );
        fs::rename(host.0.join("held"), host.0.join("moved")).expect("the host must move it");
        assert!(
            vfs::vfs_fstatat(&cred, held.path(), "f", false).is_ok(),
            "vfs::vfs_fstatat through a directory held open beneath a Bind, once a walk passed \
             the bound and the host moved it, must still reach the directory it opened"
        );
    }

    // The dentry the descriptor holds names the moved directory, so only a
    // Bind answering it stale keeps the removal of the new one from
    // killing it.
    // @behavior FS-135
    #[cfg(unix)]
    #[test]
    fn a_directory_remade_by_the_host_leaves_the_moved_ones_descriptor_alive() {
        use crate::mount::Mount;
        use crate::vfs::{self, OpenHow};
        let host = HostDir::new("directory-remade");
        fs::create_dir_all(host.0.join("a")).expect("the host directory must be made");
        let filesystem = crate::filesystem::Filesystem::new(
            Bind::new(&host.0).expect("the host directory must open"),
        )
        .expect("the instance must stand");
        let mount = Mount::new("/data", filesystem, crate::mount::Access::ReadWrite)
            .expect("/data is a guest path");
        let root = vfs::Path::root(mount.mnt());
        let how = OpenHow {
            read: true,
            directory: true,
            ..OpenHow::default()
        };
        let Ok(opened) = vfs::kern_path::filp_open(&Arc::default(), &root, "a", &how) else {
            panic!("the directory must open");
        };
        let held = opened.path();
        fs::rename(host.0.join("a"), host.0.join("moved")).expect("the host must move it");
        fs::create_dir(host.0.join("a")).expect("the host must remake it");
        vfs::filename_rmdir(&Arc::default(), &root, "a").expect("the new directory must go");
        assert_eq!(
            (
                vfs::filename_mkdirat(&Arc::default(),held, "made"),
                host.0.join("moved/made").is_dir()
            ),
            (Ok(()), true),
            "vfs::filename_mkdirat through a Bind directory the host moved away, once vfs::filename_rmdir \
             removed the one remade at its path, must make the directory in the moved one"
        );
    }

    // A Windows host refuses to move a directory a process holds open.
    // @behavior FS-225
    #[cfg(unix)]
    #[test]
    fn a_bind_reads_the_directory_standing_where_it_was_made() {
        use crate::mount::Mount;
        use crate::vfs::{self, OpenHow};
        let host = HostDir::new("directory-made-over");
        let (made, moved) = (host.0.join("root"), host.0.join("moved"));
        fs::create_dir_all(made.join("d0")).expect("the host directory must be made");
        fs::write(made.join("d0/note.txt"), "hello").expect("the host file must be written");
        let filesystem =
            crate::filesystem::Filesystem::new(Bind::new(&made).expect("the root must open"))
                .expect("the instance must stand");
        let mount = Mount::new("/data", filesystem, crate::mount::Access::Read)
            .expect("/data is a guest path");
        fs::rename(&made, &moved).expect("the host must move it");
        fs::create_dir_all(made.join("d0")).expect("the host must make another");
        fs::write(made.join("d0/note.txt"), "other").expect("the other file must be written");
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        let root = vfs::Path::root(mount.mnt());
        let mut note = vfs::kern_path::filp_open(&Arc::default(), &root, "d0/note.txt", &read)
            .unwrap_or_else(|err| panic!("the note must open, got {err:?}"));
        let mut text = [0; 5];
        let read = note.read(&mut text);
        assert_eq!(
            (read, &text),
            (Ok(5), b"hello"),
            "a file read through a Bind whose host directory was moved away and replaced by \
             another must read the directory the Bind was made over"
        );
    }

    /// A Policy refusing everything beneath `/data/refused`.
    #[cfg(unix)]
    struct RefusesRefused;

    #[cfg(unix)]
    impl crate::policy::Policy<crate::mount::MountRequest<'_>> for RefusesRefused {
        fn allows(&self, request: &crate::mount::MountRequest<'_>) -> bool {
            !request.path.starts_with("/data/refused")
        }
    }

    // The guest's descriptor of `a/d` keeps `a`'s dentry, and the host
    // directory a walk opened for it, so only a dentry the Bind answers
    // stale once the host moved `a` keeps a later walk through `a` from
    // reaching the moved directory while the Policy judges `a`.
    // @behavior FS-136
    #[cfg(unix)]
    #[test]
    fn a_walk_through_a_held_directory_the_host_moved_reaches_nothing_the_policy_refuses() {
        use crate::mount::Mount;
        use crate::vfs::{self, OpenHow};
        let host = HostDir::new("directory-held-ancestor");
        fs::create_dir_all(host.0.join("a/d")).expect("the host tree must be made");
        fs::create_dir_all(host.0.join("refused")).expect("the host tree must be made");
        fs::write(host.0.join("a/d/secret"), "s").expect("the host file must be written");
        let filesystem = crate::filesystem::Filesystem::new(
            Bind::new(&host.0).expect("the host directory must open"),
        )
        .expect("the instance must stand");
        let mount = Mount::new("/data", filesystem, crate::mount::Access::Read)
            .expect("/data is a guest path")
            .with_policy(Arc::new(RefusesRefused));
        let root = vfs::Path::root(mount.mnt());
        let cred = crate::security::restrict_self(
            &crate::security::prepare_creds(&[], None),
            [&crate::grant::Grant::Mount(mount)],
        )
        .expect("every Mount stands");
        let directory = OpenHow {
            read: true,
            directory: true,
            ..OpenHow::default()
        };
        let Ok(_held) = vfs::kern_path::filp_open(&cred, &root, "a/d", &directory) else {
            panic!("a/d must open");
        };
        fs::rename(host.0.join("a"), host.0.join("refused/a")).expect("the host must move a");
        fs::create_dir(host.0.join("a")).expect("the host must remake a");
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        assert_eq!(
            vfs::kern_path::filp_open(&cred, &root, "a/d/secret", &read).err(),
            Some(Errno::NotFound),
            "vfs::do_file_open beneath a Bind Mount with a Policy, through a directory the host moved \
             beneath a refused path while a descriptor beneath it was held, must answer NotFound"
        );
    }

    /// The roots of a Tmpfs, a Bind, and an Overlay, each holding a five byte
    /// `f`, by name.
    fn each_holding_five_bytes(host: &HostDir) -> [(&'static str, crate::vfs::Path); 3] {
        use crate::filesystem::Filesystem;
        use crate::filesystem::{Overlay, Tmpfs};
        use crate::mount::{Access, Mount};
        fs::write(host.0.join("f"), "hello").expect("the host file must be written");
        let tmpfs = || [("f", "hello")].into_iter().collect::<Tmpfs>();
        let overlay = Overlay::new(
            vec![Filesystem::new(tmpfs()).expect("the instance must stand")],
            Some(Filesystem::new(Tmpfs::new()).expect("the instance must stand")),
        )
        .expect("the Overlay must stack");
        let root = |filesystem: Arc<dyn FileSystemType>| {
            let mount = Mount::new(
                "/data",
                Filesystem::new(filesystem).expect("the instance must stand"),
                Access::ReadWrite,
            )
            .expect("/data is a guest path");
            crate::vfs::Path::root(mount.mnt())
        };
        [
            ("Tmpfs", root(Arc::new(tmpfs()))),
            (
                "Bind",
                root(Arc::new(
                    Bind::new(&host.0).expect("the host directory must open"),
                )),
            ),
            ("Overlay", root(Arc::new(overlay))),
        ]
    }

    // @behavior FS-141
    #[test]
    fn a_file_removed_while_open_still_reports_itself() {
        use crate::vfs::{self, OpenHow};
        let host = HostDir::new("directory-removed-open");
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        for (name, root) in each_holding_five_bytes(&host) {
            let Ok(mut file) = vfs::kern_path::filp_open(&Arc::default(), &root, "f", &read) else {
                panic!("{name}'s f must open");
            };
            vfs::filename_unlinkat(&Arc::default(), &root, "f").expect("the name must go");
            let mut buf = [0; 5];
            assert_eq!(
                (
                    file.getattr().map(|found| found.size).ok(),
                    file.pread(&mut buf, 0),
                    &buf
                ),
                (Some(5), Ok(5), b"hello"),
                "a stat and a read of an open file on a {name} whose name was removed must \
                 answer what it holds"
            );
        }
    }

    // @behavior FS-142
    #[test]
    fn a_file_removed_while_open_can_still_be_sized() {
        use crate::vfs::{self, OpenHow};
        let host = HostDir::new("directory-removed-sized");
        let write = OpenHow {
            write: true,
            ..OpenHow::default()
        };
        for (name, root) in each_holding_five_bytes(&host) {
            let Ok(mut file) = vfs::kern_path::filp_open(&Arc::default(), &root, "f", &write)
            else {
                panic!("{name}'s f must open");
            };
            vfs::filename_unlinkat(&Arc::default(), &root, "f").expect("the name must go");
            assert_eq!(
                (
                    file.truncate(2),
                    file.getattr().map(|found| found.size).ok()
                ),
                (Ok(()), Some(2)),
                "a truncate of an open file on a {name} whose name was removed must size what it \
                 holds"
            );
        }
    }

    // A dentry the host replaced is dropped by its identity, so the path
    // reaches the new file while the open one keeps its own descriptor.
    // @behavior FS-143
    #[test]
    fn a_file_replaced_while_open_answers_apart_from_its_path() {
        use crate::vfs::{self, OpenHow};
        let host = HostDir::new("directory-replaced-open");
        let [_, (_, root), _] = each_holding_five_bytes(&host);
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        let Ok(file) = vfs::kern_path::filp_open(&Arc::default(), &root, "f", &read) else {
            panic!("f must open");
        };
        fs::rename(host.0.join("f"), host.0.join("aside")).expect("the host must move f");
        fs::write(host.0.join("f"), "longer!").expect("the host must remake f");
        assert_eq!(
            (
                vfs::vfs_fstatat(&Arc::default(), &root, "f", true)
                    .map(|found| found.size)
                    .ok(),
                file.getattr().map(|found| found.size).ok()
            ),
            (Some(7), Some(5)),
            "a stat of a path the host replaced under an open file must answer the new file, and \
             a stat of the open file the one it holds"
        );
    }

    // The guest's descriptor of `a` keeps the Overlay's dentry and the
    // Bind's, whose host directory the host then moved aside; only the
    // Overlay asking the Bind's dentry drops its own for the `a` remade there.
    // @behavior FS-139
    #[cfg(unix)]
    #[test]
    fn an_overlay_takes_afresh_a_name_its_bind_layer_no_longer_holds() {
        use crate::filesystem::Filesystem;
        use crate::filesystem::{Overlay, Tmpfs};
        use crate::mount::{Access, Mount};
        use crate::vfs::{self, OpenHow};
        let host = HostDir::new("directory-overlay-replaced");
        fs::create_dir(host.0.join("a")).expect("the host directory must be made");
        let lower = Filesystem::new(Bind::new(&host.0).expect("the host directory must open"))
            .expect("the instance must stand");
        let upper = Filesystem::new(Tmpfs::new()).expect("the instance must stand");
        let overlay = Overlay::new(vec![lower], Some(upper)).expect("the Overlay must stack");
        let mount = Mount::new(
            "/data",
            Filesystem::new(overlay).expect("the instance must stand"),
            Access::Read,
        )
        .expect("/data is a guest path");
        let root = vfs::Path::root(mount.mnt());
        let directory = OpenHow {
            read: true,
            directory: true,
            ..OpenHow::default()
        };
        let Ok(_held) = vfs::kern_path::filp_open(&Arc::default(), &root, "a", &directory) else {
            panic!("a must open");
        };
        fs::rename(host.0.join("a"), host.0.join("aside")).expect("the host must move a");
        fs::create_dir(host.0.join("a")).expect("the host must remake a");
        fs::write(host.0.join("a/f"), "new").expect("the host file must be written");
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        let Ok(mut file) = vfs::kern_path::filp_open(&Arc::default(), &root, "a/f", &read) else {
            panic!("a/f must open through the directory the host remade");
        };
        let mut buf = [0; 3];
        assert_eq!(
            (file.pread(&mut buf, 0), &buf),
            (Ok(3), b"new"),
            "vfs::do_file_open through an Overlay over a Bind whose host replaced a directory \
             a descriptor holds must read the file standing there now"
        );
    }

    // The host took the directory after the name was found, so only the open
    // asking the host answers that it is gone, rather than a descriptor that
    // fails at its first use.
    // @behavior FS-166
    #[test]
    fn a_directory_that_cannot_open_answers_why() {
        let host = HostDir::new("directory-gone-before-open");
        fs::create_dir_all(host.0.join("a")).expect("the host directory must be made");
        let filesystem = crate::filesystem::Filesystem::new(
            Bind::new(&host.0).expect("the host directory must open"),
        )
        .expect("the instance must stand");
        let dentries = filesystem.dentries();
        let root = filesystem.root().expect(crate::vfs::MADE_ROOT).clone();
        let dir = dentries
            .alloc_parallel(&root, "a")
            .expect("no other walk holds the name");
        dir.lookup_inode(&filesystem, &root)
            .expect("the name must be found");
        fs::remove_dir(host.0.join("a")).expect("the host must remove it");
        let answer = dir
            .inode_ops()
            .expect("the name records its directory")
            .open(&dir, &OpenHow::default());
        assert_eq!(
            answer.err(),
            Some(Errno::NotFound),
            "InodeOperations::open of a Bind's directory the host removed must answer ENOENT"
        );
    }

    // A walk finds what stands at the names now, so only comparing it with what
    // the dentry recorded keeps another directory from answering for it.
    // @behavior FS-167
    #[cfg(unix)]
    #[test]
    fn a_directory_the_host_replaced_is_not_walked_to_in_its_place() {
        let host = HostDir::new("directory-replaced-before-walk");
        fs::create_dir_all(host.0.join("a")).expect("the host directory must be made");
        let filesystem = crate::filesystem::Filesystem::new(
            Bind::new(&host.0).expect("the host directory must open"),
        )
        .expect("the instance must stand");
        let dentries = filesystem.dentries();
        let root = filesystem.root().expect(crate::vfs::MADE_ROOT).clone();
        let dir = dentries
            .alloc_parallel(&root, "a")
            .expect("no other walk holds the name");
        dir.lookup_inode(&filesystem, &root)
            .expect("the name must be found");
        fs::rename(host.0.join("a"), host.0.join("moved")).expect("the host must move it");
        fs::create_dir(host.0.join("a")).expect("the host must make another");
        assert_eq!(
            dir.getattr().err(),
            Some(Errno::NotFound),
            "InodeOperations::getattr of a Bind directory the host replaced must answer ENOENT \
             rather than what stands there now"
        );
    }

    // A host's own rename takes no such flag, so only the refusal keeps a
    // call asking for one from moving the file as a plain rename would.
    // @behavior FS-163
    #[test]
    fn a_filesystem_taking_no_rename_flag_refuses_one() {
        let host = HostDir::new("directory-rename-flag");
        fs::write(host.0.join("a"), "a").expect("the host file must be written");
        let filesystem = crate::filesystem::Filesystem::new(
            Bind::new(&host.0).expect("the host directory must open"),
        )
        .expect("the instance must stand");
        let dentries = filesystem.dentries();
        let root = filesystem.root().expect(crate::vfs::MADE_ROOT).clone();
        let dir = root.inode().expect("the root stands").ops().clone();
        let at = |name| {
            dentries
                .alloc_parallel(&root, name)
                .expect("no other walk holds the name")
        };
        let answer = dir.rename(
            &at("a"),
            dir.as_ref(),
            &at("b"),
            Some(RenameFlag::NoReplace),
        );
        assert_eq!(
            (answer, host.0.join("a").exists()),
            (Err(Errno::InvalidInput), true),
            "InodeOperations::rename of a Bind asked for a flag must answer EINVAL and move \
             nothing"
        );
    }

    // A directory a Bind has named but not opened yet is walked to by the
    // names its dentry stands at when first asked, so a move the dentry
    // followed meanwhile leads to it, as 9p's walk reads them then.
    #[test]
    fn a_directory_named_before_a_move_opens_where_its_dentry_went() {
        let host = HostDir::new("directory-named-then-moved");
        fs::create_dir_all(host.0.join("a")).expect("the host directory must be made");
        fs::write(host.0.join("a/note"), "n").expect("the host file must be written");
        let filesystem = crate::filesystem::Filesystem::new(
            Bind::new(&host.0).expect("the host directory must open"),
        )
        .expect("the instance must stand");
        let dentries = filesystem.dentries();
        let root = filesystem.root().expect(crate::vfs::MADE_ROOT).clone();
        let at = |dir: &Arc<Dentry>, name| {
            dentries
                .alloc_parallel(dir, name)
                .expect("no other walk holds the name")
        };
        let a = at(&root, "a");
        fs::rename(host.0.join("a"), host.0.join("x")).expect("the host must move it");
        dentries.move_dentry(&a, &at(&root, "x"));
        let note = at(&a, "note");
        assert!(
            matches!(
                root.inode().expect("the root stands").ops().lookup(&note),
                Ok(Lookup::Found(inode)) if inode.file_type() == FileType::RegFile
            ),
            "a name looked up through Bind in a directory not yet opened, once its dentry moved \
             with it, must be found where the dentry stands"
        );
    }

    /// A host directory of the test's own holding the FIFO `pipe`.
    #[cfg(unix)]
    fn make_fifo_host(name: &str) -> HostDir {
        let host = HostDir::new(&format!("directory-{name}"));
        let made = std::process::Command::new("mkfifo")
            .arg(host.0.join("pipe"))
            .status()
            .expect("mkfifo must run");
        assert!(made.success(), "the FIFO must be made");
        host
    }

    // Opening the FIFO with no writer would wait for one, so only an open
    // refused before it waits answers within the deadline; `/dev/null`
    // is a device every unix host holds.
    // @behavior FS-090
    #[cfg(unix)]
    #[test]
    fn a_directory_opens_only_a_file_or_a_directory() {
        let host = make_fifo_host("fifo-open");
        let fifo = bind_host(&host.0);
        let devices = bind_host("/dev");
        let (sender, answered) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let read = OpenHow {
                read: true,
                ..OpenHow::default()
            };
            let _ = sender.send([
                fifo.open("pipe", &read).err(),
                devices.open("null", &read).err(),
            ]);
        });
        assert_eq!(
            answered.recv_timeout(crate::sched::testing::MAX_WAIT),
            Ok([Some(Errno::PermissionDenied), Some(Errno::PermissionDenied)]),
            "a FIFO and a device opened through Bind::open must be refused as permission \
             denied without waiting"
        );
    }

    // The host reports each open of an entry to a watch on its directory, and
    // an open by O_PATH opens nothing, so a refusal it reports no open for
    // never acted on the entry.
    // @behavior FS-208
    #[cfg(target_os = "linux")]
    #[test]
    fn an_entry_refused_as_no_file_is_never_opened() {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

        let host = make_fifo_host("fifo-never-opened");
        let dir = Dir::open_ambient_dir(&host.0, cap_std::ambient_authority())
            .expect("the host directory must open");
        // SAFETY: inotify_init1 answers a descriptor nothing else owns, or -1.
        let watch = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        assert!(watch >= 0, "the host must give an inotify descriptor");
        // SAFETY: `watch` was just made and is owned here alone.
        let watch = unsafe { OwnedFd::from_raw_fd(watch) };
        let path = std::ffi::CString::new(host.0.as_os_str().as_encoded_bytes())
            .expect("the host path holds no NUL");
        // SAFETY: `path` is NUL-terminated and outlives the call.
        let added =
            unsafe { libc::inotify_add_watch(watch.as_raw_fd(), path.as_ptr(), libc::IN_OPEN) };
        assert!(added >= 0, "the host directory must be watched");
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        let refused = open_in(&dir, "pipe", &read, false).err();
        let mut events = [0u8; 256];
        // SAFETY: `events` is writable for its whole length.
        let reported =
            unsafe { libc::read(watch.as_raw_fd(), events.as_mut_ptr().cast(), events.len()) };
        assert_eq!(
            (refused, reported),
            (Some(Errno::PermissionDenied), -1),
            "a FIFO a Bind is asked to open must be refused as permission denied with no open \
             of it reported to a watch on its host directory"
        );
    }

    // @behavior FS-091
    #[cfg(unix)]
    #[test]
    fn a_directory_reports_a_fifo_as_one() {
        let host = make_fifo_host("fifo-type");
        let directory = bind_host(&host.0);
        let listed: Vec<_> = directory
            .iterate_dir()
            .expect("the directory must list")
            .into_iter()
            .map(|entry| entry.file_type)
            .collect();
        assert_eq!(
            (
                directory.vfs_lstat("pipe").map(|stat| stat.file_type),
                listed
            ),
            (Ok(FileType::Fifo), vec![FileType::Fifo]),
            "a FIFO beneath a Bind, looked up and listed through the VFS, must answer a FIFO"
        );
    }

    // `/dev/null` stands on every unix host, and a socket needs only its file
    // to stand here, so neither is opened.
    // @behavior FS-144
    #[cfg(unix)]
    #[test]
    fn a_directory_reports_the_kind_its_host_gives_a_special_file() {
        let host = HostDir::new("directory-special");
        let _socket = std::os::unix::net::UnixListener::bind(host.0.join("sock"))
            .expect("the socket must be bound");
        let kind = |directory: KernPath, name| directory.vfs_lstat(name).map(|stat| stat.file_type);
        assert_eq!(
            (
                kind(bind_host(&host.0), "sock"),
                kind(bind_host("/dev"), "null"),
            ),
            (Ok(FileType::Sock), Ok(FileType::Chrdev)),
            "vfs_lstat of a socket and of /dev/null must answer the kind the host \
             gives each"
        );
    }

    // @behavior FS-005
    #[test]
    fn a_directory_serves_the_files_of_its_host_directory() {
        let host = HostDir::new("directory-serves");
        fs::write(host.0.join("data.csv"), "a,b").expect("the host file must be written");

        let directory = bind_host(&host.0);
        let mut file = directory
            .open(
                "data.csv",
                &OpenHow {
                    read: true,
                    ..OpenHow::default()
                },
            )
            .expect("the host file must open");
        let mut buf = [0; 16];
        let read = file
            .read_iter(&mut Kiocb::new(0), &mut buf)
            .expect("the host file must read");
        assert_eq!(
            &buf[..read],
            b"a,b",
            "a host file read through a Bind's open must read back its content"
        );
    }

    // @behavior FS-006
    #[test]
    fn a_directory_writes_into_its_host_directory() {
        let host = HostDir::new("directory-writes");
        let directory = bind_host(&host.0);
        directory
            .open_or_create(
                "out.txt",
                &OpenHow {
                    write: true,
                    ..OpenHow::default()
                },
            )
            .expect("a new file must be created")
            .write_iter(&mut Kiocb::new(0), b"written")
            .expect("the write must land");
        assert_eq!(
            fs::read(host.0.join("out.txt")).expect("the host file must exist"),
            b"written",
            "a file created through a Bind's open must land in the host directory"
        );
    }

    // No host here names a file by more than 64 bits, so the index such a
    // volume answers is handed over as ReFS documents it.
    // @behavior FS-242
    #[test]
    fn a_file_index_of_every_bit_set_names_no_identity() {
        assert_eq!(
            (super::file_index_to_ino(u64::MAX), super::file_index_to_ino(u64::MAX - 1), super::file_index_to_ino(7)),
            (0, u64::MAX - 1, 7),
            "a Bind on Windows must report no identity for a file index of every bit set, the value \
             ReFS answers for a file 64 bits cannot name, and each other index as itself"
        );
    }

    // The host file exists beneath `d`, so only the refusal can keep the
    // open from reaching it.
    // @behavior FS-029
    #[cfg(windows)]
    #[test]
    fn a_directory_on_windows_refuses_a_name_holding_a_backslash() {
        let host = HostDir::new("directory-backslash");
        fs::create_dir_all(host.0.join("d")).expect("the host directory must be created");
        fs::write(host.0.join("d").join("f"), "x").expect("the host file must be written");
        let directory = bind_host(&host.0);
        assert!(
            matches!(
                directory.open(r"d\f", &OpenHow::default()),
                Err(Errno::InvalidInput)
            ),
            "a path holding a backslash opened through a Bind on Windows must be refused as \
             invalid input"
        );
    }

    // @behavior FS-153
    #[cfg(windows)]
    #[test]
    fn a_directory_on_windows_refuses_a_name_it_reads_as_another() {
        let host = HostDir::new("directory-aliases");
        fs::write(host.0.join("secret"), "x").expect("the host file must be written");
        let directory = bind_host(&host.0);
        assert!(
            ["secret.", "secret:stream", "CON"]
                .iter()
                .all(|name| matches!(
                    directory.open(name, &OpenHow::default()),
                    Err(Errno::InvalidInput)
                )),
            "a name Windows reads as another, opened through a Bind on Windows, must be refused \
             as invalid input"
        );
    }

    // The host answers ENAMETOOLONG, which only a mapping naming it keeps
    // from reaching the guest as an EIO.
    // @behavior FS-065
    #[test]
    fn a_directory_answers_a_host_failure_as_the_error_naming_it() {
        let host = HostDir::new("directory-names");
        let directory = bind_host(&host.0);
        let created = directory.open_or_create(
            &"x".repeat(300),
            &OpenHow {
                write: true,
                ..OpenHow::default()
            },
        );
        assert_eq!(
            created.map(drop),
            Err(Errno::InvalidFilename),
            "a name past the host's limit created through Bind::open must fail as \
             InvalidFilename, not as an unnamed failure"
        );
    }

    // Which offset a host refuses depends on its filesystem: tmpfs, XFS and
    // overlay keep files up to `i64::MAX`. The host's own EFBIG, 27 on Linux
    // and macOS alike and `ERROR_FILE_TOO_LARGE` on Windows, is what the Bind
    // must name.
    // @behavior FS-068
    #[test]
    fn a_directory_answers_a_host_file_too_large_as_too_large() {
        let too_large = if cfg!(windows) { 223 } else { 27 };
        assert_eq!(
            to_error(io::Error::from_raw_os_error(too_large)),
            Errno::FileTooLarge,
            "a host EFBIG through Bind's error mapping must fail as FileTooLarge, \
             not as an unnamed failure"
        );
    }

    // A host out of descriptors cannot be staged without starving the test
    // process, so the host's own EMFILE, 24 on Linux and macOS alike, is what
    // the Bind must name.
    // @behavior FS-209
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_directory_answers_a_host_out_of_descriptors_as_too_many_open_files() {
        assert_eq!(
            to_error(io::Error::from_raw_os_error(24)),
            Errno::TooManyOpenFiles,
            "a host EMFILE through a Bind must fail as too many open files, as a host \
             socket's does, not as an unnamed failure"
        );
    }

    // A host refusal Rust folds into another kind is staged by its errno, as
    // an unlink in another user's sticky directory needs a second user.
    // @behavior FS-210
    #[cfg(unix)]
    #[test]
    fn a_directory_answers_a_host_refusal_by_the_errno_it_holds() {
        use rustix::io::Errno as HostErrno;
        let answers = [
            HostErrno::PERM,
            HostErrno::LOOP,
            HostErrno::BADF,
            HostErrno::OVERFLOW,
            HostErrno::NODEV,
            HostErrno::STALE,
            HostErrno::ILSEQ,
            HostErrno::NOTSUP,
            HostErrno::OPNOTSUPP,
        ]
        .map(|errno| to_error(io::Error::from_raw_os_error(errno.raw_os_error())));
        assert_eq!(
            answers,
            [
                Errno::NotPermitted,
                Errno::FilesystemLoop,
                Errno::BadDescriptor,
                Errno::ValueTooLarge,
                Errno::NoSuchDevice,
                Errno::StaleNetworkFileHandle,
                Errno::IllegalSequence,
                Errno::Unsupported,
                Errno::Unsupported,
            ],
            "a host EPERM, ELOOP, EBADF, EOVERFLOW, ENODEV, ESTALE, EILSEQ, ENOTSUP, or \
             EOPNOTSUPP through a Bind must fail under that same name, as Linux answers it, \
             not as permission denied or an unnamed failure"
        );
    }

    // A quota, a file's link count, and a running program cannot be staged
    // on every host, so the host's own errno stands for each.
    // @behavior FS-212
    #[cfg(unix)]
    #[test]
    fn a_directory_answers_a_host_out_of_quota_links_or_a_busy_program_by_name() {
        use rustix::io::Errno as HostErrno;
        let answers = [HostErrno::DQUOT, HostErrno::MLINK, HostErrno::TXTBSY]
            .map(|errno| to_error(io::Error::from_raw_os_error(errno.raw_os_error())));
        assert_eq!(
            answers,
            [
                Errno::QuotaExceeded,
                Errno::TooManyLinks,
                Errno::ExecutableFileBusy,
            ],
            "a host EDQUOT, EMLINK, or ETXTBSY through a Bind must fail under that same name, \
             as Linux answers it, not as an unnamed failure"
        );
    }

    // Another process holding the file open is staged by its Win32 code.
    // @behavior FS-211
    #[cfg(windows)]
    #[test]
    fn a_directory_answers_a_host_file_held_without_sharing_as_permission_denied() {
        let held = windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION.cast_signed();
        assert_eq!(
            to_error(io::Error::from_raw_os_error(held)),
            Errno::PermissionDenied,
            "a Windows host file another process holds without sharing must fail through a \
             Bind as permission denied, as wasmtime-wasi answers it, not as an unnamed failure"
        );
    }

    // A host down reaches a Bind only on a network filesystem, so the host's
    // own EHOSTDOWN stands for it here.
    #[cfg(unix)]
    #[test]
    fn a_directory_answers_a_host_down_as_ehostdown() {
        let down = io::Error::from_raw_os_error(rustix::io::Errno::HOSTDOWN.raw_os_error());
        assert_eq!(
            to_error(down),
            Errno::HostDown,
            "a host EHOSTDOWN through a Bind must fail as EHOSTDOWN, as Linux hands a network \
             filesystem's failure on, not as the unreachable host a socket's WASI code reads"
        );
    }

    // A Bind's root is the directory cap-std opened for its path alone on Linux,
    // so a sync of the descriptor it holds would answer EBADF only there.
    // @behavior FS-171
    #[test]
    fn a_binds_root_syncs() {
        let host = HostDir::new("directory-sync-root");
        let mount = crate::mount::Mount::new(
            "/data",
            Filesystem::new(Bind::new(&host.0).expect("the host directory must open"))
                .expect("the instance must stand"),
            crate::mount::Access::Read,
        )
        .expect("/data is a guest path");
        let Ok(mut root) = crate::vfs::File::root(mount.mnt(), &Arc::default()) else {
            panic!("the root must open");
        };
        assert_eq!(
            root.fsync(false),
            Ok(()),
            "File::fsync of a Bind's root must succeed, as Linux syncs a directory"
        );
    }

    // A rename moves a name out from under `openat2` only within a race, which
    // the Linux baseline meets at times and no test can stage, so the answer the
    // refusal reaches is held here.
    // @behavior FS-191
    #[test]
    fn a_name_carried_out_as_it_is_opened_answers_not_found() {
        let refused = io::Error::new(io::ErrorKind::PermissionDenied, "a path led outside");
        assert_eq!(
            to_error(refused),
            Errno::NotFound,
            "cap-std's refusal of a single name leading out of a Bind's directory must answer \
             ENOENT, as a move carried it away"
        );
    }

    // Eviction leaves a walk to reach a directory from one far above it, so only
    // a path past what the host takes in one call shows it goes on by name.
    // @behavior FS-190
    #[test]
    fn a_directory_past_the_hosts_path_limit_is_reached() {
        let host = HostDir::new("directory-past-path-max");
        let top = Dir::open_ambient_dir(&host.0, ambient_authority()).expect("the host directory");
        let names = vec!["n".repeat(200); 30];
        let deepest = names
            .iter()
            .fold(top.try_clone().expect("a second handle"), |at, name| {
                at.create_dir(name)
                    .expect("the host directory must be made");
                at.open_dir(name).expect("the host directory must open")
            });
        deepest
            .write("key", "x")
            .expect("the host file must be written");
        let reached = walk::walk(&top, &names).map(|dir| dir.exists("key"));
        assert_eq!(
            reached.ok(),
            Some(true),
            "a Bind's walk to a directory 6000 bytes beneath the one it holds must reach it, past \
             what the host takes in one call"
        );
    }

    // Root reads anything, so a host letting this one be read has nothing to
    // show. Linux reaches a directory for its path alone, so only asking to read
    // it there makes the host answer; macOS answers on any open.
    // @behavior FS-189
    #[cfg(unix)]
    #[test]
    fn a_directory_the_host_lets_no_one_read_refuses_an_open_to_read() {
        use std::os::unix::fs::PermissionsExt;

        let host = HostDir::new("directory-unreadable");
        let dir = host.0.join("sealed");
        fs::create_dir(&dir).expect("the host directory must be made");
        let mode = |mode| fs::Permissions::from_mode(mode);
        fs::set_permissions(&dir, mode(0o000)).expect("the host directory's mode must be set");
        let enforced = fs::read_dir(&dir).is_err();
        let mount = crate::mount::Mount::new(
            "/data",
            Filesystem::new(Bind::new(&host.0).expect("the host directory must open"))
                .expect("the instance must stand"),
            crate::mount::Access::Read,
        )
        .expect("/data is a guest path");
        let root = crate::vfs::Path::root(mount.mnt());
        let how = crate::vfs::OpenHow {
            read: true,
            directory: true,
            ..Default::default()
        };
        let answer = crate::vfs::kern_path::filp_open(&Arc::default(), &root, "sealed", &how).err();
        fs::set_permissions(&dir, mode(0o755)).expect("the host directory's mode must be restored");
        if enforced {
            assert_eq!(
                answer,
                Some(Errno::PermissionDenied),
                "vfs::do_file_open to read a host directory no one may read must answer EACCES"
            );
        }
    }

    // Linux holds a directory for its path alone, so only asking the host to
    // read it refuses one no one may read; macOS refuses it on any open. Root
    // reads anything, so only another user sees the refusal.
    // @behavior FS-200
    #[cfg(unix)]
    #[test]
    fn a_bind_of_a_directory_the_host_lets_no_one_read_is_refused() {
        use std::os::unix::fs::PermissionsExt;

        let host = HostDir::new("directory-unreadable-root");
        let mode = |mode| fs::Permissions::from_mode(mode);
        fs::set_permissions(&host.0, mode(0o100)).expect("the host directory's mode must be set");
        let enforced = fs::read_dir(&host.0).is_err();
        let answer = Bind::new(&host.0).err().map(|err| err.kind());
        fs::set_permissions(&host.0, mode(0o755))
            .expect("the host directory's mode must be restored");
        if enforced {
            assert_eq!(
                answer,
                Some(io::ErrorKind::PermissionDenied),
                "Bind::new of a host directory no one may read must be refused as permission denied"
            );
        }
    }

    // macOS has no open for a directory's path alone. Root reads anything, so
    // only a walk run as another user sees the difference.
    // @behavior FS-172
    #[cfg(target_os = "linux")]
    #[test]
    fn a_directory_a_host_lets_be_searched_reports_itself() {
        use std::os::unix::fs::PermissionsExt;

        let host = HostDir::new("directory-search-only");
        fs::create_dir(host.0.join("searched")).expect("the host directory must be made");
        let mode = |mode| fs::Permissions::from_mode(mode);
        fs::set_permissions(host.0.join("searched"), mode(0o111))
            .expect("the host directory's mode must be set");
        let mount = crate::mount::Mount::new(
            "/data",
            Filesystem::new(Bind::new(&host.0).expect("the host directory must open"))
                .expect("the instance must stand"),
            crate::mount::Access::Read,
        )
        .expect("/data is a guest path");
        let root = crate::vfs::Path::root(mount.mnt());
        let found = crate::vfs::vfs_fstatat(&Arc::default(), &root, "searched", false);
        fs::set_permissions(host.0.join("searched"), mode(0o755))
            .expect("the host directory's mode must be restored");
        assert_eq!(
            found.map(|metadata| metadata.file_type),
            Ok(FileType::Dir),
            "vfs::vfs_fstatat of a host directory only searchable must report it, as Linux's stat \
             needs no read permission on it"
        );
    }

    // A host that folds case answers `A` with the entry stored as `a`, so the
    // VFS finds one entry on both sides; only a host that folds witnesses it.
    // @behavior FS-205
    #[test]
    fn a_rename_to_another_spelling_of_one_name_changes_nothing() {
        let host = HostDir::new("directory-case-only-rename");
        fs::write(host.0.join("a"), "x").expect("the host file must be written");
        if !host.0.join("A").exists() {
            return;
        }
        let mount = crate::mount::Mount::new(
            "/data",
            Filesystem::new(Bind::new(&host.0).expect("the host directory must open"))
                .expect("the instance must stand"),
            crate::mount::Access::ReadWrite,
        )
        .expect("/data is a guest path");
        let root = crate::vfs::Path::root(mount.mnt());
        let renamed = crate::vfs::filename_renameat2(&Arc::default(), &root, "a", &root, "A");
        let stored: Vec<_> = fs::read_dir(&host.0)
            .expect("the host directory must list")
            .map(|entry| entry.expect("the entry must read").file_name())
            .collect();
        assert_eq!(
            (renamed, stored),
            (Ok(()), vec![std::ffi::OsString::from("a")]),
            "a rename of `a` to `A` on a Bind of a host that folds case must succeed and leave \
             `a` spelled as it was, since both spellings name one entry"
        );
    }

    // Linux walks a directory it may only search, so a stat through one
    // succeeds there; the Bind reads the directory to learn the name's
    // spelling, which the mode refuses. Root reads anything, so only another
    // user sees the refusal.
    // @behavior FS-202
    #[cfg(unix)]
    #[test]
    fn a_name_beneath_a_directory_the_host_lets_only_be_searched_is_refused() {
        use std::os::unix::fs::PermissionsExt;

        let host = HostDir::new("directory-search-only-name");
        fs::create_dir(host.0.join("searched")).expect("the host directory must be made");
        fs::write(host.0.join("searched/x"), "x").expect("the host file must be written");
        let mode = |mode| fs::Permissions::from_mode(mode);
        fs::set_permissions(host.0.join("searched"), mode(0o111))
            .expect("the host directory's mode must be set");
        let enforced = fs::read_dir(host.0.join("searched")).is_err();
        let mount = crate::mount::Mount::new(
            "/data",
            Filesystem::new(Bind::new(&host.0).expect("the host directory must open"))
                .expect("the instance must stand"),
            crate::mount::Access::Read,
        )
        .expect("/data is a guest path");
        let root = crate::vfs::Path::root(mount.mnt());
        let found = crate::vfs::vfs_fstatat(&Arc::default(), &root, "searched/x", false);
        fs::set_permissions(host.0.join("searched"), mode(0o755))
            .expect("the host directory's mode must be restored");
        if enforced {
            assert_eq!(
                found.err(),
                Some(Errno::PermissionDenied),
                "vfs::vfs_fstatat of a file beneath a host directory only searchable must \
                 answer EACCES, as the Bind reads the directory to spell the name"
            );
        }
    }

    // Linux keeps a name of any bytes and Windows one of a lone UTF-16
    // surrogate, which no UTF-8 spells; macOS refuses to make either.
    // @behavior FS-066
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_directory_refuses_to_list_a_host_name_that_is_not_utf8() {
        #[cfg(unix)]
        let name = {
            use std::os::unix::ffi::OsStrExt;
            std::ffi::OsStr::from_bytes(b"\xff").to_os_string()
        };
        #[cfg(windows)]
        let name = {
            use std::os::windows::ffi::OsStringExt;
            std::ffi::OsString::from_wide(&[0xD800])
        };
        let host = HostDir::new("directory-ilseq");
        fs::write(host.0.join(name), "").expect("the host file must be written");
        let directory = bind_host(&host.0);
        assert_eq!(
            directory.iterate_dir().map(drop),
            Err(Errno::IllegalSequence),
            "a host name that is not UTF-8 listed through iterate_dir must fail as \
             IllegalSequence, not as an unnamed failure"
        );
    }

    // The host file only reads, so a host open asking to write, as one that
    // creates must, would be refused where nothing is to be created.
    // @behavior FS-064
    #[test]
    fn a_directory_opens_a_file_already_there_without_writing_to_create_it() {
        let host = HostDir::new("directory-create-existing");
        let note = host.0.join("note");
        fs::write(&note, "x").expect("the host file must be written");
        let mut read_only = fs::metadata(&note)
            .expect("the host file must stand")
            .permissions();
        read_only.set_readonly(true);
        fs::set_permissions(&note, read_only).expect("the host file must become read-only");
        let directory = bind_host(&host.0);
        let creates = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        assert_eq!(
            (
                directory.open_or_create("note", &creates).map(drop),
                directory.open_or_create("new", &creates).map(drop),
                host.0.join("new").exists()
            ),
            (Ok(()), Ok(()), true),
            "a Bind::open that may create, of a read-only host file already there, must open \
             it, and of a missing one must create it"
        );
    }

    // The link's target is a readable file, so only the refusal of the
    // link itself keeps the open from reaching it.
    // @behavior FS-047
    #[test]
    fn a_directory_opens_no_link() {
        let host = HostDir::new("directory-nofollow");
        fs::write(host.0.join("target"), "x").expect("the host file must be written");
        crate::filesystem::testing::symlink("target", host.0.join("link"));
        let opened = bind_host(&host.0)
            .open(
                "link",
                &OpenHow {
                    read: true,
                    ..OpenHow::default()
                },
            )
            .map(drop);
        assert_eq!(
            opened,
            Err(Errno::FilesystemLoop),
            "a host link opened through a Bind must be refused as a link, its target unreached"
        );
    }

    // The VFS refuses a link it found before asking the Bind, so only the
    // Bind's own open sees a link the host put in place after the lookup.
    // @behavior FS-047
    #[test]
    fn a_directory_refuses_a_link_put_in_place_of_what_it_opens() {
        let host = HostDir::new("directory-nofollow-swapped");
        fs::write(host.0.join("target"), "x").expect("the host file must be written");
        crate::filesystem::testing::symlink("target", host.0.join("link"));
        let dir = Dir::open_ambient_dir(&host.0, ambient_authority()).expect("the host directory");
        let read = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        assert_eq!(
            open_in(&dir, "link", &read, false).map(drop),
            Err(Errno::FilesystemLoop),
            "a host link standing where a Bind opens a file must be refused as a link, its \
             target unreached"
        );
    }

    // The target's five bytes would show as the link's size if a lookup
    // that follows none still followed it.
    // @behavior FS-048
    #[test]
    fn a_directory_reports_a_link_a_lookup_does_not_follow_as_a_link() {
        let host = HostDir::new("directory-lstat");
        fs::write(host.0.join("target"), "hello").expect("the host file must be written");
        crate::filesystem::testing::symlink("target", host.0.join("link"));
        let directory = bind_host(&host.0);
        let listed = directory
            .iterate_dir()
            .expect("the host directory must list")
            .into_iter()
            .find(|entry| entry.name == "link")
            .map(|entry| entry.file_type);
        assert_eq!(
            (
                directory.vfs_lstat("link").map(|stat| stat.file_type),
                listed
            ),
            (Ok(FileType::Symlink), Some(FileType::Symlink)),
            "a host link beneath a Bind, looked up through vfs_lstat and listed through \
             iterate_dir, must report a link"
        );
    }

    // A directory's size is the host's to choose, so the host's own stat
    // is the only witness of it.
    // @behavior FS-138
    #[test]
    fn a_directory_reports_the_size_its_host_reports() {
        let host = HostDir::new("directory-dir-size");
        fs::create_dir(host.0.join("sub")).expect("the host directory must be created");
        fs::write(host.0.join("sub/file"), "hello").expect("the host file must be written");
        let directory = bind_host(&host.0);
        assert_eq!(
            directory.vfs_lstat("sub").map(|stat| stat.size),
            Ok(fs::metadata(host.0.join("sub"))
                .expect("the host directory must stand")
                .len()),
            "a host directory beneath a Bind looked up through vfs_lstat must report the size \
             its host reports"
        );
    }

    // @behavior FS-028
    #[test]
    fn a_directory_refuses_to_remove_a_directory_as_a_file() {
        let host = HostDir::new("directory-unlink-dir");
        fs::create_dir(host.0.join("sub")).expect("the host directory must be created");
        let directory = bind_host(&host.0);
        assert_eq!(
            directory.vfs_unlink("sub"),
            Err(Errno::IsADirectory),
            "a host directory beneath a Bind removed through vfs_unlink must answer EISDIR"
        );
    }

    /// A host directory holding `dir/sub/y` and `secret`, with `dir/in`
    /// linking to `sub` and `dir/up` to `../secret`.
    fn make_links(name: &str) -> HostDir {
        let host = HostDir::new(&format!("directory-{name}"));
        fs::create_dir_all(host.0.join("dir/sub")).expect("the host directory must be created");
        fs::write(host.0.join("dir/sub/y"), "inner").expect("the inner file must be written");
        fs::write(host.0.join("secret"), "outer").expect("the outer file must be written");
        crate::filesystem::testing::symlink("sub", host.0.join("dir/in"));
        crate::filesystem::testing::symlink("../secret", host.0.join("dir/up"));
        host
    }

    // The link leads to a directory inside the host directory, so only
    // refusing the link itself keeps it from being opened.
    // @behavior FS-099
    #[test]
    fn a_directory_opens_no_link_as_a_directory_where_asked_not_to_follow() {
        let host = make_links("open-dir-nofollow");
        let directory = bind_host(&host.0);
        let dir = directory.open_dir("dir").expect("the directory must open");
        assert_eq!(
            dir.open_dir("in").map(drop),
            Err(Errno::FilesystemLoop),
            "a link to a directory opened through Bind::open_dir must be a link loop"
        );
    }

    // @behavior FS-114
    #[test]
    fn a_directory_reads_where_a_link_points() {
        let host = make_links("read-link");
        let directory = bind_host(&host.0);
        let dir = directory.open_dir("dir").expect("the directory must open");
        assert_eq!(
            (dir.vfs_readlink("up"), dir.vfs_readlink("sub")),
            (Ok("../secret".to_string()), Err(Errno::InvalidInput)),
            "vfs_readlink beneath a Bind must answer where a link points as stored, and refuse \
             a directory with EINVAL"
        );
    }

    // Windows removes a link to a directory only as a directory, so a file's
    // removal alone would leave it standing there.
    // @behavior FS-240
    #[test]
    fn a_directory_removes_a_link_to_a_directory_as_itself() {
        let host = make_links("unlink-dir-link");
        let directory = bind_host(&host.0);
        let dir = directory.open_dir("dir").expect("the directory must open");
        assert_eq!(
            (
                dir.vfs_unlink("in"),
                host.0.join("dir/in").symlink_metadata().is_err(),
                host.0.join("dir/sub/y").is_file()
            ),
            (Ok(()), true, true),
            "vfs_unlink of a link to a directory beneath a Bind must remove the link and leave \
             the directory it leads to and what that holds"
        );
    }

    // A link to a directory is no directory, so rename(2) replaces it as it
    // would a file; a host taking it for its target would refuse the move.
    // @behavior FS-241
    #[test]
    fn a_directory_moves_a_file_onto_a_link_to_a_directory() {
        let host = make_links("rename-onto-dir-link");
        fs::write(host.0.join("dir/f"), "moved").expect("the host file must be written");
        let directory = bind_host(&host.0);
        let dir = directory.open_dir("dir").expect("the directory must open");
        assert_eq!(
            (
                dir.rename("f", &dir, "in"),
                fs::read_to_string(host.0.join("dir/in")).ok(),
                host.0.join("dir/sub/y").is_file()
            ),
            (Ok(()), Some("moved".to_string()), true),
            "a rename beneath a Bind of a file onto a link to a directory must put the file \
             in the link's place and leave the directory it led to"
        );
    }

    // Windows stores each link's target with `\`, so only the Bind's reading
    // spells it as a guest path.
    // @behavior FS-239
    #[cfg(windows)]
    #[test]
    fn a_directory_reads_a_windows_link_as_a_guest_path() {
        let host = make_links("read-windows-link");
        crate::filesystem::testing::symlink(host.0.join("secret"), host.0.join("dir/far"));
        let directory = bind_host(&host.0);
        let dir = directory.open_dir("dir").expect("the directory must open");
        let far = dir.vfs_readlink("far").expect("the link must read");
        assert_eq!(
            (
                dir.vfs_readlink("up"),
                far.starts_with('/') && !far.contains('\\') && far.ends_with("/secret")
            ),
            (Ok("../secret".to_string()), true),
            "vfs_readlink of a Windows host link beneath a Bind must read `..\\secret` as \
             `../secret`, and a target on a drive as a path from `/`, not `{far}`"
        );
    }

    // @behavior FS-007
    #[test]
    fn a_directory_reaches_nothing_outside_its_host_directory() {
        let outside = HostDir::new("directory-outside");
        fs::write(outside.0.join("secret"), "host").expect("the outside file must be written");
        let host = HostDir::new("directory-confined");
        crate::filesystem::testing::symlink(outside.0.join("secret"), host.0.join("escape"));

        let directory = bind_host(&host.0);
        assert!(
            directory
                .open(
                    "escape",
                    &OpenHow {
                        read: true,
                        ..OpenHow::default()
                    }
                )
                .is_err(),
            "a link out of the host directory opened through a Bind's open must be refused"
        );
    }

    /// The device and inode numbers the host gives `path`.
    #[cfg(unix)]
    fn host_identity(path: &Path) -> (u64, u64) {
        use std::os::unix::fs::MetadataExt;
        let found = fs::metadata(path).expect("the host must stat it");
        (found.dev(), found.ino())
    }

    /// The volume serial number and file index the host gives `path`, which
    /// Windows names only on a handle opened to it; std reads them on nightly
    /// alone.
    #[cfg(windows)]
    fn host_identity(path: &Path) -> (u64, u64) {
        use cap_fs_ext::MetadataExt;
        let parent = cap_std::fs::Dir::open_ambient_dir(
            path.parent().expect("the path has a parent"),
            cap_std::ambient_authority(),
        )
        .expect("the host directory must open");
        let found = parent
            .metadata(path.file_name().expect("the path names an entry"))
            .expect("the host must stat it");
        (found.dev(), found.ino())
    }

    // @behavior FS-071
    #[test]
    fn a_directory_reports_the_identity_its_host_gives_a_path() {
        let host = HostDir::new("directory-identity");
        fs::create_dir(host.0.join("dir")).expect("the host directory must be made");
        let expected = host_identity(&host.0.join("dir"));
        let directory = bind_host(&host.0);
        let reported = directory
            .vfs_lstat("dir")
            .expect("the directory must stand");
        assert_eq!(
            (reported.dev, reported.ino),
            expected,
            "a host directory beneath a Bind looked up through vfs_lstat must carry the device \
             and inode numbers the host reports"
        );
    }

    // Two handles racing one-byte appends: a two-step append (read the
    // length, then write there) loses about half the bytes to the other
    // handle's writes, so only an append the host places keeps them all.
    // @behavior FS-069
    #[test]
    fn a_directory_appends_at_its_host_files_end_in_one_step() {
        let host = HostDir::new("directory-append");
        fs::write(host.0.join("log.txt"), "").expect("the host file must be written");
        let directory = bind_host(&host.0);

        let writers: Vec<_> = [b"a", b"b"]
            .into_iter()
            .map(|byte| {
                let directory = directory.clone();
                std::thread::spawn(move || {
                    let how = OpenHow {
                        write: true,
                        ..OpenHow::default()
                    };
                    let mut file = directory
                        .open("log.txt", &how)
                        .expect("the host file must open to write");
                    for _ in 0..10_000 {
                        file.write_iter(&mut Kiocb::new(0).with_append(), byte)
                            .expect("the append must succeed");
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().expect("the writer must finish");
        }

        let written = fs::read(host.0.join("log.txt")).expect("the host file must be read");
        assert_eq!(
            (
                written.iter().filter(|&&b| b == b'a').count(),
                written.iter().filter(|&&b| b == b'b').count()
            ),
            (10_000, 10_000),
            "two handles appending to one host file through a Bind must each keep every byte"
        );
    }

    // ext4 hands a removed directory's inode number to the next one made,
    // so the number staying unused while open is what the opened directory
    // keeps. A host that never reuses numbers cannot show that, but every
    // Linux host lists the removed directory among the process's
    // descriptors while it is open.
    // @behavior FS-086
    #[cfg(target_os = "linux")]
    #[test]
    fn a_directory_opened_keeps_its_inode_number_from_the_next_one_made() {
        use std::os::unix::fs::MetadataExt;

        let host = HostDir::new("directory-held");
        let ino = |path: &str| {
            fs::metadata(host.0.join(path))
                .expect("it must stand")
                .ino()
        };
        fs::create_dir(host.0.join("dir")).expect("the host directory must be made");
        let first = ino("dir");
        fs::remove_dir(host.0.join("dir")).expect("the host directory must go");
        fs::create_dir(host.0.join("dir")).expect("the host directory must be made");
        let reuses = ino("dir") == first;
        let first = ino("dir");
        let directory = bind_host(&host.0);
        let opened = directory.open_dir("dir").expect("the directory must open");
        fs::remove_dir(host.0.join("dir")).expect("the host directory must go");
        let removed = format!("{} (deleted)", host.0.join("dir").display());
        let held_open = fs::read_dir("/proc/self/fd")
            .expect("the process's descriptors must list")
            .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
            .any(|target| target.to_string_lossy() == removed);
        fs::create_dir(host.0.join("dir")).expect("the host directory must be made");
        let made = ino("dir");
        drop(opened);
        assert!(
            held_open,
            "a directory Bind::open_dir opened must stay open once removed"
        );
        if !reuses {
            eprintln!("the host does not reuse inode numbers; nothing more to witness");
            return;
        }
        assert_ne!(
            made, first,
            "a directory made where Bind::open_dir holds a removed one open must take \
             another inode number on a host reusing them"
        );
    }

    // Windows refuses to move a directory a handle holds open, so the host
    // cannot make the move this witnesses there.
    // @behavior FS-108
    #[cfg(unix)]
    #[test]
    fn a_directory_opened_from_a_directory_follows_it_when_the_host_moves_it() {
        let host = HostDir::new("directory-opened-moves");
        fs::create_dir(host.0.join("dir")).expect("the host directory must be made");
        let directory = bind_host(&host.0);
        let dir = directory
            .open_dir("dir")
            .expect("the host directory must open");
        fs::rename(host.0.join("dir"), host.0.join("moved")).expect("the host must move it");
        dir.open_or_create(
            "made",
            &OpenHow {
                write: true,
                ..OpenHow::default()
            },
        )
        .expect("the file must be made");
        assert_eq!(
            (
                host.0.join("moved/made").is_file(),
                host.0.join("dir").exists()
            ),
            (true, false),
            "a file made through a directory Bind::open_dir opened before the host moved it \
             must stand beneath the directory's new host path"
        );
    }

    // @behavior FS-081
    #[test]
    fn a_directory_spells_names_it_matches_exactly_as_given() {
        let host = HostDir::new("directory-spelled");
        fs::create_dir(host.0.join("dir")).expect("the host directory must be made");
        fs::write(host.0.join("dir/file"), "x").expect("the host file must be written");
        let directory = bind_host(&host.0);
        let dir = directory
            .open_dir("dir")
            .expect("the host directory must open");
        assert_eq!(
            (dir.lookup("file"), dir.lookup("new")),
            (Ok("file".to_string()), Ok("new".to_string())),
            "a name asked of Bind::lookup in the spelling its host stores, and one it \
             does not hold, must come back as given"
        );
    }

    // macOS volumes fold case and Unicode form unless formatted
    // case-sensitive, where every spelling is already the stored one.
    // @behavior FS-082
    #[cfg(target_os = "macos")]
    #[test]
    fn a_directory_spells_a_path_as_a_folding_host_stores_it() {
        let host = HostDir::new("directory-folded");
        fs::create_dir(host.0.join("private")).expect("the host directory must be made");
        fs::write(host.0.join("private/caf\u{e9}"), "x").expect("the host file must be written");
        if !host.0.join("PRIVATE").exists() {
            eprintln!("the host volume matches names exactly; nothing folds to witness");
            return;
        }
        let directory = bind_host(&host.0);
        let private = directory
            .open_dir("PRIVATE")
            .expect("the host directory must open in any case");
        assert_eq!(
            (
                directory.lookup("Private"),
                private.lookup("CAFE\u{301}"),
                private.lookup("missing")
            ),
            (
                Ok("private".to_string()),
                Ok("caf\u{e9}".to_string()),
                Ok("missing".to_string())
            ),
            "a name asked of Bind::lookup in another case and Unicode form on a host \
             folding both must come back as the host stores it, one it does not hold as given"
        );
    }

    // @behavior FS-247
    #[cfg(target_os = "macos")]
    #[test]
    fn an_exclusive_bind_finds_a_name_made_in_another_case() {
        let host = HostDir::new("exclusive-folded");
        fs::write(host.0.join("probe"), "x").expect("the host file must be written");
        if !host.0.join("PROBE").exists() {
            eprintln!("the host volume matches names exactly; nothing folds to witness");
            return;
        }
        let bind = Bind::new(&host.0)
            .expect("the host directory must open")
            .with_exclusive(true);
        let root = kern_path(Arc::new(bind));
        let missing = root.vfs_lstat("FOO").map(|stat| stat.file_type);
        root.vfs_mkdir("foo").expect("the directory must be made");
        assert_eq!(
            (missing, root.vfs_lstat("FOO").map(|stat| stat.file_type)),
            (Err(Errno::NotFound), Ok(FileType::Dir)),
            "a lookup of FOO through an exclusive Bind on a host folding case must find the foo \
             the guest made after an earlier lookup of FOO found nothing"
        );
    }
}
