//! The bundled guest's `File` over a Mount: what a script reads and
//! writes beneath a mounted path, and how it fails where nothing is
//! mounted, nothing is there, or the Mount only reads.

use crate::support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use kobako_runtime::filesystem::{
    FileOperations, FileSystemType, FileType, Filesystem, Finish, InodeOperations, Kiocb, Kstat,
    Lookup, OpenHow, Tmpfs,
};
use kobako_runtime::grant::Grant;
use kobako_runtime::mount::{Access, Mount};
use kobako_runtime::security::prepare_creds;
use kobako_runtime::vfs::Inode;
use kobako_runtime::vfs::{self, Dentry, Path};
use kobako_runtime::{Completion, Entry, Errno, Runtime, SealedPreamble};
use kobako_transport::envelope::{Flag, Outcome, Preamble};

/// What one script left: its printed output, or the class of the
/// exception it ended with. `None` when the Guest Binary is not built.
fn run(source: &str, grants: &[Grant], flags: Vec<Flag>) -> Option<Result<String, String>> {
    let driver = support::bundled_driver()?;
    let mut preamble = Preamble::default();
    preamble.flags = flags;
    let snapshot = driver
        .invoke(
            Entry::eval(|message| message.extend_from_slice(source.as_bytes())),
            &SealedPreamble::new(&preamble),
            None,
            grants,
            None,
        )
        .expect("the invocation must start");
    let Completion::Outcome(outcome) = snapshot.completion else {
        panic!("the invocation must answer rather than trap");
    };
    Some(match outcome {
        Outcome::Ok(_) => Ok(String::from_utf8(snapshot.stdout.bytes).expect("stdout is UTF-8")),
        Outcome::Panic(panic) => Err(panic.error.name),
        Outcome::Unsupported(_) => panic!("the bundled guest serves eval"),
    })
}

fn mount(filesystem: Arc<dyn FileSystemType>, access: Access) -> Grant {
    Grant::Mount(
        Mount::new(
            "/data",
            Filesystem::new(filesystem).expect("the instance must stand"),
            access,
        )
        .expect("/data is a guest path"),
    )
}

fn note_tmpfs() -> Arc<Tmpfs> {
    Arc::new([("note.txt", "hello\nworld\n")].into_iter().collect())
}

/// The root of `filesystem` as the host reaches it through the VFS.
fn host<F: FileSystemType>(filesystem: &Arc<F>) -> Path {
    let filesystem = Filesystem::new(filesystem.clone()).expect("the instance must stand");
    let mount = Mount::new("/data", filesystem, Access::Read).expect("/data is a guest path");
    Path::root(mount.mnt())
}

fn contents<F: FileSystemType>(filesystem: &Arc<F>, path: &str) -> Vec<u8> {
    let mut how = OpenHow::default();
    how.read = true;
    let op = vfs::build_open_flags(&how).expect("a read means an open");
    let Ok(mut file) = vfs::do_file_open(&prepare_creds(&[], None), &host(filesystem), path, &op)
    else {
        panic!("the file must exist");
    };
    let mut buf = vec![0; 64];
    let read = file.pread(&mut buf, 0).expect("the file must read");
    buf.truncate(read);
    buf
}

// @behavior FL-001
#[test]
fn a_script_reads_a_file_beneath_a_mounted_path() {
    let Some(answer) = run(
        r#"print File.read("/data/note.txt")"#,
        &[mount(note_tmpfs(), Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("hello\nworld\n".to_string()),
        "File.read beneath a Mount through the bundled guest must read the file"
    );
}

// @behavior FL-002
#[test]
fn a_script_writes_a_file_beneath_a_read_write_mount() {
    let tmpfs = Arc::new(Tmpfs::new());
    let Some(answer) = run(
        r#"print File.open("/data/out.txt", "w") { |f| f.write("kept"); :done }"#,
        &[mount(tmpfs.clone(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("done".to_string()),
        "File.open must answer its block's value"
    );
    assert_eq!(
        contents(&tmpfs, "out.txt"),
        b"kept",
        "a file written in File.open's block through the bundled guest must land in the Tmpfs"
    );
}

// @behavior FL-003
#[test]
fn a_script_reads_a_file_line_by_line() {
    let Some(answer) = run(
        r#"File.open("/data/note.txt") { |f| f.each_line { |line| print line.upcase } }; nil"#,
        &[mount(note_tmpfs(), Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("HELLO\nWORLD\n".to_string()),
        "IO#each_line on a File through the bundled guest must yield each line"
    );
}

// @behavior FL-004
#[test]
fn opening_a_file_with_nothing_mounted_is_unimplemented() {
    let Some(answer) = run(r#"File.open("/data/note.txt")"#, &[], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Err("NotImplementedError".to_string()),
        "File.open with no Mount through the bundled guest must raise \
         NotImplementedError"
    );
}

// @behavior FL-005
#[test]
fn opening_a_missing_file_raises_enoent() {
    let Some(answer) = run(
        r#"File.read("/data/missing.txt")"#,
        &[mount(note_tmpfs(), Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Err("Errno::ENOENT".to_string()),
        "File.read of a path a Mount does not hold through the bundled guest must raise \
         Errno::ENOENT"
    );
}

// @behavior FL-006
#[test]
fn writing_beneath_a_read_only_mount_raises_erofs() {
    let Some(answer) = run(
        r#"File.write("/data/note.txt", "changed")"#,
        &[mount(note_tmpfs(), Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Err("Errno::EROFS".to_string()),
        "File.write beneath a read-only Mount through the bundled guest must raise Errno::EROFS"
    );
}

// The write goes through an open file, so `IO#write` itself must raise,
// not only `File.write`.
// @behavior FL-012
#[test]
fn a_write_past_a_mounts_space_raises_enospc() {
    let full = Arc::new(Tmpfs::new().with_size(Some(4)));
    let Some(answer) = run(
        r#"File.open("/data/note.txt", "w") { |file| file.write("five!") }"#,
        &[mount(full, Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Err("Errno::ENOSPC".to_string()),
        "IO#write past a Tmpfs's limit through the bundled guest must raise Errno::ENOSPC"
    );
}

// A name at NAME_MAX still lands, so the refusal is the limit and not
// the name's length alone.
// @behavior FL-013
#[test]
fn a_name_or_path_past_linuxs_limits_raises_enametoolong() {
    let script = r#"
        answers = [255, 256].map do |length|
          begin
            File.write("/data/" + "x" * length, "")
            :written
          rescue Errno::ENAMETOOLONG
            :too_long
          end
        end
        begin
          File.read("/data/" + "d/" * 2048)
        rescue Errno::ENAMETOOLONG
          answers << :too_long
        end
        print answers.inspect
    "#;
    let Some(answer) = run(
        script,
        &[mount(Arc::new(Tmpfs::new()), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("[:written, :too_long, :too_long]".to_string()),
        "a name past 255 bytes or a path past 4095 through the bundled guest's File must raise \
         Errno::ENAMETOOLONG"
    );
}

// EBUSY once had no class in the guest, so the script saw an IOError.
// @behavior FL-014
#[test]
fn a_code_the_engine_answers_raises_its_own_errno() {
    let Some(answer) = run(
        r#"File.rename("/data/.", "/data/moved")"#,
        &[mount(note_tmpfs(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Err("Errno::EBUSY".to_string()),
        "File.rename of `.` beneath a Mount through the bundled guest must raise Errno::EBUSY"
    );
}

// @behavior FL-007
#[test]
fn a_file_is_an_io() {
    let Some(answer) = run(r#"print(File.superclass == IO)"#, &[], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("true".to_string()),
        "File in the bundled guest must descend from IO"
    );
}

// @behavior FL-008
#[test]
fn the_disable_file_flag_removes_file() {
    let flag = Flag {
        name: "disable_file".into(),
        value: String::new(),
        critical: true,
    };
    let Some(answer) = run(r#"print Object.const_defined?(:File)"#, &[], vec![flag]) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("false".to_string()),
        "the disable_file flag through the bundled guest must leave no File constant"
    );
}

// @behavior FL-009
#[test]
fn an_io_may_stand_for_a_file_the_guest_opened() {
    let Some(answer) = run(
        r#"File.open("/data/note.txt") { |f| print IO.new(f.fileno, "r").read }; nil"#,
        &[mount(note_tmpfs(), Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("hello\nworld\n".to_string()),
        "IO.new over a file the guest opened through the bundled guest must read that file"
    );
}

// The file keeping its content shows `wx` refused before truncating,
// which a plain `w` would have done.
// @behavior FL-024
#[test]
fn an_exclusive_create_refuses_a_file_already_there() {
    let tmpfs = note_tmpfs();
    let Some(answer) = run(
        r#"File.open("/data/note.txt", "wx") { |f| f.write("lost") }"#,
        &[mount(tmpfs.clone(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        (answer, contents(&tmpfs, "note.txt")),
        (Err("Errno::EEXIST".to_string()), b"hello\nworld\n".to_vec()),
        "File.open with wx of a file already there through the bundled guest must raise \
         Errno::EEXIST and leave the file as it was"
    );
}

// @behavior FL-025
#[test]
fn an_exclusive_create_makes_a_file_nothing_is_at() {
    let tmpfs = Arc::new(Tmpfs::new());
    let Some(answer) = run(
        r#"File.open("/data/lock", "w+x") { |f| f.write("mine") }; nil"#,
        &[mount(tmpfs.clone(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        (answer, contents(&tmpfs, "lock")),
        (Ok(String::new()), b"mine".to_vec()),
        "File.open with w+x of a path nothing is at through the bundled guest must create the \
         file with what was written"
    );
}

// `bw` puts a modifier before the access, and `wbt` names both newline
// modes, so only a reader keeping CRuby's order and exclusion refuses them.
// @behavior FL-026
#[test]
fn an_access_mode_cruby_refuses_raises_argument_error() {
    let script = r#"
        answers = %w[xw rx r+x ax bw wbt].map do |mode|
          begin
            File.open("/data/note.txt", mode) { }
            "opened"
          rescue ArgumentError => e
            e.message
          end
        end
        print answers.join(",")
    "#;
    let Some(answer) = run(
        script,
        &[mount(note_tmpfs(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(
            "invalid access mode xw,invalid access mode rx,invalid access mode r+x,\
            invalid access mode ax,invalid access mode bw,invalid access mode wbt"
                .to_string()
        ),
        "File.open with an access mode CRuby refuses through the bundled guest must raise \
         ArgumentError naming the mode"
    );
}

// @behavior FL-027
#[test]
fn an_integer_mode_opens_by_its_file_constants_flags() {
    let tmpfs = note_tmpfs();
    let Some(answer) = run(
        r#"File.open("/data/note.txt", File::WRONLY | File::CREAT | File::EXCL) { }"#,
        &[mount(tmpfs.clone(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        (answer, contents(&tmpfs, "note.txt")),
        (Err("Errno::EEXIST".to_string()), b"hello\nworld\n".to_vec()),
        "File.open with WRONLY | CREAT | EXCL of a file already there through the bundled guest \
         must raise Errno::EEXIST and leave the file as it was"
    );
}

// EXCL alone asks no create, so the open finds nothing rather than
// making the file an exclusive create would.
// @behavior FL-028
#[test]
fn an_exclusive_open_without_create_makes_no_file() {
    let tmpfs = Arc::new(Tmpfs::new());
    let Some(answer) = run(
        r#"File.open("/data/lock", File::RDONLY | File::EXCL) { }"#,
        &[mount(tmpfs.clone(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        (
            answer,
            vfs::vfs_fstatat(&prepare_creds(&[], None), &host(&tmpfs), "lock", false).is_err()
        ),
        (Err("Errno::ENOENT".to_string()), true),
        "File.open with RDONLY | EXCL of a path nothing is at through the bundled guest must \
         raise Errno::ENOENT and make no file"
    );
}

// 0o4000 is CRuby's `NONBLOCK` on Linux, a flag kobako does not honor, so
// ignoring it would open differently than CRuby. `WRONLY | RDWR` names
// no access mode on Linux.
// @behavior FL-029
#[test]
fn an_integer_mode_with_a_flag_file_constants_lacks_raises_einval() {
    let script = r#"
        answers = [File::RDONLY | 0o4000, File::WRONLY | File::RDWR].map do |mode|
          begin
            File.open("/data/note.txt", mode) { }
            "opened"
          rescue => e
            e.class.to_s
          end
        end
        print answers.join(",")
    "#;
    let Some(answer) = run(
        script,
        &[mount(note_tmpfs(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("Errno::EINVAL,Errno::EINVAL".to_string()),
        "File.open with a mode bit no File::Constants flag names, or with WRONLY beside RDWR, \
         through the bundled guest must raise Errno::EINVAL"
    );
}

// CRuby's `RDONLY` is zero, so beside `WRONLY` it asks nothing more.
// @behavior FL-031
#[test]
fn rdonly_beside_wronly_opens_to_write_only() {
    let tmpfs = note_tmpfs();
    let script = r#"
        File.open("/data/note.txt", File::RDONLY | File::WRONLY) do |file|
          file.write("J")
          begin
            file.read
          rescue IOError => e
            print e.class
          end
        end
    "#;
    let Some(answer) = run(
        script,
        &[mount(tmpfs.clone(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        (answer, contents(&tmpfs, "note.txt")),
        (Ok("IOError".to_string()), b"Jello\nworld\n".to_vec()),
        "File.open with RDONLY | WRONLY through the bundled guest must write and raise IOError \
         on a read"
    );
}

// Neither open asks to write, so only a mode that reaches the host as it
// stands, rather than one refused before it leaves the guest, changes
// the Tmpfs.
// @behavior FL-032
#[test]
fn an_integer_mode_may_create_or_truncate_without_asking_to_write() {
    let tmpfs = note_tmpfs();
    let script = r#"
        File.open("/data/lock", File::CREAT | File::EXCL) { }
        File.open("/data/note.txt", File::RDONLY | File::TRUNC) { }
    "#;
    let Some(answer) = run(
        script,
        &[mount(tmpfs.clone(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        (
            answer,
            contents(&tmpfs, "lock"),
            contents(&tmpfs, "note.txt")
        ),
        (Ok(String::new()), Vec::new(), Vec::new()),
        "File.open with CREAT | EXCL of a new path and with RDONLY | TRUNC of a file through the \
         bundled guest must make the new file empty and empty the file"
    );
}

// @behavior FL-033
#[test]
fn a_path_holding_a_nul_byte_raises_argument_error() {
    let script = r#"
        path = "/data/note.txt\0x"
        calls = [-> { File.open(path) { } }, -> { File.read(path) }, -> { File.write(path, "x") },
                 -> { File.exist?(path) }, -> { File.stat(path) }, -> { Dir.exist?(path) },
                 -> { Dir.children(path) }]
        print calls.map { |call| begin; call.call; "none"; rescue Exception => e; e.class.to_s; end }.join(",")
    "#;
    let Some(answer) = run(
        script,
        &[mount(note_tmpfs(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(
            "ArgumentError,ArgumentError,ArgumentError,ArgumentError,ArgumentError,ArgumentError,\
            ArgumentError"
                .to_string()
        ),
        "File.open, File.read, File.write, File.exist?, File.stat, Dir.exist?, and Dir.children of a \
         path holding a NUL byte through the bundled guest must each raise ArgumentError"
    );
}

// The values are CRuby's on Linux, so a script built from numbers it saw
// there opens the same way.
// @behavior FL-030
#[test]
fn file_constants_names_the_flags_an_open_and_a_glob_honor() {
    let script = r##"
        names = File::Constants.constants.sort
        print names.map { |name| "#{name}=#{File::Constants.const_get(name)}" }.join(","),
              " ", IO.include?(File::Constants)
    "##;
    let Some(answer) = run(script, &[], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(
            "APPEND=1024,CREAT=64,EXCL=128,FNM_CASEFOLD=8,FNM_DOTMATCH=4,FNM_EXTGLOB=16,\
            FNM_NOESCAPE=1,FNM_PATHNAME=2,FNM_SHORTNAME=0,FNM_SYSCASE=0,RDONLY=0,RDWR=2,TRUNC=512,\
            WRONLY=1 true"
                .to_string()
        ),
        "File::Constants in the bundled guest must name the seven flags an open honors and the \
         FNM_ flags a glob takes at CRuby's Linux values, and IO must include it"
    );
}

/// A Tmpfs whose every open file is handed through `wrap` first.
struct WrapsFiles<W> {
    inner: Arc<dyn InodeOperations>,
    wrap: Arc<W>,
}

impl<W> WrapsFiles<W> {
    fn over_note(contents: &str, wrap: W) -> Arc<Self> {
        let tmpfs: Tmpfs = [("note.txt", contents)].into_iter().collect();
        Arc::new(Self {
            inner: Arc::new(tmpfs),
            wrap: Arc::new(wrap),
        })
    }
}

impl<W, F> WrapsFiles<W>
where
    W: Fn(Box<dyn FileOperations>) -> F + Send + Sync + 'static,
    F: FileOperations + 'static,
{
    /// `found` with the entry it names handing its files through `wrap` too.
    fn wrap_found(&self, found: Lookup) -> Lookup {
        match found {
            Lookup::Found(inode) => Lookup::Found(inode.with_ops(Arc::new(Self {
                inner: inode.ops().clone(),
                wrap: self.wrap.clone(),
            }))),
            other => other,
        }
    }
}

impl<W, F> FileSystemType for WrapsFiles<W>
where
    W: Fn(Box<dyn FileOperations>) -> F + Send + Sync + 'static,
    F: FileOperations + 'static,
{
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

impl<W, F> InodeOperations for WrapsFiles<W>
where
    W: Fn(Box<dyn FileOperations>) -> F + Send + Sync + 'static,
    F: FileOperations + 'static,
{
    fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
        self.inner.getattr(dentry)
    }

    fn setattr(
        &self,
        dentry: &Dentry,
        attr: &kobako_runtime::filesystem::Iattr,
    ) -> Result<(), Errno> {
        self.inner.setattr(dentry, attr)
    }

    fn lookup(&self, dentry: &Dentry) -> Result<Lookup, Errno> {
        Ok(self.wrap_found(self.inner.lookup(dentry)?))
    }

    fn open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        let opened = self.inner.open(dentry, how)?;
        if dentry
            .inode()
            .is_none_or(|inode| inode.file_type() == kobako_runtime::filesystem::FileType::Dir)
        {
            return Ok(opened);
        }
        Ok(Box::new((self.wrap)(opened)))
    }

    /// Opens what it made, as a Filesystem ending in `finish_open` does, so the
    /// new file is wrapped too; what it only looked up is handed back wrapped.
    fn atomic_open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Finish, Errno> {
        let (made, created) = match self.inner.atomic_open(dentry, how)? {
            Finish::Open { file, created } => (file, created),
            Finish::NoOpen { created } => (self.inner.open(dentry, how)?, created),
            Finish::Lookup(found) => return Ok(Finish::Lookup(self.wrap_found(found))),
            Finish::Spelled { file, name, inode } => {
                let Lookup::Found(inode) = self.wrap_found(Lookup::Found(inode)) else {
                    unreachable!("a found entry stays found once wrapped");
                };
                let file = Box::new((self.wrap)(file));
                return Ok(Finish::Spelled { file, name, inode });
            }
            _ => unreachable!("Finish has no other end"),
        };
        Ok(Finish::Open {
            file: Box::new((self.wrap)(made)),
            created,
        })
    }
}

struct CountsReads {
    file: Box<dyn FileOperations>,
    reads: Arc<AtomicUsize>,
}

impl FileOperations for CountsReads {
    fn read_iter(&mut self, iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.file.read_iter(iocb, buf)
    }

    fn write_iter(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        self.file.write_iter(iocb, buf)
    }
}

/// Each read reaching the Filesystem crosses the wasm boundary, and one a
/// Host App writes in Ruby re-enters Ruby too, so a read of a length the
/// file holds asks once.
#[test]
fn a_read_of_a_length_asks_the_filesystem_once() {
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    let filesystem = WrapsFiles::over_note(&"x".repeat(6400), move |file| CountsReads {
        file,
        reads: counted.clone(),
    });
    let Some(answer) = run(
        r#"File.open("/data/note.txt") { |f| print f.read(64).size }; nil"#,
        &[mount(filesystem, Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(answer, Ok("64".to_string()));
    assert_eq!(
        reads.load(Ordering::Relaxed),
        1,
        "File#read(64) of a longer file through the bundled guest must ask its Filesystem for one read"
    );
}

/// An open file whose Filesystem refuses to release it, as a database
/// refusing the commit a close stands for.
struct RefusesClose(Box<dyn FileOperations>);

impl FileOperations for RefusesClose {
    fn read_iter(&mut self, iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        self.0.read_iter(iocb, buf)
    }

    fn write_iter(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        self.0.write_iter(iocb, buf)
    }

    fn flush(&mut self) -> Result<(), Errno> {
        Err(Errno::PermissionDenied)
    }
}

/// An open file whose Filesystem refuses to release it as one it does not
/// hold.
struct RefusesCloseAsUnheld(Box<dyn FileOperations>);

impl FileOperations for RefusesCloseAsUnheld {
    fn read_iter(&mut self, iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        self.0.read_iter(iocb, buf)
    }

    fn flush(&mut self) -> Result<(), Errno> {
        Err(Errno::BadDescriptor)
    }
}

/// An open file whose every read fails in a way no error code names.
struct FailsReads(Box<dyn FileOperations>);

impl FileOperations for FailsReads {
    fn read_iter(&mut self, _iocb: &mut Kiocb, _buf: &mut [u8]) -> Result<usize, Errno> {
        Err(Errno::Other("the disk went away".to_string()))
    }

    fn write_iter(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        self.0.write_iter(iocb, buf)
    }
}

// @behavior FL-011
#[test]
fn a_failure_no_error_code_names_raises_eio() {
    let filesystem = WrapsFiles::over_note("hello", FailsReads);
    let Some(answer) = run(
        r#"begin; File.read("/data/note.txt"); rescue Errno::EIO; print "failed"; end; nil"#,
        &[mount(filesystem, Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("failed".to_string()),
        "File.read of a file whose Filesystem fails with no named code through the bundled guest must raise Errno::EIO"
    );
}

// @behavior FL-010
#[test]
fn a_close_the_filesystem_refuses_still_closes_the_scripts_file() {
    const CLOSES: &str = r#"f = File.open("/data/note.txt"); begin; f.close; print "closed"; rescue SystemCallError; print "refused"; end; print f.closed?; nil"#;
    let denied_close = WrapsFiles::over_note("hello", RefusesClose);
    let unheld_close = WrapsFiles::over_note("hello", RefusesCloseAsUnheld);
    let (Some(denied_close), Some(unheld_close)) = (
        run(CLOSES, &[mount(denied_close, Access::Read)], Vec::new()),
        run(CLOSES, &[mount(unheld_close, Access::Read)], Vec::new()),
    ) else {
        return;
    };
    assert_eq!(
        [denied_close, unheld_close],
        [Ok("closedtrue".to_string()), Ok("closedtrue".to_string())],
        "File#close of a file whose Filesystem refuses its close as denied, or as one it does not hold, \
         through the bundled guest must succeed and leave the file closed"
    );
}

/// An open file taking at most three bytes per write, as a Filesystem a
/// Host App writes in Ruby may.
struct WritesInParts(Box<dyn FileOperations>);

impl FileOperations for WritesInParts {
    fn read_iter(&mut self, iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        self.0.read_iter(iocb, buf)
    }

    fn write_iter(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        self.0.write_iter(iocb, &buf[..buf.len().min(3)])
    }
}

// @behavior FL-016
#[test]
fn an_errno_a_script_raises_reads_as_crubys() {
    let script = r#"
        out = []
        begin; raise Errno::ENOENT, "foo"; rescue => e; out << e.message; end
        out << Errno::ENOENT.new.message
        e = SystemCallError.new("failed", 2)
        out << e.class.to_s << e.errno
        print out.inspect
    "#;
    let Some(answer) = run(script, &[mount(note_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"["No such file or directory - foo", "No such file or directory", "Errno::ENOENT", 2]"#
            .to_string()),
        "Errno::ENOENT raised with a message, built bare, and SystemCallError.new with a known \
         number through the bundled guest must read as CRuby's"
    );
}

// No Errno class names 9999, so only the number the error was built with
// can answer `errno`.
// @behavior FL-019
#[test]
fn a_system_call_error_keeps_a_number_no_class_names() {
    let Some(answer) = run(
        r#"e = SystemCallError.new(9999); print [e.class.to_s, e.message, e.errno].inspect"#,
        &[mount(note_tmpfs(), Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"["SystemCallError", "Unknown error 9999", 9999]"#.to_string()),
        "SystemCallError.new with a number no Errno class names through the bundled guest must \
         keep that number as its errno, as CRuby does"
    );
}

// @behavior FL-022
#[test]
fn a_read_length_past_64_bits_raises_range_error() {
    let script = r#"
        begin
          File.open("/data/note.txt") { |f| f.read(2**70) }
        rescue RangeError => e
          print e.class.to_s
        end
    "#;
    let Some(answer) = run(script, &[mount(note_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("RangeError".to_string()),
        "File#read with a length of 2**70 through the bundled guest must raise RangeError, as \
         CRuby does"
    );
}

// The C errno is an `int`, so 2**40 is already past it although it is no
// big integer.
// @behavior FL-023
#[test]
fn a_system_call_error_number_past_the_errno_range_raises_range_error() {
    let script = r#"
        out = [2**40, 2**70].map do |number|
          SystemCallError.new("failed", number)
        rescue RangeError => e
          e.class.to_s
        end
        print out.inspect
    "#;
    let Some(answer) = run(script, &[mount(note_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"["RangeError", "RangeError"]"#.to_string()),
        "SystemCallError.new with a message and 2**40 or 2**70 through the bundled guest must \
         raise RangeError, as CRuby does"
    );
}

// @behavior FL-079
#[test]
fn a_second_linux_name_for_an_errno_is_the_same_class() {
    let script = r#"
        print [Errno::EWOULDBLOCK, Errno::EDEADLOCK, Errno::EOPNOTSUPP].map(&:to_s).inspect
    "#;
    let Some(answer) = run(script, &[mount(note_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"["Errno::EAGAIN", "Errno::EDEADLK", "Errno::ENOTSUP"]"#.to_string()),
        "Errno::EWOULDBLOCK, EDEADLOCK, and EOPNOTSUPP read through the bundled guest must be \
         the classes Linux numbers alike, as CRuby names them"
    );
}

// @behavior FL-080
#[test]
fn every_errno_the_runtime_answers_names_a_class() {
    let script = "print [Errno::ESTALE, Errno::EALREADY, Errno::EHOSTDOWN, Errno::ENONET, \
        Errno::EDQUOT, Errno::EMLINK, Errno::ETXTBSY, Errno::ENFILE].map { |c| [c::Errno, c.new.message] }.inspect";
    let Some(answer) = run(script, &[mount(note_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"[[116, "Stale file handle"], [114, "Operation already in progress"], [112, "Host is down"], [64, "Machine is not on the network"], [122, "Disk quota exceeded"], [31, "Too many links"], [26, "Text file busy"], [23, "Too many open files in system"]]"#.to_string()),
        "Errno::ESTALE, EALREADY, EHOSTDOWN, ENONET, EDQUOT, EMLINK, ETXTBSY, and ENFILE read through the \
         bundled guest must stand for the numbers and messages CRuby on Linux gives them, \
         EHOSTDOWN and ENONET though WASI numbers neither"
    );
}

// @behavior FL-081
#[test]
fn a_system_call_error_takes_its_arguments_as_crubys_does() {
    let script = r#"
        out = [
          -> { SystemCallError.new },
          -> { SystemCallError.new(2**40) },
          -> { Errno::ENOENT.new("m", "f").message },
          -> { Errno::ENOENT.new("m", "f", "g") },
        ].map do |build|
          build.call
        rescue ArgumentError, RangeError => e
          e.class.to_s
        end
        print out.inspect
    "#;
    let Some(answer) = run(script, &[mount(note_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"["ArgumentError", "RangeError", "No such file or directory @ f - m", "ArgumentError"]"#
            .to_string()),
        "SystemCallError.new bare or with 2**40 alone, and Errno::ENOENT.new with a func or three \
         arguments, through the bundled guest must answer as CRuby's do"
    );
}

// @behavior FL-017
#[test]
fn a_read_or_write_a_stream_was_not_opened_for_raises_ioerror() {
    let script = r#"
        out = []
        [-> { File.open("/data/note.txt", "r") { |f| f.write("x") } },
         -> { File.open("/data/note.txt", "w") { |f| f.read } },
         -> { $stdout.read }].each do |call|
          begin; call.call; rescue IOError => e; out << e.message; end
        end
        print out.inspect
    "#;
    let Some(answer) = run(
        script,
        &[mount(note_tmpfs(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(
            r#"["not opened for writing", "not opened for reading", "not opened for reading"]"#
                .to_string()
        ),
        "a write to a file opened with r, a read of one opened with w, and $stdout.read through \
         the bundled guest must raise IOError as CRuby does"
    );
}

// @behavior FL-018
#[test]
fn a_path_that_is_no_valid_utf8_raises_eilseq() {
    let Some(answer) = run(
        r#"File.read("/data/\xff")"#,
        &[mount(note_tmpfs(), Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Err("Errno::EILSEQ".to_string()),
        "File.read of a path holding the byte 0xff through the bundled guest must raise Errno::EILSEQ"
    );
}

/// An open file taking no byte of any write.
struct TakesNoWrite(Box<dyn FileOperations>);

impl FileOperations for TakesNoWrite {
    fn read_iter(&mut self, iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        self.0.read_iter(iocb, buf)
    }

    fn write_iter(&mut self, _iocb: &mut Kiocb, _buf: &[u8]) -> Result<usize, Errno> {
        Ok(0)
    }
}

// @behavior FL-112
#[test]
fn a_write_the_filesystem_takes_none_of_raises_eio() {
    let filesystem = WrapsFiles::over_note("", TakesNoWrite);
    let Some(answer) = run(
        r#"begin; File.open("/data/note.txt", "w") { |f| f.write("hello") }; rescue Errno::EIO; print "failed"; end; nil"#,
        &[mount(filesystem, Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("failed".to_string()),
        "IO#write to a file whose Filesystem takes no byte of a write through the bundled guest must \
         raise Errno::EIO and let the run go on"
    );
}

// @behavior FL-015
#[test]
fn a_write_lands_whole_when_the_filesystem_takes_it_in_parts() {
    let filesystem = WrapsFiles::over_note("", WritesInParts);
    let Some(answer) = run(
        r#"File.open("/data/note.txt", "w") { |f| print f.write("hello world") }; nil"#,
        &[mount(filesystem.clone(), Access::ReadWrite)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        (answer, contents(&filesystem, "note.txt")),
        (Ok("11".to_string()), b"hello world".to_vec()),
        "IO#write to a file whose Filesystem takes three bytes per write through the bundled guest \
         must answer every byte and land them all"
    );
}

/// An open file reporting a length it does not hold, so a script meets a
/// file of several GiB without the test allocating one.
struct ReportsLen(Arc<dyn InodeOperations>, u64);

impl FileSystemType for ReportsLen {
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

impl InodeOperations for ReportsLen {
    fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
        let mut stat = self.0.getattr(dentry)?;
        if stat.file_type == FileType::RegFile {
            stat.size = self.1;
        }
        Ok(stat)
    }

    fn lookup(&self, dentry: &Dentry) -> Result<Lookup, Errno> {
        Ok(match self.0.lookup(dentry)? {
            Lookup::Found(inode) => {
                Lookup::Found(inode.with_ops(Arc::new(Self(inode.ops().clone(), self.1))))
            }
            other => other,
        })
    }

    fn open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        self.0.open(dentry, how)
    }
}

fn three_gib_note() -> Grant {
    let tmpfs: Tmpfs = [("note.txt", "hello")].into_iter().collect();
    mount(Arc::new(ReportsLen(Arc::new(tmpfs), 3 << 30)), Access::Read)
}

// @behavior FL-020
#[test]
fn a_file_past_2_gib_reports_its_whole_size() {
    let Some(answer) = run(
        r#"File.open("/data/note.txt") { |f| print f.size }"#,
        &[three_gib_note()],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("3221225472".to_string()),
        "File#size of a 3 GiB file through the bundled guest must answer 3221225472, not a \
         32-bit ceiling"
    );
}

// @behavior FL-021
#[test]
fn a_position_past_2_gib_is_reported_whole() {
    let Some(answer) = run(
        r#"File.open("/data/note.txt") { |f| f.seek(2147483649); print f.pos }"#,
        &[three_gib_note()],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("2147483649".to_string()),
        "IO#pos after seeking a 3 GiB file to 2 GiB and one byte through the bundled guest \
         must answer 2147483649"
    );
}

// @behavior FL-036
#[test]
fn setting_a_files_position_moves_where_the_next_read_starts() {
    let Some(answer) = run(
        r#"File.open("/data/note.txt") { |f| f.pos = 2; print f.read }"#,
        &[mount(note_tmpfs(), Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("llo\nworld\n".to_string()),
        "IO#pos= 2 over a file of hello and world through the bundled guest must leave the \
         next read at llo"
    );
}

// @behavior FL-037
// Each seek is refused alone, so one that moved or answered another class
// would print its own name in place of `Errno::EINVAL`.
#[test]
fn a_seek_before_the_start_or_by_an_unknown_whence_raises_einval() {
    let Some(answer) = run(
        r#"File.open("/data/note.txt") do |f|
             [-> { f.pos = -1 }, -> { f.seek(-1) }, -> { f.seek(1, 9) }].each do |seek|
               begin
                 seek.call
                 print "moved "
               rescue => e
                 print e.class, " "
               end
             end
           end
           nil"#,
        &[mount(note_tmpfs(), Access::Read)],
        Vec::new(),
    ) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("Errno::EINVAL Errno::EINVAL Errno::EINVAL ".to_string()),
        "IO#pos= -1, IO#seek(-1), and IO#seek(1, 9) through the bundled guest must each raise \
         Errno::EINVAL"
    );
}

fn lines_tmpfs() -> Arc<Tmpfs> {
    Arc::new(
        [("lines.txt", "one\ntwo\n\n\nthree\nfour")]
            .into_iter()
            .collect(),
    )
}

// @behavior FL-082
#[test]
fn a_mode_naming_encodings_opens_as_the_mode_before_them() {
    let script = r#"
        print ["r:UTF-8", "rb:BOM|utf-8"].map { |mode| File.open("/data/note.txt", mode, &:gets) }.inspect
    "#;
    let Some(answer) = run(script, &[mount(note_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"["hello\n", "hello\n"]"#.to_string()),
        "File.open with r:UTF-8 or rb:BOM|utf-8 through the bundled guest must open to read, as \
         CRuby stops reading a mode at its colon"
    );
}

// @behavior FL-083
#[test]
fn the_path_helpers_read_a_name_as_crubys_do() {
    let script = r#"
        print [
          File.extname("foo."), File.extname("..rb"),
          File.join("a//", "/b"), File.join("a", ["b", ["c"]]),
          File.basename("a/\xff").bytes, File.dirname("//a///b"),
        ].inspect
    "#;
    let Some(answer) = run(script, &[mount(note_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"[".", "", "a/b", "a/b/c", [255], "/a"]"#.to_string()),
        "File.extname, File.join, File.basename, and File.dirname through the bundled guest must \
         answer as CRuby's do"
    );
}

// @behavior FL-084
#[test]
fn a_file_reads_lines_as_a_socket_does() {
    let script = r#"
        lines = File.open("/data/lines.txt") do |f|
          [f.gets(chomp: true), f.gets(""), f.gets(3), f.readlines(chomp: true)]
        end
        refused = File.open("/data/lines.txt") do |f|
          f.each_line(0) {}
        rescue ArgumentError => e
          e.message
        end
        print [lines, refused].inspect
    "#;
    let Some(answer) = run(script, &[mount(lines_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(
            r#"[["one", "two\n\n", "thr", ["ee", "four"]], "invalid limit: 0 for each_line"]"#
                .to_string()
        ),
        "File#gets with chomp:, a paragraph separator, and a limit, and File#readlines with chomp:, \
         through the bundled guest must answer as CRuby's do, and each_line(0) must raise"
    );
}

// @behavior FL-085
#[test]
fn a_seek_takes_its_whence_by_name() {
    let script = r#"
        print File.open("/data/lines.txt") { |f| f.seek(-4, :END); [f.pos, f.read] }.inspect
    "#;
    let Some(answer) = run(script, &[mount(lines_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"[16, "four"]"#.to_string()),
        "File#seek with :END through the bundled guest must stand four bytes before the end"
    );
}

// @behavior FL-086
#[test]
fn a_seek_by_a_whence_no_name_stands_for_raises_type_error() {
    let script = r#"
        File.open("/data/lines.txt") do |f|
          f.seek(0, :FOO)
        rescue TypeError => e
          print e.class.to_s
        end
    "#;
    let Some(answer) = run(script, &[mount(lines_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("TypeError".to_string()),
        "File#seek by :FOO through the bundled guest must raise TypeError, as CRuby's NUM2INT \
         refuses a Symbol"
    );
}

// @behavior FL-106
#[test]
fn a_seek_by_a_whence_past_c_int_raises_range_error() {
    let script = r#"
        File.open("/data/lines.txt") do |f|
          f.seek(0, 2**40)
        rescue RangeError => e
          print e.class.to_s
        end
    "#;
    let Some(answer) = run(script, &[mount(lines_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("RangeError".to_string()),
        "File#seek by the whence 2**40 through the bundled guest must raise RangeError, as \
         CRuby's NUM2INT refuses an Integer past C's int"
    );
}

// @behavior FL-105
#[test]
fn a_read_length_given_as_a_float_drops_its_fraction() {
    let script = r#"
        File.open("/data/lines.txt") do |f|
          nan = begin
            f.read(Float::NAN)
          rescue RangeError => e
            e.class.to_s
          end
          print [f.read(2.5), f.pread(2.5, 0), nan].inspect
        end
    "#;
    let Some(answer) = run(script, &[mount(lines_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"["on", "on", "RangeError"]"#.to_string()),
        "File#read and File#pread by 2.5 through the bundled guest must read two bytes, and \
         File#read by NaN must raise RangeError, as CRuby's NUM2LONG reads a length"
    );
}

// @behavior FL-088
#[test]
fn a_number_a_file_call_takes_converts_through_to_int() {
    let script = r#"
        o = Object.new
        def o.to_int = 2
        refused = begin
          File.open("/data/lines.txt") { |f| f.gets(true) }
        rescue TypeError => e
          e.class.to_s
        end
        print [File.open("/data/lines.txt") { |f| f.gets(o) }, refused].inspect
    "#;
    let Some(answer) = run(script, &[mount(lines_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok(r#"["on", "TypeError"]"#.to_string()),
        "File#gets limited by an object answering to_int 2 through the bundled guest must read \
         two bytes, and a limit of true must raise TypeError, as CRuby's NUM2LONG"
    );
}

// @behavior FL-087
#[test]
fn a_seek_reads_a_float_whence_as_the_integer_it_truncates_to() {
    let script = r#"
        print File.open("/data/lines.txt") { |f| f.seek(4); f.seek(2, 1.5); f.pos }.inspect
    "#;
    let Some(answer) = run(script, &[mount(lines_tmpfs(), Access::Read)], Vec::new()) else {
        return;
    };
    assert_eq!(
        answer,
        Ok("6".to_string()),
        "File#seek by the whence 1.5 through the bundled guest must seek from where it stands, \
         as CRuby truncates a Float"
    );
}
