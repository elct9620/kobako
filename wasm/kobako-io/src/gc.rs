//! When this gem has mruby collect. mruby's collector counts objects, not the
//! bytes and descriptors they hold, so a script that lets go of either runs
//! out long before a collection comes.

use std::hint::black_box;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};

use beni::{Error, Mrb, RString};

use crate::{descriptors, errno};

/// How many bytes pass into Strings between collections.
const BYTES_PER_COLLECTION: usize = 1 << 20;

/// The bytes that passed into Strings since the last collection.
static BYTES_READ: AtomicUsize = AtomicUsize::new(0);

/// `bytes` a read brought, as a String. What earlier reads left behind is
/// collected each `BYTES_PER_COLLECTION`, as CRuby collects by the memory
/// `rb_gc_adjust_memory_usage` counts, so a script streams more than its
/// memory holds.
pub(crate) fn str_from_read(mrb: &Mrb, bytes: &[u8]) -> Result<RString, Error> {
    let read = BYTES_READ.load(Ordering::Relaxed) + bytes.len();
    if read >= BYTES_PER_COLLECTION {
        mrb.gc_start();
        BYTES_READ.store(0, Ordering::Relaxed);
    } else {
        BYTES_READ.store(read, Ordering::Relaxed);
    }
    mrb.str_new(bytes)
}

/// Makes room for a list of `len` bytes the host is about to write, collecting
/// where there is none. The host takes that room while no collection may run,
/// and a run with none left ends there.
pub(crate) fn reserve(len: usize) {
    let mut room = Vec::<u8>::new();
    let _full = room.try_reserve_exact(len);
    // Kept from the optimizer, which may leave out room nothing uses.
    drop(black_box(room));
}

/// Run one turn of a loop, letting go of what it made as it ends, so a loop
/// holds what one turn takes. An exception leaves the scope protected.
pub(crate) fn in_arena_scope<T>(
    mrb: &Mrb,
    turn: impl FnOnce() -> Result<T, Error>,
) -> Result<T, Error> {
    let scope = mrb.arena_scope();
    turn().map_err(|err| scope.escape(err))
}

/// What `open` answers, asked once more after a collection when it failed for
/// want of a descriptor, as CRuby opens again after `rb_gc_for_fd`: the files
/// and sockets a script let go of close as they are collected. A second
/// failure answers the first one's error.
pub(crate) fn retry_after_gc<T, E>(
    mrb: &Mrb,
    is_out_of_descriptors: impl FnOnce(&E) -> bool,
    mut open: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    open().or_else(|err| {
        if !is_out_of_descriptors(&err) {
            return Err(err);
        }
        mrb.gc_start();
        open().map_err(|_| err)
    })
}

/// Collects the files and sockets a script let go of, if it may have any,
/// before a call that traps for want of a descriptor and so leaves no failure
/// for `retry_after_gc` to see.
pub(crate) fn collect_descriptors(mrb: &Mrb) {
    if descriptors::holds_opened() {
        mrb.gc_start();
    }
}

/// Whether an open failed for want of a descriptor: `EMFILE` and `ENFILE` as
/// CRuby's `rb_gc_for_fd` reads them, `EIO` as WASI 0.2 answers either for a
/// file, and `EAGAIN` as a connect past the open connection limit answers.
pub(crate) fn is_out_of_descriptors(err: &io::Error) -> bool {
    [c"EMFILE", c"ENFILE", c"EIO", c"EAGAIN"]
        .iter()
        .any(|name| errno::names(err, name))
}
