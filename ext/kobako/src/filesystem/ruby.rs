//! A Filesystem a Host App writes in Ruby: any object answering `open`
//! and `stat`, asked through `gvl::reenter` on every call the guest makes.
//!
//! Its methods take the names and shapes of Ruby's own `File`, `Dir`, and
//! `IO`, so a Host App can hand an open call on to a real `::File`. A
//! change method the object lacks answers as read-only; any other method
//! it lacks answers as unsupported. A file's `EOFError` from `pread` is
//! its end, an `Errno` the runtime has a name for is answered as that
//! failure, and any other `StandardError` is answered as `EIO`.

use magnus::value::{Opaque, ReprValue};
use magnus::{
    Error as MagnusError, RArray, RClass, RModule, RString, Ruby, TryConvert, Value, prelude::*,
};

use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kobako_runtime::Errno;
use kobako_runtime::filesystem::Rdir;
use kobako_runtime::filesystem::{
    DentryOperations, DirEntry, FileOperations, FileSystemType, FileType, Filesystem, Finish,
    Iattr, InodeOperations, Kiocb, Kstat, Lookup, OpenHow, RenameFlag,
};
use kobako_runtime::sched::{Task, TaskId};
use kobako_runtime::trace::{EXCEPTION, Key, Value as TraceValue};
use kobako_runtime::vfs::{
    Dentry, DirContext, Identity, Inode, NAME_MAX, Whence, fileid_to_ino, generic_file_llseek,
    generic_read_dir, generic_write_sync, get_anon_bdev, verify_dirent_name,
};

use crate::errors::errno_of;
use crate::pinned_value::PinnedValue;
use crate::runtime::exception_of;
use crate::{gvl, run};

/// The Ruby object behind a Mount or a Layer. Whatever holds it on the
/// Ruby side keeps it alive and in place: the invocation pinning its
/// Mounts, or the Overlay marking its Layers. The object answers by path,
/// so each call asks it by the path the dentry stands at now, as CIFS
/// builds one from the dentry, and a directory opened beneath it is the
/// same object.
#[derive(Clone, Copy)]
pub(crate) struct RubyFilesystem {
    object: Opaque<Value>,
    /// The device a stat without a `dev` names, the object's own, shared by
    /// every directory opened beneath it.
    dev: u64,
    /// Whether the object's `exclusive?` answers true.
    exclusive: bool,
}

impl RubyFilesystem {
    /// The object as a Filesystem, when it answers `open` and `stat`; what
    /// it raises as it is asked comes back to the mount.
    pub(crate) fn from_value(value: Value) -> Result<Option<Self>, magnus::Error> {
        let answers = |name| value.respond_to(name, false);
        if !(answers("open")? && answers("stat")?) {
            return Ok(None);
        }
        let exclusive =
            answers("exclusive?")? && value.funcall::<_, _, Value>("exclusive?", ())?.to_bool();
        Ok(Some(Self {
            object: Opaque::from(value),
            dev: get_anon_bdev(),
            exclusive,
        }))
    }

    /// What the object's `stat` answers for `path`.
    fn stat(&self, path: String) -> Result<Kstat, Errno> {
        let own_dev = self.dev;
        ask(self.object, "stat", Errno::Unsupported, |_, fs| {
            let stat: Value = fs.funcall("stat", (path,))?;
            let kstat = Kstat::new(kind_of(stat)?, stat.funcall("size", ())?);
            // A stat names its identity as `File::Stat` does; without a
            // `dev` the Filesystem stands for a device of its own, so it
            // shares an identity with no other Filesystem.
            let dev = if stat.respond_to("dev", false)? {
                stat.funcall("dev", ())?
            } else {
                own_dev
            };
            // A `File::Stat` on Windows names a file by 128 bits, read as a
            // signed number.
            let ino: i128 = stat.funcall("ino", ())?;
            with_stat_record(
                stat,
                kstat.with_identity(dev, fileid_to_ino(ino.cast_unsigned())),
            )
        })
    }
}

/// What a stat says its entry is. A `File::Stat` of a special file or a link
/// says so through `ftype`, so it is judged as what it is rather than opened.
fn kind_of(stat: Value) -> Result<FileType, MagnusError> {
    if stat.funcall::<_, _, bool>("directory?", ())? {
        return Ok(FileType::Dir);
    }
    if !stat.respond_to("ftype", false)? {
        return Ok(FileType::RegFile);
    }
    let ftype: String = stat.funcall("ftype", ())?;
    Ok(match ftype.as_str() {
        "link" => FileType::Symlink,
        "fifo" => FileType::Fifo,
        "socket" => FileType::Sock,
        "blockSpecial" => FileType::Blkdev,
        "characterSpecial" => FileType::Chrdev,
        "unknown" => FileType::Unknown,
        _ => FileType::RegFile,
    })
}

/// `kstat` with the times and the count of names `stat` records.
fn with_stat_record(stat: Value, kstat: Kstat) -> Result<Kstat, MagnusError> {
    let kstat = kstat.with_times(
        time_of(stat, "atime")?,
        time_of(stat, "mtime")?,
        time_of(stat, "ctime")?,
    );
    Ok(if stat.respond_to("nlink", false)? {
        kstat.with_nlink(stat.funcall("nlink", ())?)
    } else {
        kstat
    })
}

/// Ask `object` its `name` method with the GVL held, `answer` making the
/// call and reading what it returns before Ruby runs anything else. An
/// object lacking the method fails as `fallback`.
fn ask<T>(
    object: Opaque<Value>,
    name: &str,
    fallback: Errno,
    answer: impl FnOnce(&Ruby, Value) -> Result<T, MagnusError>,
) -> Result<T, Errno> {
    ask_or(object, name, Err(fallback), answer)
}

/// As `ask`, an object lacking the method answering `fallback`.
fn ask_or<T>(
    object: Opaque<Value>,
    name: &str,
    fallback: Result<T, Errno>,
    answer: impl FnOnce(&Ruby, Value) -> Result<T, MagnusError>,
) -> Result<T, Errno> {
    let method = (Key::Borrowed("method"), TraceValue::text(name));
    let ask = || {
        let ruby = Ruby::get().expect("Ruby handle unavailable in a Filesystem call");
        let object: Value = ruby.get_inner(object);
        if !run::ok_or_set_pending(&ruby, || object.respond_to(name, false)).unwrap_or(false) {
            return fallback;
        }
        answer(&ruby, object).map_err(|err| match run::set_pending_unless_standard(&ruby, err) {
            Err(err) => to_error(&ruby, &err),
            // The invocation ends before the guest reads this.
            Ok(()) => Errno::Other(String::new()),
        })
    };
    gvl::reenter_as_span("filesystem:call", &[method], ask, |answer| match answer {
        Ok(_) => Vec::new(),
        Err(err) => vec![(EXCEPTION, TraceValue::errno_exception(err))],
    })
    // Nothing of the run's caller is left to ask.
    .unwrap_or_else(|| Err(Errno::Other(String::new())))
}

/// Ask `object` a change, answering nothing more than whether it was made.
fn change(
    object: Opaque<Value>,
    name: &str,
    args: impl magnus::ArgList,
    fallback: Errno,
) -> Result<(), Errno> {
    ask(object, name, fallback, |_, object| {
        object.funcall::<_, _, Value>(name, args).map(drop)
    })
}

/// Ask `object` a change it may lack, an object lacking `name` having
/// nothing of its own to change, while one that answers and refuses still
/// fails, whatever `Errno` it raises.
fn change_if_answered(object: Opaque<Value>, name: &str) -> Result<(), Errno> {
    ask_or(object, name, Ok(()), |_, object| {
        object.funcall::<_, _, Value>(name, ()).map(drop)
    })
}

/// What the nearest Ruby `Errno` class of `err` stands for; anything else is
/// `Other`, which the runtime answers as `EIO`, keeping the exception, as the
/// run's trace names one, for the host app alone.
fn to_error(ruby: &Ruby, err: &MagnusError) -> Errno {
    err.value()
        .and_then(|exception| {
            run::ok_or_set_pending(ruby, || errno_of(exception.class())).flatten()
        })
        .unwrap_or_else(|| {
            Errno::Other(
                exception_of(ruby, err)
                    .map(|exception| format!("{}: {}", exception.class, exception.message))
                    .unwrap_or_default(),
            )
        })
}

/// `File::Constants` flags for `how`, read from Ruby since their
/// values differ by platform.
fn to_flags(ruby: &Ruby, how: &OpenHow, create: bool) -> Result<i64, MagnusError> {
    let constants: RModule = ruby
        .class_object()
        .const_get::<_, RClass>("File")?
        .const_get("Constants")?;
    let flag = |name| constants.const_get::<_, i64>(name);
    let mut flags = match (how.read, how.write || how.truncate) {
        (_, false) => flag("RDONLY")?,
        (false, true) => flag("WRONLY")?,
        (true, true) => flag("RDWR")?,
    };
    if create {
        flags |= flag("CREAT")? | flag("EXCL")?;
    }
    if how.truncate {
        flags |= flag("TRUNC")?;
    }
    // The runtime follows a link itself, so no open follows one, wherever
    // the host's Ruby can say so: Windows defines no `NOFOLLOW`.
    if constants.funcall::<_, _, bool>("const_defined?", ("NOFOLLOW",))? {
        flags |= flag("NOFOLLOW")?;
    }
    Ok(flags)
}

/// The `Time` a stat answers to `name`, as `File::Stat#mtime` gives one;
/// `None` where it answers none, or a time before the Unix epoch.
fn time_of(stat: Value, name: &str) -> Result<Option<SystemTime>, MagnusError> {
    if !stat.respond_to(name, false)? {
        return Ok(None);
    }
    let time: Value = stat.funcall(name, ())?;
    let seconds: i64 = time.funcall("to_i", ())?;
    let nanoseconds: u32 = time.funcall("nsec", ())?;
    Ok(u64::try_from(seconds)
        .ok()
        .and_then(|seconds| UNIX_EPOCH.checked_add(Duration::new(seconds, nanoseconds))))
}

/// The path the object is asked about for `dentry`: where it stands beneath the
/// root, with no leading `/`, so an object joining it to a directory of its own
/// stays within that directory, empty for the root.
fn path_of(dentry: &Dentry) -> String {
    dentry.path_raw()[1..].to_owned()
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

impl RubyFilesystem {
    /// Open the file `dentry` names and keep it on the inode, so the entry
    /// answers from it however its name changes, as 9p keeps an open fid.
    /// What this made is recorded first, as `->atomic_open` calls `d_instantiate`.
    fn open_at(
        &self,
        dentry: &Dentry,
        how: &OpenHow,
        create: bool,
    ) -> Result<Box<dyn FileOperations>, Errno> {
        let path = path_of(dentry);
        let file = ask(self.object, "open", Errno::Unsupported, |ruby, fs| {
            let file: Value = fs.funcall("open", (path, to_flags(ruby, how, create)?))?;
            Ok(RubyFile::pin(file))
        })?;
        match dentry.inode().map(|inode| inode.identity()) {
            None => {
                let stat = self.stat(path_of(dentry))?;
                dentry.add(Some(Inode::new(&stat, Arc::new(RubyRegular(*self)))));
            }
            // The object opens by path, so whatever stands there now may be
            // another entry than the one judged, as `Bind::open_file` finds.
            Some(Some(identity)) => {
                if Identity::of(&self.stat(path_of(dentry))?) != Some(identity) {
                    return Err(Errno::NotFound);
                }
            }
            Some(None) => {}
        }
        let inode = dentry.inode().ok_or(Errno::NotFound)?;
        let private = inode
            .private()
            .get_or_init(|| Arc::new(OpenRubyFiles::default()))
            .clone();
        if let Ok(files) = private.downcast::<OpenRubyFiles>() {
            let mut files = files.0.lock().unwrap_or_else(PoisonError::into_inner);
            files.retain(|(_, file)| file.strong_count() > 0);
            files.push((Task::current().id(), Arc::downgrade(&file.file)));
        }
        Ok(Box::new(file))
    }

    /// The entries of the directory. No name a directory cannot hold is asked
    /// about, as it could name a path the object would answer for, and a name
    /// gone by the time it is asked about is one the listing no longer holds, as
    /// any listing is a moment that may have passed.
    fn entries_at(&self, dentry: &Dentry) -> Result<Vec<DirEntry>, Errno> {
        let at = path_of(dentry);
        // A name no UTF-8 spells, as `Dir.children` answers one a Linux host
        // holds, fails the listing as a Bind's does.
        let names: Vec<Option<String>> =
            ask(self.object, "children", Errno::Unsupported, |_, fs| {
                let names: RArray = fs.funcall("children", (at.as_str(),))?;
                names
                    .into_iter()
                    .map(|name| Ok(RString::try_convert(name)?.to_string().ok()))
                    .collect()
            })?;
        let names: Vec<String> = names
            .into_iter()
            .collect::<Option<_>>()
            .ok_or(Errno::IllegalSequence)?;
        names.iter().try_for_each(|name| verify_dirent_name(name))?;
        let mut entries = Vec::with_capacity(names.len());
        for name in names {
            kobako_runtime::sched::stop_if_fatal()?;
            match self.stat(join(&at, &name)) {
                Ok(stat) => entries
                    .push(DirEntry::new(name, stat.file_type).with_identity(stat.dev, stat.ino)),
                Err(Errno::NotFound) => {}
                Err(err) => return Err(err),
            }
        }
        Ok(entries)
    }
}

/// A link a stat reports. A Ruby object answers no `readlink`, so no walk goes
/// on through one, as a path past too many links stops.
struct RubyLink(RubyFilesystem);

impl InodeOperations for RubyLink {
    fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
        self.0.stat(path_of(dentry))
    }

    fn get_link(&self, _dentry: &Dentry) -> Result<String, Errno> {
        Err(Errno::FilesystemLoop)
    }
}

/// Any entry of a Ruby Filesystem but a directory.
struct RubyRegular(RubyFilesystem);

impl InodeOperations for RubyRegular {
    /// A file open here answers for itself even once its name is gone, as 9p
    /// asks an open fid: its `size`, and its `stat` where it has one. It stays
    /// the entry its lookup recorded; anything else is asked by its path.
    fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
        let Some(file) = find_open_file(dentry) else {
            return self.0.stat(path_of(dentry));
        };
        let metadata = ask(file.get(), "size", Errno::Unsupported, |_, file| {
            let metadata = Kstat::new(FileType::RegFile, file.funcall("size", ())?);
            if file.respond_to("stat", false)? {
                with_stat_record(file.funcall("stat", ())?, metadata)
            } else {
                Ok(metadata)
            }
        })?;
        Ok(match dentry.inode().and_then(|inode| inode.identity()) {
            Some(identity) => identity.onto(metadata),
            None => metadata,
        })
    }

    /// A Ruby object was handed `TRUNC` as it opened the file, so an open asking
    /// to truncate has nothing left to ask, as `fuse_do_setattr` finds with
    /// `atomic_o_trunc`.
    fn setattr(&self, dentry: &Dentry, attr: &Iattr) -> Result<(), Errno> {
        let Some(len) = attr.size else {
            return Err(Errno::Unsupported);
        };
        if attr.open {
            return Ok(());
        }
        let file = find_open_file(dentry).ok_or(Errno::InvalidInput)?;
        change(file.get(), "truncate", (len,), Errno::ReadOnlyFilesystem)
    }

    fn open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        self.0.open_at(dentry, how, false)
    }
}

/// Its root reports no identity without asking the Ruby object, as FUSE makes its
/// root from fixed attributes rather than ask the server.
impl FileSystemType for RubyFilesystem {
    fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
        sb.set_default_d_op(self.clone());
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

/// A directory of a Ruby Filesystem, asked by the path a dentry stands at, the
/// path a Policy judges.
impl InodeOperations for RubyFilesystem {
    fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
        self.stat(path_of(dentry))
    }

    /// A Ruby object matches names exactly, as its contract asks. A lookup
    /// asks its `stat` what stands at the name, as FUSE asks its daemon.
    fn lookup(&self, dentry: &Dentry) -> Result<Lookup, Errno> {
        if dentry.name().len() > NAME_MAX {
            return Err(Errno::InvalidFilename);
        }
        match self.stat(path_of(dentry)) {
            Ok(stat) => {
                let ops: Arc<dyn InodeOperations> = match stat.file_type {
                    FileType::Dir => Arc::new(*self),
                    FileType::Symlink => Arc::new(RubyLink(*self)),
                    _ => Arc::new(RubyRegular(*self)),
                };
                Ok(Lookup::Found(Inode::new(&stat, ops)))
            }
            Err(Errno::NotFound) => Ok(Lookup::Absent),
            Err(err) => Err(err),
        }
    }

    /// A directory opens without asking the object anything; it is asked
    /// for the names only when the guest lists them.
    fn open(&self, _dentry: &Dentry, _how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        Ok(Box::new(RubyDir(*self, Rdir::default())))
    }

    /// A name still in lookup is asked of the object's `stat` first, and any
    /// name is left to the runtime unless the open may make it and nothing
    /// stands there, as FUSE's `fuse_atomic_open` looks the name up before it
    /// creates.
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
        let file = self.open_at(dentry, how, true)?;
        Ok(Finish::Open {
            file,
            created: true,
        })
    }

    /// What this made is found through its own lookup and recorded on `dentry`,
    /// as FUSE's `create_new_entry` splices the entry its server answered,
    /// so an exclusive object's next walk reaches it.
    fn mkdir(&self, dentry: &Dentry) -> Result<(), Errno> {
        change(
            self.object,
            "mkdir",
            (path_of(dentry),),
            Errno::ReadOnlyFilesystem,
        )?;
        match self.lookup(dentry)? {
            Lookup::Found(inode) => dentry.add(Some(inode)),
            _ => return Err(Errno::NotFound),
        }
        Ok(())
    }

    fn rmdir(&self, dentry: &Dentry) -> Result<(), Errno> {
        change(
            self.object,
            "rmdir",
            (path_of(dentry),),
            Errno::ReadOnlyFilesystem,
        )
    }

    fn unlink(&self, dentry: &Dentry) -> Result<(), Errno> {
        change(
            self.object,
            "unlink",
            (path_of(dentry),),
            Errno::ReadOnlyFilesystem,
        )
    }

    /// `rename(from, to)`, as `File.rename` takes it. What stands at `from`
    /// after the runtime checked it is the object's to keep still. Both
    /// directories are of one object, which their shared device names.
    fn rename(
        &self,
        old: &Dentry,
        _new_dir: &dyn InodeOperations,
        new: &Dentry,
        flags: Option<RenameFlag>,
    ) -> Result<(), Errno> {
        if flags.is_some() {
            return Err(Errno::InvalidInput);
        }
        change(
            self.object,
            "rename",
            (path_of(old), path_of(new)),
            Errno::ReadOnlyFilesystem,
        )
    }
}

/// A directory of the Ruby object, open: it asks the object by the path the
/// dentry it is handed stands at.
struct RubyDir(RubyFilesystem, Rdir);

impl FileOperations for RubyDir {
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

    /// What a listing began with stays on the open directory until it ends, so
    /// a caller reading in small steps asks the object once, as FUSE's readdir
    /// cache spares asking the server each time.
    fn iterate_shared(&mut self, dentry: &Dentry, ctx: &mut DirContext<'_>) -> Result<(), Errno> {
        let filesystem = self.0;
        self.1
            .iterate_shared(dentry, ctx, || filesystem.entries_at(dentry))
    }

    /// The object has nothing of a directory's own to flush, as FUSE's
    /// `fuse_dir_fsync` answers for a server without `fsyncdir`.
    fn fsync(&mut self, _datasync: bool) -> Result<(), Errno> {
        Ok(())
    }
}

/// One file the Ruby object opened, which only the guest's descriptor
/// refers to.
struct RubyFile {
    file: Arc<PinnedValue>,
    closed: bool,
}

/// The files open on a dentry, each beside the task whose run opened it. A
/// walk takes a dentry of its own once one is open, as `revalidate` has it,
/// so only an Overlay's Layer, whose dentries its runs share, holds several.
#[derive(Default)]
struct OpenRubyFiles(Mutex<Vec<(TaskId, Weak<PinnedValue>)>>);

/// The files open on `dentry`, once it had one.
fn open_files(dentry: &Dentry) -> Option<Arc<OpenRubyFiles>> {
    let private = dentry.inode()?.private().get()?.clone();
    private.downcast::<OpenRubyFiles>().ok()
}

/// The file this run has open on `dentry`. Another run's stays that run's: it
/// closes when that run says, and Ruby frees it once that run ends.
fn find_open_file(dentry: &Dentry) -> Option<Arc<PinnedValue>> {
    let files = open_files(dentry)?;
    let files = files.0.lock().unwrap_or_else(PoisonError::into_inner);
    let task = Task::current().id();
    files
        .iter()
        .rev()
        .filter(|(opener, _)| *opener == task)
        .find_map(|(_, file)| file.upgrade())
}

/// Whether any run has a file open on `dentry`.
fn has_open_file(dentry: &Dentry) -> bool {
    open_files(dentry).is_some_and(|files| {
        let files = files.0.lock().unwrap_or_else(PoisonError::into_inner);
        files.iter().any(|(_, file)| file.strong_count() > 0)
    })
}

/// The backend changes outside the runtime, so a dentry someone holds is
/// asked again, as FUSE compares what a fresh lookup finds, and one no longer
/// naming what it recorded gets a new one. An object whose `exclusive?` answers
/// true vouches that only the guest changes it, so what was found stands, as
/// gVisor's exclusive mount skips revalidation. An open file answers for
/// itself, so a walk finding a dentry one is open on takes one of its own.
impl DentryOperations for RubyFilesystem {
    fn revalidate(&self, dir: &dyn InodeOperations, dentry: &Dentry) -> Result<bool, Errno> {
        Ok(!has_open_file(dentry) && self.weak_revalidate(dir, dentry)?)
    }

    /// An Overlay's view holds one entry for all its runs, so what it asks
    /// about stands while the name holds, whoever has it open.
    fn weak_revalidate(&self, _dir: &dyn InodeOperations, dentry: &Dentry) -> Result<bool, Errno> {
        if self.exclusive {
            return Ok(true);
        }
        let Some(inode) = dentry.inode() else {
            return Ok(false);
        };
        match self.stat(path_of(dentry)) {
            Ok(stat) => {
                Ok(Identity::of(&stat) == inode.identity() && stat.file_type == inode.file_type())
            }
            Err(Errno::NotFound | Errno::NotADirectory) => Ok(false),
            Err(err) => Err(err),
        }
    }

    /// Answering whether a name holds costs a `stat`, as finding it does, so
    /// nothing is gained by keeping it, as FUSE's `entry_timeout=0` keeps none.
    /// An exclusive one keeps each name it found, as nothing asks again, and
    /// none it found nothing at: the object may have made what stands there
    /// and then failed to say so.
    fn delete(&self, dentry: &Dentry) -> bool {
        !self.exclusive || dentry.inode().is_none()
    }
}

impl RubyFile {
    fn pin(file: Value) -> Self {
        Self {
            file: Arc::new(PinnedValue::new(file)),
            closed: false,
        }
    }

    /// The file's `append` writes all of `buf` at its end in one step and
    /// answers where the file then ends, as `IO#pos` does after a write to
    /// a file opened to append. A file lacking it cannot append, since its
    /// `size` and `pwrite` are two steps another writer can land between.
    fn pwrite(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        let pos = iocb.pos;
        let written = ask(
            self.file.get(),
            "pwrite",
            Errno::ReadOnlyFilesystem,
            |ruby, file| file.funcall("pwrite", (ruby.str_from_slice(buf), pos)),
        )
        .and_then(|written: usize| match written {
            written if written <= buf.len() => Ok(written),
            written => Err(Errno::Other(format!(
                "pwrite answered {written} bytes written of the {} it was handed",
                buf.len()
            ))),
        })?;
        iocb.pos += written as u64;
        Ok(written)
    }

    fn append(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        let end: u64 = ask(
            self.file.get(),
            "append",
            Errno::Unsupported,
            |ruby, file| file.funcall("append", (ruby.str_from_slice(buf),)),
        )?;
        if end < buf.len() as u64 {
            return Err(Errno::Other(format!(
                "append answered the file ending at {end}, before the {} bytes it wrote",
                buf.len()
            )));
        }
        iocb.pos = end;
        Ok(buf.len())
    }

    /// Ask the file to close, a file lacking `close` having nothing to
    /// release.
    fn close(&mut self) -> Result<(), Errno> {
        self.closed = true;
        change_if_answered(self.file.get(), "close")
    }
}

impl FileOperations for RubyFile {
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
        let pos = iocb.pos;
        let read = ask(
            self.file.get(),
            "pread",
            Errno::Unsupported,
            |ruby, file| {
                // `IO#pread` raises `EOFError` at the end of a file, which reads as nothing.
                let read: Option<RString> = match file.funcall("pread", (buf.len(), pos)) {
                    Err(err) if err.is_kind_of(ruby.exception_eof_error()) => None,
                    read => read?,
                };
                let Some(read) = read else { return Ok(0) };
                // SAFETY: the bytes are copied out before Ruby runs again.
                let bytes = unsafe { read.as_slice() };
                let len = bytes.len().min(buf.len());
                buf[..len].copy_from_slice(&bytes[..len]);
                Ok(bytes.len())
            },
        )
        // A reply longer than its request fails the read, as FUSE's
        // `fuse_copy_out_args` does, rather than cut to fit.
        .and_then(|read| match read {
            read if read <= buf.len() => Ok(read),
            read => Err(Errno::Other(format!(
                "pread answered {read} bytes of the {} it was asked for",
                buf.len()
            ))),
        })?;
        iocb.pos += read as u64;
        Ok(read)
    }

    fn write_iter(&mut self, iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        let written = if iocb.append {
            self.append(iocb, buf)?
        } else {
            self.pwrite(iocb, buf)?
        };
        generic_write_sync(self, iocb, written)
    }

    /// A file lacking `fsync` has nothing of its own to flush.
    fn fsync(&mut self, _datasync: bool) -> Result<(), Errno> {
        change_if_answered(self.file.get(), "fsync")
    }

    fn flush(&mut self) -> Result<(), Errno> {
        self.close()
    }
}

/// A file the guest never closed is closed here, its failure discarded.
impl Drop for RubyFile {
    fn drop(&mut self) {
        if !self.closed {
            let _ = self.close();
        }
    }
}
