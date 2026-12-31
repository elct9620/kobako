//! The Filesystems, Policies, and host trees the Mount tests stage: each
//! stands for a host, another writer, or a judgment a real Mount meets.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use kobako_runtime::Errno;
use kobako_runtime::filesystem::{
    FileOperations, FileSystemType, FileType, Filesystem, InodeOperations, Kiocb, Kstat, Lookup,
    OpenHow, RenameFlag, Tmpfs,
};
use kobako_runtime::grant::Grant;
use kobako_runtime::mount::{Access, Mount, MountRequest};
use kobako_runtime::policy::Policy;
use kobako_runtime::security::{SecurityOperations, SecurityPath, prepare_creds};
use kobako_runtime::vfs::{self, Dentry, Inode, Path};

use super::wrap::{Hook, Wrap};
use crate::testing::{HostDir, symlink};
use crate::waits::{MAX_WAIT, wait_until};

/// The root of `filesystem` as the host reaches it through the VFS, a
/// writer of its own beside the guest.
pub(super) fn host<F: FileSystemType>(filesystem: &Arc<F>) -> Path {
    let mount = Mount::new(
        "/data",
        Filesystem::new(filesystem.clone()).expect("the instance must stand"),
        Access::ReadWrite,
    )
    .expect("/data is a guest path");
    Path::root(mount.mnt())
}

/// A Mount of `filesystem` at the guest's root, judged by `policy` if any.
pub(super) fn grant(
    filesystem: Arc<dyn FileSystemType>,
    access: Access,
    policy: Option<Arc<dyn for<'a> Policy<MountRequest<'a>>>>,
) -> Grant {
    let mount = Mount::new(
        "/",
        Filesystem::new(filesystem).expect("the instance must stand"),
        access,
    )
    .expect("/ is a guest path");
    Grant::Mount(match policy {
        Some(policy) => mount.with_policy(policy),
        None => mount,
    })
}

/// The names `filesystem`'s root holds, as the host lists them.
pub(super) fn host_entries<F: FileSystemType>(filesystem: &Arc<F>) -> Result<Vec<String>, Errno> {
    let mount = Mount::new(
        "/data",
        Filesystem::new(filesystem.clone()).expect("the instance must stand"),
        Access::ReadWrite,
    )
    .expect("/data is a guest path");
    let mut root = vfs::File::root(mount.mnt(), &prepare_creds(&[], None))?;
    let mut names = Vec::new();
    root.llseek(2, vfs::Whence::Set)?;
    root.iterate_dir(&mut vfs::DirContext::new(0, &mut |emit| {
        names.push(emit.name.to_string());
        true
    }))?;
    Ok(names)
}

/// What `do_file_open` takes for an open `how` asks.
fn flags_of(how: &OpenHow) -> vfs::OpenFlags {
    vfs::build_open_flags(how).expect("the flags must mean an open")
}

/// What the file at `path` beneath `root` holds, as the host reads it.
pub(super) fn contents(root: &Path, path: &str) -> Option<Vec<u8>> {
    let mut how = OpenHow::default();
    how.read = true;
    let Ok(mut file) = vfs::do_file_open(&prepare_creds(&[], None), root, path, &flags_of(&how))
    else {
        return None;
    };
    let mut buf = vec![0; 64];
    let read = file.pread(&mut buf, 0).ok()?;
    buf.truncate(read);
    Some(buf)
}

/// Make an empty file at `path`.
pub(super) fn overwrite(root: &Path, path: &str) {
    let mut how = OpenHow::default();
    (how.write, how.create) = (true, true);
    assert!(
        vfs::do_file_open(&prepare_creds(&[], None), root, path, &flags_of(&how)).is_ok(),
        "the file must be made"
    );
}

/// Move `dir` away, its `inner` with it, and make another `dir` holding
/// an `inner` of its own, so only where the descriptor reaches decides
/// whether the lookup finds one.
pub(super) fn move_and_replace(root: &Path) {
    vfs::filename_renameat2(&prepare_creds(&[], None), root, "dir", root, "moved").unwrap();
    vfs::filename_mkdirat(&prepare_creds(&[], None), root, "dir").unwrap();
    overwrite(root, "dir/inner");
}

/// A Policy refusing the one path it names.
pub(super) struct Refuses(pub(super) &'static str);

impl Policy<MountRequest<'_>> for Refuses {
    fn allows(&self, request: &MountRequest<'_>) -> bool {
        request.path != self.0
    }
}

/// A Policy allowing every path.
pub(super) struct AllowsAll;

impl Policy<MountRequest<'_>> for AllowsAll {
    fn allows(&self, _request: &MountRequest<'_>) -> bool {
        true
    }
}

/// A Policy allowing every change while keeping each one it is asked.
#[derive(Default)]
pub(super) struct RecordsAsks(pub(super) Mutex<Vec<(String, Access)>>);

impl Policy<MountRequest<'_>> for RecordsAsks {
    fn allows(&self, request: &MountRequest<'_>) -> bool {
        self.0
            .lock()
            .unwrap()
            .push((request.path.to_owned(), request.access));
        true
    }
}

/// A Policy refusing the Mount's root and allowing what lies beneath it,
/// keeping each path it is asked.
#[derive(Default)]
pub(super) struct RefusesTheRoot(pub(super) Mutex<Vec<String>>);

impl Policy<MountRequest<'_>> for RefusesTheRoot {
    fn allows(&self, request: &MountRequest<'_>) -> bool {
        self.0.lock().unwrap().push(request.path.to_owned());
        request.path != "/"
    }
}

/// A Policy allowing `/pub/` alone, which swaps `pub` for a link to
/// `secret` the first time it is asked, as another writer could between
/// its judgment and the call.
#[cfg(unix)]
pub(super) struct SwapsWhileAsked(
    pub(super) std::path::PathBuf,
    pub(super) std::sync::atomic::AtomicBool,
);

#[cfg(unix)]
impl Policy<MountRequest<'_>> for SwapsWhileAsked {
    fn allows(&self, request: &MountRequest<'_>) -> bool {
        if self.1.swap(false, Ordering::SeqCst) {
            std::fs::rename(self.0.join("pub"), self.0.join("pub_old")).expect("pub must move");
            symlink("secret", self.0.join("pub"));
        }
        request.path.starts_with("/pub/")
    }
}

/// A security module refusing every directory made.
pub(super) struct RefusesMkdir;

impl SecurityOperations for RefusesMkdir {
    fn path_mkdir(&self, _path: SecurityPath<'_>) -> Result<(), Errno> {
        Err(Errno::PermissionDenied)
    }
}

/// A Tmpfs holding `contents` at `path`.
pub(super) fn tmpfs_with(path: &str, contents: &str) -> Arc<Tmpfs> {
    Arc::new([(path, contents)].into_iter().collect())
}

/// A Tmpfs holding `file.txt` and `dir/inner`.
pub(super) fn file_and_directory() -> Arc<Tmpfs> {
    Arc::new(
        [("file.txt", "granted"), ("dir/inner", "x")]
            .into_iter()
            .collect(),
    )
}

/// A host directory holding only `a.txt`, which a Bind reads whole to list.
pub(super) fn host_dir_with_a_file(name: &str) -> HostDir {
    let dir = HostDir::new(&format!("listing-{name}"));
    std::fs::write(dir.join("a.txt"), "").expect("the host file must be written");
    dir
}

/// A host directory linked in as `file.txt`, holding `key`.
pub(super) fn directory_with_key(target: &std::path::Path) {
    std::fs::create_dir(target).expect("the host directory must be created");
    write_key(target);
}

/// Writes `key`, holding `secret`, into `directory`.
pub(super) fn write_key(directory: &std::path::Path) {
    std::fs::write(directory.join("key"), "secret").expect("the host file must be written");
}

/// A host directory of the test's own beneath a read-write Bind Mount,
/// `dir` a link to the directory `real` and `gone` a link to nothing,
/// removed when it drops.
pub(super) struct LinkedHost(pub(super) HostDir);

impl LinkedHost {
    pub(super) fn new(name: &str) -> Self {
        let host = HostDir::new(name);
        std::fs::create_dir_all(host.join("real/inner")).expect("the host tree must be made");
        symlink("real", host.join("dir"));
        symlink("nowhere", host.join("gone"));
        Self(host)
    }
}

/// A host directory whose `dir` holds links staying within it (`in`,
/// `twisty`), links leading out of it (`up`, `updir`), links pointing at
/// nothing out of it (`dangle`) and within it (`nowhere`), and a link
/// pointing at itself (`loop`).
pub(super) struct LinkedBeneath(pub(super) HostDir);

impl LinkedBeneath {
    pub(super) fn new(name: &str) -> Self {
        let host = HostDir::new(&format!("beneath-{name}"));
        std::fs::create_dir_all(host.join("dir/sub/inner"))
            .expect("the host directory must be created");
        std::fs::create_dir_all(host.join("other")).expect("the host directory must be created");
        for file in ["secret", "other/x", "dir/sub/y"] {
            std::fs::write(host.join(file), "x").expect("the host file must be written");
        }
        for (target, link) in [
            ("../secret", "dir/up"),
            ("../other", "dir/updir"),
            ("sub", "dir/in"),
            ("sub/../sub/y", "dir/twisty"),
            ("../escaped", "dir/dangle"),
            ("missing", "dir/nowhere"),
            ("loop", "dir/loop"),
        ] {
            symlink(target, host.join(link));
        }
        Self(host)
    }
}

/// A root whose listing hands `.` and `..`, then fails as a host read would.
pub(super) struct FailsPastTheDots;

struct FailsPastTheDotsDir;

impl FileOperations for FailsPastTheDotsDir {
    fn has_iterate_shared(&self) -> bool {
        true
    }

    fn iterate_shared(
        &mut self,
        dentry: &Dentry,
        ctx: &mut vfs::DirContext<'_>,
    ) -> Result<(), Errno> {
        if !vfs::dir_emit_dots(dentry, ctx) {
            return Ok(());
        }
        Err(Errno::Other("the host read failed".into()))
    }
}

impl InodeOperations for FailsPastTheDots {
    fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, Errno> {
        Ok(Kstat::new(FileType::Dir, 0))
    }

    fn open(&self, _dentry: &Dentry, _how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        Ok(Box::new(FailsPastTheDotsDir))
    }
}

impl FileSystemType for FailsPastTheDots {
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

/// A directory listing `ok` and then `bad`, whatever `bad` is.
pub(super) struct ListsNames(pub(super) &'static str);

impl FileSystemType for ListsNames {
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

impl InodeOperations for ListsNames {
    fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, Errno> {
        Ok(Kstat::new(FileType::Dir, 0))
    }

    fn open(&self, _dentry: &Dentry, _options: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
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
    ) -> Result<(), Errno> {
        let entries = vec![
            vfs::DirEntry::new("ok", FileType::RegFile),
            vfs::DirEntry::new(self.0, FileType::RegFile),
        ];
        kobako_runtime::filesystem::Rdir::default().iterate_shared(dentry, ctx, || Ok(entries))
    }
}

/// A directory holding at every name a file its Filesystem refuses to close.
pub(super) struct HoldsRefusingClose;

/// A file whose Filesystem refuses to close it.
struct RefusesClose;

impl FileOperations for RefusesClose {
    fn flush(&mut self) -> Result<(), Errno> {
        Err(Errno::PermissionDenied)
    }
}

impl FileSystemType for HoldsRefusingClose {
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

impl InodeOperations for HoldsRefusingClose {
    fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, Errno> {
        Ok(Kstat::new(FileType::Dir, 0))
    }

    fn lookup(&self, _dentry: &Dentry) -> Result<Lookup, Errno> {
        Ok(Lookup::Found(Inode::new(
            &Kstat::new(FileType::RegFile, 0),
            Arc::new(Self),
        )))
    }

    fn open(&self, _dentry: &Dentry, _options: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        Ok(Box::new(RefusesClose))
    }
}

/// An empty directory that would make any link it is asked to, as no
/// built-in Filesystem does.
pub(super) struct MakesLinks;

impl FileSystemType for MakesLinks {
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

impl InodeOperations for MakesLinks {
    fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, Errno> {
        Ok(Kstat::new(FileType::Dir, 0))
    }

    fn lookup(&self, _dentry: &Dentry) -> Result<Lookup, Errno> {
        Ok(Lookup::Absent)
    }

    fn symlink(&self, _dentry: &Dentry, _target: &str) -> Result<(), Errno> {
        Ok(())
    }
}

/// A Tmpfs with no operation to make, remove, or move a name, as a NULL in
/// Linux's `inode_operations`.
pub(super) struct ChangesNothing(pub(super) Arc<dyn InodeOperations>);

impl FileSystemType for ChangesNothing {
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

impl InodeOperations for ChangesNothing {
    fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
        self.0.getattr(dentry)
    }

    fn lookup(&self, dentry: &Dentry) -> Result<Lookup, Errno> {
        Ok(match self.0.lookup(dentry)? {
            Lookup::Found(inode) => {
                Lookup::Found(inode.with_ops(Arc::new(Self(inode.ops().clone()))))
            }
            other => other,
        })
    }

    fn open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        self.0.open(dentry, how)
    }
}

/// A Tmpfs naming `dir` by one inode number for as long as no directory
/// it opened there is open, as a host hands a removed directory's number
/// to the next one made, and by a fresh number once an open `dir` was
/// removed.
#[derive(Default)]
pub(super) struct ReusesInodes {
    found: Mutex<Vec<Weak<dyn InodeOperations>>>,
    removed_while_open: AtomicUsize,
}

impl ReusesInodes {
    fn dir_kstat(&self, found: Kstat) -> Kstat {
        let ino = 100 + self.removed_while_open.load(Ordering::SeqCst) as u64;
        found.with_identity(1, ino)
    }
}

impl Hook for ReusesInodes {
    fn getattr(&self, inner: &dyn InodeOperations, dentry: &Dentry) -> Result<Kstat, Errno> {
        let found = inner.getattr(dentry)?;
        Ok(match dentry.name().as_str() {
            "dir" => self.dir_kstat(found),
            _ => found,
        })
    }

    fn lookup(&self, inner: &dyn InodeOperations, dentry: &Dentry) -> Result<Lookup, Errno> {
        Ok(match inner.lookup(dentry)? {
            Lookup::Found(inode) if dentry.name() == "dir" => {
                self.found.lock().unwrap().push(Arc::downgrade(inode.ops()));
                let found = self.dir_kstat(inode.ops().getattr(dentry)?);
                Lookup::Found(Inode::new(&found, inode.ops().clone()))
            }
            other => other,
        })
    }

    /// Its root answers as the Filesystem's and sets up nothing of it.
    fn fill_super(&self, fs: Arc<dyn FileSystemType>, sb: &mut Filesystem) -> Result<(), Errno> {
        let beneath = Filesystem::new(fs)?;
        let root = beneath
            .root()
            .and_then(|root| root.inode())
            .ok_or(Errno::NotFound)?;
        sb.d_make_root(Inode::new(
            &Kstat::new(FileType::Dir, 0),
            root.ops().clone(),
        ));
        Ok(())
    }

    /// The call removing it holds what it looked up, so `dir` is open
    /// beyond that only where a descriptor holds it too.
    fn rmdir(&self, inner: &dyn InodeOperations, dentry: &Dentry) -> Result<(), Errno> {
        let removed = inner.rmdir(dentry);
        let open_dirs = self
            .found
            .lock()
            .unwrap()
            .iter()
            .filter(|dir| dir.strong_count() > 0)
            .count();
        if removed.is_ok() && dentry.name() == "dir" && open_dirs > 1 {
            self.removed_while_open.fetch_add(1, Ordering::SeqCst);
        }
        removed
    }
}

/// A Tmpfs reporting no identity for anything it holds, as a host whose
/// stat names no inode.
pub(super) struct NamesNoIdentity;

impl Hook for NamesNoIdentity {
    fn lookup(&self, inner: &dyn InodeOperations, dentry: &Dentry) -> Result<Lookup, Errno> {
        Ok(match inner.lookup(dentry)? {
            Lookup::Found(inode) => {
                let found = inode.ops().getattr(dentry)?;
                let bare = Kstat::new(found.file_type, found.size);
                Lookup::Found(Inode::new(&bare, inode.ops().clone()))
            }
            other => other,
        })
    }
}

/// A Tmpfs failing every lookup of `dir` itself, as a host directory
/// that cannot be read could.
pub(super) struct FailsLookingUpDir;

impl Hook for FailsLookingUpDir {
    fn lookup(&self, inner: &dyn InodeOperations, dentry: &Dentry) -> Result<Lookup, Errno> {
        match dentry.name().as_str() {
            "dir" => Err(Errno::Other("unreadable".into())),
            _ => inner.lookup(dentry),
        }
    }
}

/// A Tmpfs holding `file.txt` that counts every change it is asked for,
/// so a test can tell the runtime refused before asking it.
#[derive(Default)]
pub(super) struct CountsChanges {
    pub(super) changes: AtomicUsize,
}

impl CountsChanges {
    /// A counter, and a Tmpfs holding `file.txt` it counts the changes of.
    pub(super) fn over_file() -> (Arc<Self>, Arc<Wrap<Self>>) {
        let counter = Arc::new(Self::default());
        let tmpfs: Tmpfs = [("file.txt", "granted")].into_iter().collect();
        (counter.clone(), Wrap::new(Arc::new(tmpfs), counter))
    }

    fn change(&self) {
        self.changes.fetch_add(1, Ordering::Relaxed);
    }
}

impl Hook for CountsChanges {
    fn mkdir(&self, inner: &dyn InodeOperations, dentry: &Dentry) -> Result<(), Errno> {
        self.change();
        inner.mkdir(dentry)
    }

    fn rmdir(&self, inner: &dyn InodeOperations, dentry: &Dentry) -> Result<(), Errno> {
        self.change();
        inner.rmdir(dentry)
    }

    fn unlink(&self, inner: &dyn InodeOperations, dentry: &Dentry) -> Result<(), Errno> {
        self.change();
        inner.unlink(dentry)
    }

    fn rename(
        &self,
        inner: &dyn InodeOperations,
        old: &Dentry,
        new_dir: &dyn InodeOperations,
        new: &Dentry,
        flags: Option<RenameFlag>,
    ) -> Result<(), Errno> {
        self.change();
        inner.rename(old, new_dir, new, flags)
    }
}

/// A Tmpfs whose files take one byte of each write, counting the writes.
#[derive(Default)]
pub(super) struct TakesAByte(pub(super) Arc<AtomicUsize>);

struct TakesAByteOfEach(Arc<AtomicUsize>);

impl FileOperations for TakesAByteOfEach {
    fn write_iter(&mut self, _iocb: &mut Kiocb, _buf: &[u8]) -> Result<usize, Errno> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(1)
    }
}

impl Hook for TakesAByte {
    fn open(
        &self,
        _inner: &dyn InodeOperations,
        _dentry: &Dentry,
        _how: &OpenHow,
    ) -> Result<Box<dyn FileOperations>, Errno> {
        Ok(Box::new(TakesAByteOfEach(self.0.clone())))
    }
}

/// A Tmpfs whose files poll ready and answer every read and write as this
/// does, never moving a byte. One still asked past `MAX_WAIT` fails the test,
/// as nothing else ends a caller that never stops asking.
pub(super) struct MovesNothing(pub(super) fn() -> Result<usize, Errno>);

struct MovesNothingSince(fn() -> Result<usize, Errno>, Instant);

impl MovesNothingSince {
    fn answer(&self) -> Result<usize, Errno> {
        assert!(
            self.1.elapsed() < MAX_WAIT,
            "a blocking call still asks a file that moves no byte past {MAX_WAIT:?}"
        );
        self.0()
    }
}

impl FileOperations for MovesNothingSince {
    fn read_iter(&mut self, _iocb: &mut Kiocb, _buf: &mut [u8]) -> Result<usize, Errno> {
        self.answer()
    }

    fn write_iter(&mut self, _iocb: &mut Kiocb, _buf: &[u8]) -> Result<usize, Errno> {
        self.answer()
    }
}

impl Hook for MovesNothing {
    fn open(
        &self,
        _inner: &dyn InodeOperations,
        _dentry: &Dentry,
        _how: &OpenHow,
    ) -> Result<Box<dyn FileOperations>, Errno> {
        Ok(Box::new(MovesNothingSince(self.0, Instant::now())))
    }
}

/// A Tmpfs whose files note where the bytes of a write stand, each write held
/// until two are under way, so bytes of their own stand apart.
pub(super) struct NotesTwoWrites(pub(super) Arc<Mutex<Vec<usize>>>);

struct NotedWrite(Arc<Mutex<Vec<usize>>>);

impl FileOperations for NotedWrite {
    fn write_iter(&mut self, _iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        self.0.lock().unwrap().push(buf.as_ptr() as usize);
        wait_until("the other write", || self.0.lock().unwrap().len() == 2);
        Ok(buf.len())
    }
}

impl Hook for NotesTwoWrites {
    fn open(
        &self,
        _inner: &dyn InodeOperations,
        _dentry: &Dentry,
        _how: &OpenHow,
    ) -> Result<Box<dyn FileOperations>, Errno> {
        Ok(Box::new(NotedWrite(self.0.clone())))
    }
}

/// A Tmpfs whose files take another writer's `bbb` at their end as one
/// is written, once the length the write would land at is known and
/// before it lands, as another invocation sharing the file could.
pub(super) struct AppendsMeanwhile;

struct AppendsAhead {
    file: Box<dyn FileOperations>,
    other: Mutex<Box<dyn FileOperations>>,
}

impl AppendsAhead {
    fn other_appends(&self) -> Result<(), Errno> {
        self.other
            .lock()
            .expect("the other writer's lock must not be poisoned")
            .write_iter(&mut Kiocb::new(0).with_append(), b"bbb")
            .map(drop)
    }
}

impl FileOperations for AppendsAhead {
    fn read_iter(&mut self, iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        self.file.read_iter(iocb, buf)
    }

    fn write_iter(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        if iocb.append {
            self.other_appends()?;
        }
        self.file.write_iter(iocb, buf)
    }
}

impl Hook for AppendsMeanwhile {
    fn open(
        &self,
        inner: &dyn InodeOperations,
        dentry: &Dentry,
        how: &OpenHow,
    ) -> Result<Box<dyn FileOperations>, Errno> {
        let mut writes = OpenHow::default();
        writes.write = true;
        let file = inner.open(dentry, how)?;
        let other = inner.open(dentry, &writes)?;
        Ok(Box::new(AppendsAhead {
            file,
            other: Mutex::new(other),
        }))
    }
}
