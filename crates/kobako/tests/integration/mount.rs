//! Integration coverage for `Sandbox::mount` and `Context::mount`: a
//! Filesystem the guest's `File` reaches beneath the mounted path, the
//! registration rules a mount shares with `bind`, and a policy deciding
//! each open.
#![cfg(all(feature = "msgpack", feature = "wasmtime"))]

use std::sync::Arc;

use crate::common::real_sandbox;
use kobako::filesystem::{
    Dentry, DirContext, DirEntry, FileOperations, FileSystemType, FileType, Inode, InodeOperations,
    Kiocb, Kstat, Lookup, OpenHow, Tmpfs,
};
use kobako::msgpack::Value;
use kobako::{Access, ArgumentKind, Errno, Error, Filesystem, MountRequest, Profile, Sandbox};
use kobako_runtime::dispatch::DispatchHandler;
use kobako_runtime::error::InvokeError;
use kobako_runtime::grant::Grant;
use kobako_runtime::runtime::{Entry, Runtime};
use kobako_runtime::snapshot::Snapshot;
use kobako_transport::envelope::Preamble;

const READ_NOTE: &str = r#"File.read("/data/note.txt")"#;
const RESCUE_DENIAL: &str =
    r#"begin; File.read("/data/note.txt"); rescue Errno::EACCES; "denied"; end"#;

fn tmpfs(contents: &str) -> Arc<Filesystem> {
    Filesystem::new([("note.txt", contents)].into_iter().collect::<Tmpfs>())
        .expect("the instance must stand")
}

fn sandbox_with_note() -> Option<Sandbox> {
    let mut sandbox = real_sandbox()?;
    sandbox
        .mount("/data", tmpfs("hello"), Access::Read)
        .expect("mount a Tmpfs at /data");
    Some(sandbox)
}

fn text(value: Value) -> String {
    match value {
        Value::Str(text) => text,
        other => panic!("expected a String, got {other:?}"),
    }
}

/// A runtime that presents no filesystem, so it never reaches a guest.
struct LacksFilesystem;

impl Runtime for LacksFilesystem {
    fn invoke(
        &self,
        _entry: Entry<'_>,
        _preamble: &Preamble,
        _handler: Option<Arc<dyn DispatchHandler>>,
        _grants: &[Grant],
        _recorder: Option<Arc<dyn kobako_runtime::Recorder>>,
    ) -> Result<Snapshot, InvokeError> {
        unreachable!("a mount is refused before any invocation")
    }

    fn profile(&self) -> Profile {
        Profile::Hermetic
    }
}

// @behavior MT-001
#[test]
fn a_mounted_filesystem_is_reachable_from_the_guest() {
    let Some(sandbox) = sandbox_with_note() else {
        return;
    };
    let value = sandbox.eval(READ_NOTE).unwrap().value().unwrap();

    assert_eq!(
        text(value),
        "hello",
        "a file in a Tmpfs mounted through Sandbox::mount must be read by the guest's File"
    );
}

// @behavior MT-002
#[test]
fn a_mount_after_the_first_invocation_is_refused() {
    let Some(mut sandbox) = sandbox_with_note() else {
        return;
    };
    sandbox.eval("nil").unwrap();

    assert!(
        matches!(
            sandbox.mount("/more", tmpfs(""), Access::Read),
            Err(Error::Sealed(_))
        ),
        "Sandbox::mount after the first invocation must be refused as sealed"
    );
}

// @behavior MT-003
#[test]
fn a_mount_path_that_is_not_absolute_is_refused() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    for at in ["data", "/data/../etc", "/data/", "/a//b"] {
        assert!(
            matches!(
                sandbox.mount(at, tmpfs(""), Access::Read),
                Err(Error::Argument {
                    kind: ArgumentKind::Path,
                    ..
                })
            ),
            "Sandbox::mount at {at:?} must be refused as no absolute guest path"
        );
    }
}

// @behavior MT-004
#[test]
fn a_path_mounted_twice_is_refused() {
    let Some(mut sandbox) = sandbox_with_note() else {
        return;
    };
    assert!(
        matches!(
            sandbox.mount("/data", tmpfs(""), Access::Read),
            Err(Error::Argument {
                kind: ArgumentKind::Taken,
                ..
            })
        ),
        "Sandbox::mount at a path already mounted must be refused"
    );
}

// The outer Tmpfs holds its own `inner/note.txt`, so only the innermost
// Mount answering keeps the read from reaching it.
// @behavior MT-005
#[test]
fn a_mount_nested_inside_another_reaches_its_own_filesystem() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    let outer = Filesystem::new([("inner/note.txt", "outer")].into_iter().collect::<Tmpfs>())
        .expect("the instance must stand");
    sandbox
        .mount("/data", outer, Access::Read)
        .expect("mount a Tmpfs at /data");
    sandbox
        .mount("/data/inner", tmpfs("inner"), Access::Read)
        .expect("mount a Tmpfs beneath /data");
    let value = sandbox
        .eval(r#"File.read("/data/inner/note.txt")"#)
        .unwrap()
        .value()
        .unwrap();

    assert_eq!(
        text(value),
        "inner",
        "a file read beneath a Sandbox::mount nested inside another must come from the inner \
         Filesystem"
    );
}

// @behavior MT-006
#[test]
fn a_runtime_presenting_no_filesystem_refuses_the_mount() {
    let mut sandbox = Sandbox::with_runtime(LacksFilesystem, Profile::Hermetic).unwrap();

    assert!(
        matches!(
            sandbox.mount("/data", tmpfs(""), Access::Read),
            Err(Error::Setup(_))
        ),
        "Sandbox::mount over a runtime supporting no Mount must fail as Setup"
    );
}

// @behavior MT-051
#[test]
fn a_mount_whose_directories_above_it_stand_nowhere_fails_the_run() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .mount("/data", tmpfs("hello"), Access::Read)
        .expect("mount a Tmpfs at /data");
    sandbox
        .mount("/data/x/y", tmpfs("inner"), Access::Read)
        .expect("mount a Tmpfs at /data/x/y");

    let failure = sandbox.eval("nil").err();
    assert!(
        matches!(&failure, Some(Error::Setup(setup))
            if setup.to_string().contains(r#""/data/x/y" stands nowhere: ENOENT"#)),
        "Sandbox::eval with a mount beneath a directory its parent lacks must fail naming it, \
         not {failure:?}"
    );
}

// @behavior MT-051
#[test]
fn a_mount_landing_on_a_file_fails_the_run() {
    let Some(mut sandbox) = sandbox_with_note() else {
        return;
    };
    sandbox
        .mount("/data/note.txt", tmpfs("inner"), Access::Read)
        .expect("mount a Tmpfs at /data/note.txt");

    let failure = sandbox.eval("nil").err();
    assert!(
        matches!(&failure, Some(Error::Setup(setup))
            if setup.to_string().contains(r#""/data/note.txt" stands nowhere: ENOTDIR"#)),
        "Sandbox::eval with a mount landing on a file beneath its parent must fail naming it \
         and ENOTDIR, not {failure:?}"
    );
}

// @behavior MT-028
#[test]
fn a_policy_cannot_make_a_read_only_mount_writable() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    let asked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = asked.clone();
    sandbox
        .mount_with_policy(
            "/data",
            tmpfs("hello"),
            Access::Read,
            Arc::new(move |request: &MountRequest<'_>| {
                if request.access == Access::ReadWrite {
                    seen.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                true
            }),
        )
        .unwrap();
    let value = sandbox
        .eval(r#"begin; File.write("/data/new.txt", "x"); rescue Errno::EROFS; "read-only"; end"#)
        .unwrap()
        .value()
        .unwrap();

    assert_eq!(
        (text(value), asked.load(std::sync::atomic::Ordering::SeqCst)),
        ("read-only".to_string(), false),
        "a write beneath a Sandbox::mount_with_policy mount given Access::Read must raise Errno::EROFS \
         even when the policy allows everything, without asking the policy about the change"
    );
}

// @behavior MT-007
#[test]
fn a_policy_refusing_an_open_denies_it_and_the_script_goes_on() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .mount_with_policy(
            "/data",
            tmpfs("hello"),
            Access::ReadWrite,
            Arc::new(|_: &MountRequest<'_>| false),
        )
        .unwrap();
    let value = sandbox.eval(RESCUE_DENIAL).unwrap().value().unwrap();

    assert_eq!(
        text(value),
        "denied",
        "an open a Sandbox::mount_with_policy policy refuses must reach the guest as Errno::EACCES"
    );
}

// @behavior MT-009
#[test]
fn a_context_replaces_a_mount_for_its_invocation_only() {
    let Some(sandbox) = sandbox_with_note() else {
        return;
    };
    let replaced = sandbox
        .eval_with(READ_NOTE, |ctx| {
            ctx.mount("/data", tmpfs("other"), Access::Read)
        })
        .unwrap()
        .value()
        .unwrap();
    let next = sandbox.eval(READ_NOTE).unwrap().value().unwrap();

    assert_eq!(
        (text(replaced), text(next)),
        ("other".to_string(), "hello".to_string()),
        "Context::mount must replace the mount for its own invocation and leave the next \
         reading the Sandbox's own mount"
    );
}

/// One read-only file, `note.txt`, written against `kobako::filesystem`
/// alone, as a Host App brings a Filesystem of its own.
struct HoldsOneNote(&'static [u8]);

struct ReadsNote(&'static [u8]);

impl FileOperations for ReadsNote {
    fn read_iter(&mut self, iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        let rest = usize::try_from(iocb.pos)
            .ok()
            .and_then(|pos| self.0.get(pos..))
            .unwrap_or_default();
        let read = rest.len().min(buf.len());
        buf[..read].copy_from_slice(&rest[..read]);
        iocb.pos += read as u64;
        Ok(read)
    }

    fn write_iter(&mut self, _iocb: &mut Kiocb, _buf: &[u8]) -> Result<usize, Errno> {
        Err(Errno::ReadOnlyFilesystem)
    }
}

/// The directory holding `note.txt`.
impl FileSystemType for HoldsOneNote {
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

impl InodeOperations for HoldsOneNote {
    fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, Errno> {
        Ok(Kstat::new(FileType::Dir, 0))
    }

    fn lookup(&self, dentry: &Dentry) -> Result<Lookup, Errno> {
        Ok(match dentry.name().as_str() {
            "note.txt" => {
                let found = Kstat::new(FileType::RegFile, self.0.len() as u64);
                Lookup::Found(Inode::new(&found, Arc::new(OpensNote(self.0))))
            }
            _ => Lookup::Absent,
        })
    }

    fn open(&self, _dentry: &Dentry, _options: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        Ok(Box::new(ListsNote))
    }
}

/// The directory holding `note.txt`, open.
struct ListsNote;

impl FileOperations for ListsNote {
    fn has_iterate_shared(&self) -> bool {
        true
    }

    fn iterate_shared(&mut self, dentry: &Dentry, ctx: &mut DirContext<'_>) -> Result<(), Errno> {
        if kobako_runtime::vfs::dir_emit_dots(dentry, ctx)
            && ctx.pos() == 2
            && ctx.dir_emit(&DirEntry::new("note.txt", FileType::RegFile))
        {
            ctx.set_pos(3);
        }
        Ok(())
    }
}

/// `note.txt` itself.
struct OpensNote(&'static [u8]);

impl InodeOperations for OpensNote {
    fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, Errno> {
        Ok(Kstat::new(FileType::RegFile, self.0.len() as u64))
    }

    fn open(&self, _dentry: &Dentry, _options: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        Ok(Box::new(ReadsNote(self.0)))
    }
}

// @behavior MT-021
#[test]
fn a_filesystem_a_rust_host_app_writes_mounts_like_the_kinds_kobako_ships() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .mount(
            "/data",
            Filesystem::new(HoldsOneNote(b"written in rust")).expect("the instance must stand"),
            Access::Read,
        )
        .unwrap();

    assert_eq!(
        text(sandbox.eval(READ_NOTE).unwrap().value().unwrap()),
        "written in rust",
        "a Filesystem a Host App implements against kobako::filesystem, mounted through \
         Sandbox::mount, must answer the guest's File"
    );
}

// @behavior MT-010
#[test]
fn a_context_cannot_mount_a_path_the_sandbox_never_mounted() {
    let Some(sandbox) = sandbox_with_note() else {
        return;
    };
    let result = sandbox.eval_with("nil", |ctx| ctx.mount("/other", tmpfs(""), Access::Read));

    assert!(
        matches!(
            result,
            Err(Error::Argument {
                kind: ArgumentKind::Undeclared,
                ..
            })
        ),
        "Context::mount at a path the Sandbox never mounted must be refused before the guest runs"
    );
}
