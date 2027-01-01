//! Witness what a guest sees through a Mount over `wasi:filesystem`: the one
//! preopen at the guest's root, the files a Filesystem holds, and the
//! refusals the runtime answers before the Filesystem is asked.

mod descriptors;
mod files;
mod refusals;
mod support;
mod walks;
mod wrap;

use std::sync::Arc;

use kobako_runtime::filesystem::{Bind, FileSystemType, Filesystem, Overlay, Tmpfs};
use kobako_runtime::grant::Grant;
use kobako_runtime::mount::{Access, Mount, MountRequest};
use kobako_runtime::policy::Policy;
use kobako_runtime::profile::Profile;
use kobako_runtime::security::SecurityOperations;
use wasmtime::Store;
use wasmtime::component::Resource;

use super::IntoAnswer;
use super::bindings::wasi::filesystem::preopens::Host as _;
use super::bindings::wasi::filesystem::types::{
    Advice, DescriptorFlags, DescriptorStat, ErrorCode, HostDescriptor as _,
    HostDirectoryEntryStream as _, NewTimestamp, OpenFlags, PathFlags,
};
use super::io::SharedFile;
use super::table::again;
use crate::cache::load_engine;
use crate::config::Config;
use crate::invocation::Invocation;
use crate::testing::{HostDir, symlink};
use crate::trap::NO_TIMEOUT_EPOCH_DELTA;
use crate::wasi::Wasi;
use support::{AllowsAll, LinkedBeneath, Refuses, contents, grant, host};

/// A descriptor the guest holds, by the handle it names the descriptor by in
/// each call.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Descriptor(u32);

impl Descriptor {
    fn of(handle: &Resource<SharedFile>) -> Self {
        Self(handle.rep())
    }

    fn handle(self) -> Resource<SharedFile> {
        Resource::new_borrow(self.0)
    }
}

/// One invocation's guest, handed `grants`, making its calls straight to the
/// `wasi:filesystem` host as the guest's imports would.
struct Guest {
    store: Store<Invocation>,
}

impl Guest {
    fn new(grants: &[Grant]) -> Self {
        Self::build(None, Profile::Hermetic, Vec::new(), grants)
    }

    /// A guest holding at most `open_file_limit` files at once.
    fn with_open_file_limit(open_file_limit: Option<usize>, grants: &[Grant]) -> Self {
        Self::build(open_file_limit, Profile::Hermetic, Vec::new(), grants)
    }

    /// A guest on `profile`.
    fn for_profile(profile: Profile, grants: &[Grant]) -> Self {
        Self::build(None, profile, Vec::new(), grants)
    }

    /// A guest whose Driver was built with `security`.
    fn with_security(security: Vec<Arc<dyn SecurityOperations>>, grants: &[Grant]) -> Self {
        Self::build(None, Profile::Hermetic, security, grants)
    }

    fn build(
        open_file_limit: Option<usize>,
        profile: Profile,
        security: Vec<Arc<dyn SecurityOperations>>,
        grants: &[Grant],
    ) -> Self {
        let engine = load_engine().expect("shared engine must be constructible");
        let mut config = Config::for_profile(profile);
        config.limits.open_file_limit = open_file_limit;
        config.security = security;
        let wasi = Wasi::for_invocation(&config, grants, None).expect("WASI context must build");
        let mut store = Invocation::new(wasi)
            .into_store(engine)
            .expect("the Store must open");
        store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
        Self { store }
    }

    fn host(&mut self) -> &mut Invocation {
        self.store.data_mut()
    }

    /// The directories `wasi:filesystem/preopens` hands the guest, by name.
    fn preopens(&mut self) -> Vec<(Descriptor, String)> {
        self.host()
            .get_directories()
            .expect("the preopens must answer")
            .iter()
            .map(|(dir, name)| (Descriptor::of(dir), name.clone()))
            .collect()
    }

    /// The guest's root, the one preopen a Mount gives it.
    fn root(&mut self) -> Descriptor {
        let preopens = self.preopens();
        assert_eq!(
            preopens.len(),
            1,
            "a guest holding a Mount holds one preopen"
        );
        preopens[0].0
    }

    /// Open `path` from `at`.
    fn open_at(
        &mut self,
        at: Descriptor,
        path_flags: PathFlags,
        path: &str,
        open_flags: OpenFlags,
        flags: DescriptorFlags,
    ) -> Result<Descriptor, ErrorCode> {
        self.host()
            .open_at(at.handle(), path_flags, path.to_owned(), open_flags, flags)
            .into_answer()
            .expect("open-at must answer the guest")
            .map(|file| Descriptor::of(&file))
    }

    /// Open `path` from the root, following links.
    fn open(
        &mut self,
        path: &str,
        open_flags: OpenFlags,
        flags: DescriptorFlags,
    ) -> Result<Descriptor, ErrorCode> {
        let root = self.root();
        self.open_at(root, PathFlags::SYMLINK_FOLLOW, path, open_flags, flags)
    }

    /// Open `path` from the root, following no link at its end.
    fn open_nofollow(
        &mut self,
        path: &str,
        open_flags: OpenFlags,
        flags: DescriptorFlags,
    ) -> Result<Descriptor, ErrorCode> {
        let root = self.root();
        self.open_at(root, PathFlags::empty(), path, open_flags, flags)
    }

    /// Open `dir` from the root as a directory to read, following no link.
    fn open_dir(&mut self) -> Result<Descriptor, ErrorCode> {
        self.open_nofollow("dir", OpenFlags::DIRECTORY, DescriptorFlags::READ)
    }

    /// What the file at `path` holds, opened to read from the root.
    fn read_file(&mut self, path: &str) -> Result<Vec<u8>, ErrorCode> {
        let file = self.open(path, OpenFlags::empty(), DescriptorFlags::READ)?;
        self.read(file, 4096, 0).map(|(bytes, _)| bytes)
    }

    /// Make `path` from the root and write `bytes` to it.
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<u64, ErrorCode> {
        let file = self.open(path, OpenFlags::CREATE, DescriptorFlags::WRITE)?;
        self.write(file, bytes, 0)
    }

    fn read(
        &mut self,
        file: Descriptor,
        length: u64,
        offset: u64,
    ) -> Result<(Vec<u8>, bool), ErrorCode> {
        self.host()
            .read(file.handle(), length, offset)
            .into_answer()
            .expect("read must answer the guest")
    }

    fn write(&mut self, file: Descriptor, bytes: &[u8], offset: u64) -> Result<u64, ErrorCode> {
        self.host()
            .write(file.handle(), bytes.to_vec(), offset)
            .into_answer()
            .expect("write must answer the guest")
    }

    fn set_size(&mut self, file: Descriptor, size: u64) -> Result<(), ErrorCode> {
        self.host()
            .set_size(file.handle(), size)
            .into_answer()
            .expect("set-size must answer the guest")
    }

    fn advise(&mut self, file: Descriptor, offset: u64, length: u64) -> Result<(), ErrorCode> {
        self.host()
            .advise(file.handle(), offset, length, Advice::Normal)
            .into_answer()
            .expect("advise must answer the guest")
    }

    fn sync(&mut self, file: Descriptor) -> Result<(), ErrorCode> {
        self.host()
            .sync(file.handle())
            .into_answer()
            .expect("sync must answer the guest")
    }

    fn stat(&mut self, this: Descriptor) -> Result<DescriptorStat, ErrorCode> {
        self.host()
            .stat(this.handle())
            .into_answer()
            .expect("stat must answer the guest")
    }

    /// What `path` from the root reports, following no link.
    fn lstat(&mut self, path: &str) -> Result<DescriptorStat, ErrorCode> {
        let root = self.root();
        self.stat_at(root, PathFlags::empty(), path)
    }

    fn stat_at(
        &mut self,
        at: Descriptor,
        path_flags: PathFlags,
        path: &str,
    ) -> Result<DescriptorStat, ErrorCode> {
        self.host()
            .stat_at(at.handle(), path_flags, path.to_owned())
            .into_answer()
            .expect("stat-at must answer the guest")
    }

    fn create_directory_at(&mut self, at: Descriptor, path: &str) -> Result<(), ErrorCode> {
        self.host()
            .create_directory_at(at.handle(), path.to_owned())
            .into_answer()
            .expect("create-directory-at must answer the guest")
    }

    fn remove_directory_at(&mut self, at: Descriptor, path: &str) -> Result<(), ErrorCode> {
        self.host()
            .remove_directory_at(at.handle(), path.to_owned())
            .into_answer()
            .expect("remove-directory-at must answer the guest")
    }

    fn unlink_file_at(&mut self, at: Descriptor, path: &str) -> Result<(), ErrorCode> {
        self.host()
            .unlink_file_at(at.handle(), path.to_owned())
            .into_answer()
            .expect("unlink-file-at must answer the guest")
    }

    fn rename_at(
        &mut self,
        at: Descriptor,
        from: &str,
        to_at: Descriptor,
        to: &str,
    ) -> Result<(), ErrorCode> {
        self.host()
            .rename_at(at.handle(), from.to_owned(), to_at.handle(), to.to_owned())
            .into_answer()
            .expect("rename-at must answer the guest")
    }

    /// Give what `from` names, following no link, the name `to`.
    fn link_at(&mut self, at: Descriptor, from: &str, to: &str) -> Result<(), ErrorCode> {
        self.host()
            .link_at(
                at.handle(),
                PathFlags::empty(),
                from.to_owned(),
                at.handle(),
                to.to_owned(),
            )
            .into_answer()
            .expect("link-at must answer the guest")
    }

    /// Make a link at `path` pointing at `target`.
    fn symlink_at(&mut self, at: Descriptor, target: &str, path: &str) -> Result<(), ErrorCode> {
        self.host()
            .symlink_at(at.handle(), target.to_owned(), path.to_owned())
            .into_answer()
            .expect("symlink-at must answer the guest")
    }

    fn readlink_at(&mut self, at: Descriptor, path: &str) -> Result<String, ErrorCode> {
        self.host()
            .readlink_at(at.handle(), path.to_owned())
            .into_answer()
            .expect("readlink-at must answer the guest")
    }

    /// Set the times of `path` to now where `now`, or leave them.
    fn touch_at(&mut self, at: Descriptor, path: &str, now: bool) -> Result<(), ErrorCode> {
        let path = path.to_owned();
        self.host()
            .set_times_at(at.handle(), PathFlags::empty(), path, time(now), time(now))
            .into_answer()
            .expect("set-times-at must answer the guest")
    }

    /// Set the times of `this` to now where `now`, or leave them.
    fn touch(&mut self, this: Descriptor, now: bool) -> Result<(), ErrorCode> {
        self.host()
            .set_times(this.handle(), time(now), time(now))
            .into_answer()
            .expect("set-times must answer the guest")
    }

    /// The names a listing of `dir` hands the guest, in order.
    fn list(&mut self, dir: Descriptor) -> Result<Vec<String>, ErrorCode> {
        let stream = self
            .host()
            .read_directory(dir.handle())
            .into_answer()
            .expect("read-directory must answer the guest")?;
        let mut names = Vec::new();
        while let Some(entry) = self
            .host()
            .read_directory_entry(again(&stream))
            .into_answer()
            .expect("read-directory-entry must answer the guest")?
        {
            names.push(entry.name);
        }
        Ok(names)
    }
}

/// A time set to now where `now`, or left.
fn time(now: bool) -> NewTimestamp {
    if now {
        NewTimestamp::Now
    } else {
        NewTimestamp::NoChange
    }
}

/// A Mount at `/` over `filesystem`.
fn root_mount(filesystem: Arc<dyn FileSystemType>, access: Access) -> Grant {
    grant(filesystem, access, None)
}

/// A Mount at `/` over `filesystem` whose `policy` decides.
fn root_mount_with_policy(
    filesystem: Arc<dyn FileSystemType>,
    access: Access,
    policy: Arc<dyn for<'a> Policy<MountRequest<'a>>>,
) -> Grant {
    grant(filesystem, access, Some(policy))
}

fn tmpfs_holding(entries: &[(&str, &str)]) -> Arc<Tmpfs> {
    Arc::new(entries.iter().copied().collect())
}

/// A guest over `host`'s directory as a read-write Bind Mount, or as an
/// Overlay's lower Bind Layer beneath an empty upper.
fn beneath(host: &LinkedBeneath, overlay: bool) -> Guest {
    let directory = Arc::new(Bind::new(&host.0).expect("the host directory must open"));
    let filesystem: Arc<dyn FileSystemType> = if overlay {
        Arc::new(
            Overlay::new(
                vec![Filesystem::new(directory).expect("the instance must stand")],
                Some(Filesystem::new(Tmpfs::new()).expect("the instance must stand")),
            )
            .expect("an upper over a lower Layer must make a view"),
        )
    } else {
        directory
    };
    Guest::new(&[root_mount(filesystem, Access::ReadWrite)])
}

/// A host directory of its own holding `file.txt` as a link to `target`,
/// made by `make_target`, and a guest handed it as a Bind Mount taking
/// `access` and `policy`.
fn mount_link(
    name: &str,
    make_target: fn(&std::path::Path),
    access: Access,
    policy: Option<Arc<dyn for<'a> Policy<MountRequest<'a>>>>,
) -> (HostDir, Guest) {
    let host = HostDir::new(&format!("p2-granted-{name}"));
    make_target(&host.join("target"));
    symlink("target", host.join("file.txt"));
    let directory = Bind::new(&host).expect("the host directory must open");
    let guest = Guest::new(&[grant(Arc::new(directory), access, policy)]);
    (host, guest)
}

// @behavior RT-075
#[test]
fn a_guest_holding_a_mount_holds_one_preopen_the_root() {
    let at = |path: &str| {
        Grant::Mount(
            Mount::new(
                path,
                Filesystem::new(Tmpfs::new()).expect("the instance must stand"),
                Access::Read,
            )
            .expect("the path is a guest path"),
        )
    };
    let mut guest = Guest::new(&[at("/data"), at("/tmp")]);
    let names: Vec<String> = guest.preopens().into_iter().map(|(_, name)| name).collect();
    assert_eq!(
        names,
        ["/"],
        "Mounts at /data and /tmp must hand wasi:filesystem/preopens the root / alone"
    );
}

// @behavior RT-076
#[test]
fn a_guest_reads_a_file_beneath_a_mount() {
    let mut guest = Guest::new(&[root_mount(
        tmpfs_holding(&[("file.txt", "granted")]),
        Access::Read,
    )]);
    assert_eq!(
        guest.read_file("file.txt"),
        Ok(b"granted".to_vec()),
        "a file read beneath a Mount through wasi:filesystem must read the Tmpfs's content"
    );
}

// @behavior RT-077
#[test]
fn a_guest_writes_a_file_beneath_a_read_write_mount() {
    let tmpfs = Arc::new(Tmpfs::new());
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    assert_eq!(
        guest.write_file("file.txt", b"hello"),
        Ok(5),
        "the write must succeed"
    );
    assert_eq!(
        contents(&host(&tmpfs), "file.txt").as_deref(),
        Some(&b"hello"[..]),
        "a file written beneath a read-write Mount through wasi:filesystem must land in the \
         Tmpfs"
    );
}

// @behavior RT-079
#[test]
fn a_dotdot_at_the_guests_root_stays_there() {
    let mut guest = Guest::new(&[root_mount(
        tmpfs_holding(&[("file.txt", "granted")]),
        Access::Read,
    )]);
    assert_eq!(
        guest.read_file("../file.txt"),
        Ok(b"granted".to_vec()),
        "a path climbing above the guest's root through wasi:filesystem must open what the root \
         holds, as Linux's `..` at a task's root stays there"
    );
}

// @behavior RT-080
#[test]
fn a_policy_refusing_an_open_answers_access_denied() {
    let mut guest = Guest::new(&[root_mount_with_policy(
        tmpfs_holding(&[("file.txt", "granted")]),
        Access::Read,
        Arc::new(Refuses("/file.txt")),
    )]);
    assert_eq!(
        guest.read_file("file.txt"),
        Err(ErrorCode::Access),
        "an open a Mount's Policy refuses through wasi:filesystem must answer access"
    );
}

// @behavior RT-081
#[test]
fn a_policy_cannot_widen_a_mounts_access() {
    let tmpfs = Arc::new(Tmpfs::new());
    let mut guest = Guest::new(&[root_mount_with_policy(
        tmpfs.clone(),
        Access::Read,
        Arc::new(AllowsAll),
    )]);
    assert_eq!(
        (
            guest.write_file("file.txt", b"hello"),
            contents(&host(&tmpfs), "file.txt")
        ),
        (Err(ErrorCode::ReadOnly), None),
        "a write a Policy allows beneath a read-only Mount through wasi:filesystem must answer \
         read-only and leave nothing behind"
    );
}

// @behavior RT-082
#[test]
fn every_invocation_reaches_the_filesystem_its_mount_holds() {
    let tmpfs = Arc::new(Tmpfs::new());
    let grants = [root_mount(tmpfs, Access::ReadWrite)];
    assert_eq!(
        Guest::new(&grants).write_file("file.txt", b"hello"),
        Ok(5),
        "the write must succeed"
    );
    assert_eq!(
        Guest::new(&grants).read_file("file.txt"),
        Ok(b"hello".to_vec()),
        "a file an earlier invocation wrote beneath a Mount over a Tmpfs must be read by the next \
         invocation through wasi:filesystem"
    );
}
