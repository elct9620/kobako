//! `File::Stat`: what an entry reported when it was asked, kept from then on.
//!
//! It answers what a WASI `filestat` holds and wasi-libc passes on. It
//! defines no method for the rest, so a script fails where it would otherwise
//! read a wrong answer: wasi-libc fills in no owner or permission, a build
//! for preview1 reaches a FIFO and a block device as no kind at all, the
//! guest has no `Time` to give a time in, and the host shows every entry on
//! one device. A build for WASI 0.2 asks `wasi:filesystem` for a kind
//! wasi-libc's `stat` drops, so a FIFO there reads as itself.

use std::ffi::CStr;
use std::io;

use beni::prelude::*;
use beni::value::qnil;
use beni::{
    Error, IntoValue, Module, Mrb, RClass, RTypedData, Symbol, TryConvert, TypedData, Value,
};

use super::{path_text, reachable, require_mount, to_c_path, REACH_REFUSAL};
use crate::errno;

// wasi-libc's `st_mode` kinds.
const S_IFMT: u32 = 0xf000;
const S_IFIFO: u32 = 0x1000;
const S_IFCHR: u32 = 0x2000;
const S_IFDIR: u32 = 0x4000;
const S_IFBLK: u32 = 0x6000;
const S_IFREG: u32 = 0x8000;
const S_IFLNK: u32 = 0xa000;
const S_IFSOCK: u32 = 0xc000;

/// What an entry reported, kept in the payload so a script's instance
/// variables cannot rewrite it.
#[derive(Clone, Copy)]
#[beni::wrap(class = "File::Stat", name = "Kobako::File::Stat")]
pub(crate) struct Stat {
    dev: u64,
    ino: u64,
    nlink: u64,
    size: u64,
    mode: u32,
}

impl Stat {
    fn of(mrb: &Mrb, value: Value) -> Result<Self, Error> {
        <&Stat>::try_convert(value, mrb).copied()
    }

    fn is(self, kind: u32) -> bool {
        self.mode & S_IFMT == kind
    }

    /// `File::Stat#ftype`'s name for the kind, which reads `"unknown"` where
    /// none reaches the guest: a FIFO and a block device built for preview1.
    fn ftype(self) -> &'static str {
        match self.mode & S_IFMT {
            S_IFREG => "file",
            S_IFDIR => "directory",
            S_IFLNK => "link",
            S_IFCHR => "characterSpecial",
            S_IFBLK => "blockSpecial",
            S_IFIFO => "fifo",
            S_IFSOCK => "socket",
            _ => "unknown",
        }
    }

    pub(crate) fn is_file(self) -> bool {
        self.is(S_IFREG)
    }

    pub(crate) fn is_dir(self) -> bool {
        self.is(S_IFDIR)
    }

    pub(crate) fn size(self) -> u64 {
        self.size
    }

    /// The size, `nil` for an empty entry, as `size?` answers.
    fn nonzero_size(self, mrb: &Mrb) -> Value {
        match self.size {
            0 => qnil().as_value(),
            size => size.into_value(mrb),
        }
    }
}

/// The calls that ask the host about an entry. wasi-libc's `struct stat` is
/// spelled out here, as `std` keeps the inode number and the count of names
/// behind an unstable feature on this target.
#[cfg(target_os = "wasi")]
mod raw {
    use core::ffi::{c_char, c_int};
    use std::ffi::CStr;
    use std::io;
    use std::mem::MaybeUninit;

    use super::Stat;

    /// The fields of wasi-libc's `struct stat` up to `st_size`, then the rest
    /// of its 144 bytes.
    #[repr(C)]
    struct CStat {
        dev: u64,
        ino: u64,
        nlink: u64,
        mode: u32,
        owner: [u32; 3],
        rdev: u64,
        size: i64,
        rest: [u64; 11],
    }

    unsafe extern "C" {
        #[link_name = "stat"]
        fn c_stat(path: *const c_char, buf: *mut CStat) -> c_int;
        #[link_name = "lstat"]
        fn c_lstat(path: *const c_char, buf: *mut CStat) -> c_int;
        #[link_name = "fstat"]
        fn c_fstat(fd: c_int, buf: *mut CStat) -> c_int;
    }

    /// What `call` left in the buffer it was handed, or the failure it set.
    fn report_from(call: impl FnOnce(*mut CStat) -> c_int) -> io::Result<Stat> {
        let mut buf = MaybeUninit::<CStat>::uninit();
        if call(buf.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call succeeded, so it filled the buffer.
        let buf = unsafe { buf.assume_init() };
        Ok(Stat {
            dev: buf.dev,
            ino: buf.ino,
            nlink: buf.nlink,
            size: u64::try_from(buf.size).unwrap_or(0),
            mode: buf.mode,
        })
    }

    pub(super) fn stat(path: &CStr) -> io::Result<Stat> {
        // SAFETY: `path` is NUL-terminated and `buf` is as large as `stat` writes.
        report_from(|buf| unsafe { c_stat(path.as_ptr(), buf) })
            .map(|stat| dropped_kind::fill(stat, path, true))
    }

    pub(super) fn lstat(path: &CStr) -> io::Result<Stat> {
        // SAFETY: `path` is NUL-terminated and `buf` is as large as `lstat` writes.
        report_from(|buf| unsafe { c_lstat(path.as_ptr(), buf) })
            .map(|stat| dropped_kind::fill(stat, path, false))
    }

    /// The kind WASI 0.2 names for an entry wasi-libc's `stat` reports with
    /// none, as its `stat` has no case for a FIFO though `wasi:filesystem`
    /// names one; the guest asks the root preopen for it itself.
    #[cfg(target_env = "p2")]
    mod dropped_kind {
        use std::ffi::CStr;

        use crate::wasi::wasi::filesystem::preopens::get_directories;
        use crate::wasi::wasi::filesystem::types::{DescriptorType, PathFlags};

        use super::super::{Stat, S_IFIFO, S_IFMT};

        pub(super) fn fill(mut stat: Stat, path: &CStr, follow: bool) -> Stat {
            if stat.mode & S_IFMT == 0 && named_fifo(path, follow) == Some(true) {
                stat.mode |= S_IFIFO;
            }
            stat
        }

        /// Whether `path`, resolved from the working directory, names a
        /// FIFO, a link followed when `follow` asks.
        fn named_fifo(path: &CStr, follow: bool) -> Option<bool> {
            let path = std::path::absolute(path.to_str().ok()?).ok()?;
            let beneath_root = path.to_str()?.trim_start_matches('/');
            let (root, _) = get_directories()
                .into_iter()
                .find(|(_, name)| name == "/")?;
            let flags = if follow {
                PathFlags::SYMLINK_FOLLOW
            } else {
                PathFlags::empty()
            };
            let stat = root.stat_at(flags, beneath_root).ok()?;
            Some(stat.type_ == DescriptorType::Fifo)
        }
    }

    /// A build for preview1 has no code for a FIFO to ask for.
    #[cfg(not(target_env = "p2"))]
    mod dropped_kind {
        use std::ffi::CStr;

        use super::super::Stat;

        pub(super) fn fill(stat: Stat, _path: &CStr, _follow: bool) -> Stat {
            stat
        }
    }

    pub(super) fn fstat(fd: i32) -> io::Result<Stat> {
        // SAFETY: `buf` is as large as `fstat` writes, and a bad `fd` only fails.
        report_from(|buf| unsafe { c_fstat(fd, buf) })
    }
}

/// The same calls on the host target the guest crates' unit tests link
/// against, which reads `std`'s spelling of them.
#[cfg(not(target_os = "wasi"))]
mod raw {
    use std::ffi::{CStr, OsStr};
    use std::fs;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use super::Stat;

    impl From<fs::Metadata> for Stat {
        fn from(metadata: fs::Metadata) -> Self {
            Self {
                dev: metadata.dev(),
                ino: metadata.ino(),
                nlink: metadata.nlink(),
                size: metadata.size(),
                mode: metadata.mode(),
            }
        }
    }

    fn as_path(path: &CStr) -> &Path {
        Path::new(OsStr::from_bytes(path.to_bytes()))
    }

    pub(super) fn stat(path: &CStr) -> io::Result<Stat> {
        fs::metadata(as_path(path)).map(Stat::from)
    }

    pub(super) fn lstat(path: &CStr) -> io::Result<Stat> {
        fs::symlink_metadata(as_path(path)).map(Stat::from)
    }

    pub(super) fn fstat(fd: i32) -> io::Result<Stat> {
        crate::stream::with_file(fd, |file| file.metadata().map(Stat::from))
    }
}

/// What the entry `path` names reports, a link followed, as `stat(2)`
/// answers; every class method of `File` and `Dir` that reads an entry's kind
/// or size asks it here, as `File.stat` does.
pub(crate) fn stat_of(path: &str) -> io::Result<Stat> {
    raw::stat(&to_c_path(path))
}

/// What the file open at `fd` reports, as `fstat(2)` answers.
pub(crate) fn fstat_of(fd: i32) -> io::Result<Stat> {
    raw::fstat(fd)
}

pub(super) fn init(mrb: &Mrb, file: RClass) -> Result<(), Error> {
    let stat = file.define_class(mrb, c"Stat", mrb.class_object())?;
    Stat::mark_carriers(mrb)?;
    stat.define_singleton_method(mrb, c"new", beni::method!(stat_s_new, 1))?;
    stat.define_method(mrb, c"initialize_copy", beni::method!(stat_copy, 1))?;
    stat.define_method(mrb, c"ino", beni::method!(stat_ino, 0))?;
    stat.define_method(mrb, c"nlink", beni::method!(stat_nlink, 0))?;
    stat.define_method(mrb, c"size", beni::method!(stat_size, 0))?;
    stat.define_method(mrb, c"size?", beni::method!(stat_size_p, 0))?;
    stat.define_method(mrb, c"zero?", beni::method!(stat_zero_p, 0))?;
    stat.define_method(mrb, c"ftype", beni::method!(stat_ftype, 0))?;
    stat.define_method(mrb, c"file?", beni::method!(stat_file_p, 0))?;
    stat.define_method(mrb, c"directory?", beni::method!(stat_directory_p, 0))?;
    stat.define_method(mrb, c"symlink?", beni::method!(stat_symlink_p, 0))?;
    stat.define_method(mrb, c"chardev?", beni::method!(stat_chardev_p, 0))?;
    stat.define_method(mrb, c"blockdev?", beni::method!(stat_blockdev_p, 0))?;
    // A build for preview1 reads a FIFO as no kind, so `pipe?` could only
    // answer it wrongly there.
    #[cfg(not(target_env = "p1"))]
    stat.define_method(mrb, c"pipe?", beni::method!(stat_pipe_p, 0))?;
    stat.define_method(mrb, c"socket?", beni::method!(stat_socket_p, 0))?;
    // CRuby orders and equates reports by their modified time, which a guest
    // without `Time` cannot read, so the comparisons every object inherits go
    // too.
    for name in ["<=>", "=="] {
        stat.funcall::<_, _, Value>(mrb, c"undef_method", [Symbol::new(mrb, name)?.as_value()])?;
    }

    file.define_method(mrb, c"stat", beni::method!(file_stat, 0))?;
    file.define_method(mrb, c"lstat", beni::method!(file_lstat, 0))?;
    file.define_singleton_method(mrb, c"stat", beni::method!(file_s_stat, 1))?;
    file.define_singleton_method(mrb, c"lstat", beni::method!(file_s_lstat, 1))?;
    file.define_singleton_method(mrb, c"ftype", beni::method!(file_s_ftype, 1))?;
    file.define_singleton_method(mrb, c"symlink?", beni::method!(file_s_symlink_p, 1))?;
    file.define_singleton_method(mrb, c"size?", beni::method!(file_s_size_p, 1))?;
    file.define_singleton_method(mrb, c"zero?", beni::method!(file_s_zero_p, 1))?;
    file.define_singleton_method(mrb, c"empty?", beni::method!(file_s_zero_p, 1))?;
    file.define_singleton_method(mrb, c"identical?", beni::method!(file_s_identical_p, 2))?;
    Ok(())
}

/// What `ask` answers for `path`, kept apart from a failure of the path
/// itself, which every call raises.
fn ask_host(
    mrb: &Mrb,
    call: &str,
    path: Value,
    ask: fn(&CStr) -> io::Result<Stat>,
) -> Result<(String, io::Result<Stat>), Error> {
    require_mount(mrb, call)?;
    let path = path_text(mrb, path)?;
    let outcome = reachable(&path).and_then(|path| ask(&to_c_path(path)));
    Ok((path, outcome))
}

/// As `ask_host`, the host's failure raising the `Errno` it names.
fn report_at(
    mrb: &Mrb,
    call: &str,
    path: Value,
    ask: fn(&CStr) -> io::Result<Stat>,
) -> Result<Stat, Error> {
    let (path, outcome) = ask_host(mrb, call, path, ask)?;
    outcome.map_err(|err| errno::from_io(mrb, &err, &path))
}

fn report_value(mrb: &Mrb, stat: Stat) -> Value {
    mrb.wrap(stat).as_value()
}

fn stat_s_new(mrb: &Mrb, class: RClass, path: Value) -> Result<Value, Error> {
    let stat = report_at(mrb, "File::Stat.new", path, raw::stat)?;
    Ok(mrb.wrap_as(stat, class).as_value())
}

/// `dup` and `clone` copy the payload, which nothing changes afterward.
fn stat_copy(mrb: &Mrb, self_: RTypedData, orig: Value) -> Result<Value, Error> {
    // A receiver already holding a report keeps it, as a report never changes.
    let _ = self_.init(mrb, Stat::of(mrb, orig)?);
    Ok(self_.as_value())
}

fn stat_ino(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(Stat::of(mrb, self_)?.ino.into_value(mrb))
}

fn stat_nlink(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(Stat::of(mrb, self_)?.nlink.into_value(mrb))
}

fn stat_size(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(Stat::of(mrb, self_)?.size.into_value(mrb))
}

fn stat_size_p(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(Stat::of(mrb, self_)?.nonzero_size(mrb))
}

fn stat_zero_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(Stat::of(mrb, self_)?.size == 0)
}

fn stat_ftype(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let ftype = Stat::of(mrb, self_)?.ftype();
    Ok(mrb.str_new(ftype.as_bytes())?.as_value())
}

fn stat_file_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(Stat::of(mrb, self_)?.is(S_IFREG))
}

fn stat_directory_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(Stat::of(mrb, self_)?.is(S_IFDIR))
}

fn stat_symlink_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(Stat::of(mrb, self_)?.is(S_IFLNK))
}

fn stat_chardev_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(Stat::of(mrb, self_)?.is(S_IFCHR))
}

#[cfg(not(target_env = "p1"))]
fn stat_pipe_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(Stat::of(mrb, self_)?.is(S_IFIFO))
}

fn stat_blockdev_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(Stat::of(mrb, self_)?.is(S_IFBLK))
}

fn stat_socket_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(Stat::of(mrb, self_)?.is(S_IFSOCK))
}

fn file_stat(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let fd = crate::io::checked_fd(mrb, self_, REACH_REFUSAL)?;
    let stat = raw::fstat(fd)
        .map_err(|err| errno::from_io(mrb, &err, &crate::stream::label_of(mrb, self_)))?;
    Ok(report_value(mrb, stat))
}

/// The entry the path it was opened by names now, as `File#lstat` asks by the
/// path rather than the descriptor.
fn file_lstat(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    crate::io::checked_fd(mrb, self_, REACH_REFUSAL)?;
    let path = crate::stream::label_of(mrb, self_);
    let path = mrb.str_new(path.as_bytes())?.as_value();
    Ok(report_value(
        mrb,
        report_at(mrb, "File#lstat", path, raw::lstat)?,
    ))
}

fn file_s_stat(mrb: &Mrb, _self: Value, path: Value) -> Result<Value, Error> {
    Ok(report_value(
        mrb,
        report_at(mrb, "File.stat", path, raw::stat)?,
    ))
}

fn file_s_lstat(mrb: &Mrb, _self: Value, path: Value) -> Result<Value, Error> {
    Ok(report_value(
        mrb,
        report_at(mrb, "File.lstat", path, raw::lstat)?,
    ))
}

/// Linux's CRuby reads a link as itself here, through `lstat`.
fn file_s_ftype(mrb: &Mrb, _self: Value, path: Value) -> Result<Value, Error> {
    let ftype = report_at(mrb, "File.ftype", path, raw::lstat)?.ftype();
    Ok(mrb.str_new(ftype.as_bytes())?.as_value())
}

fn file_s_symlink_p(mrb: &Mrb, _self: Value, path: Value) -> Result<bool, Error> {
    let (_, outcome) = ask_host(mrb, "File.symlink?", path, raw::lstat)?;
    Ok(outcome.is_ok_and(|stat| stat.is(S_IFLNK)))
}

fn file_s_size_p(mrb: &Mrb, _self: Value, path: Value) -> Result<Value, Error> {
    let (_, outcome) = ask_host(mrb, "File.size?", path, raw::stat)?;
    Ok(outcome.map_or(qnil().as_value(), |stat| stat.nonzero_size(mrb)))
}

fn file_s_zero_p(mrb: &Mrb, _self: Value, path: Value) -> Result<bool, Error> {
    let (_, outcome) = ask_host(mrb, "File.zero?", path, raw::stat)?;
    Ok(outcome.is_ok_and(|stat| stat.size == 0))
}

/// Whether both paths reach one entry, links followed, as CRuby's
/// `rb_file_identical_p` compares the device and inode numbers of two stats,
/// false once either stat fails. An inode number of 0 names no entry, so an
/// entry reporting it is identical to none.
fn file_s_identical_p(mrb: &Mrb, _self: Value, first: Value, second: Value) -> Result<bool, Error> {
    let (_, Ok(first)) = ask_host(mrb, "File.identical?", first, raw::stat)? else {
        return Ok(false);
    };
    let (_, Ok(second)) = ask_host(mrb, "File.identical?", second, raw::stat)? else {
        return Ok(false);
    };
    Ok(first.ino != 0 && (first.dev, first.ino) == (second.dev, second.ino))
}
