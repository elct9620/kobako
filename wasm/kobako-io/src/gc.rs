//! When this gem has mruby collect. mruby's collector counts objects, not the
//! bytes they hold, so a script that reads much and lets go of each read
//! fills the guest's memory long before a collection comes.

use std::sync::atomic::{AtomicUsize, Ordering};

use beni::{Error, Mrb, RString};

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
