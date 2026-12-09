//! The descriptors an `IO` may stand for: the three standard streams and
//! each file this guest opened, until it closes them.
//!
//! The record lives in guest memory, which every invocation starts from
//! the baked image, so no invocation inherits another's. A copy of an
//! `IO` keeps its descriptor after the original closes it, so each read
//! and write checks it here again.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};

static OPEN_DESCRIPTORS: Mutex<BTreeSet<i32>> = Mutex::new(BTreeSet::new());

/// The standard outputs this guest closed, so a file it opens later under
/// the same number is judged as that file.
static CLOSED_OUTPUTS: Mutex<BTreeSet<i32>> = Mutex::new(BTreeSet::new());

fn lock(set: &'static Mutex<BTreeSet<i32>>) -> MutexGuard<'static, BTreeSet<i32>> {
    set.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Descriptor 1 or 2 while it is still the standard output or error, which
/// the host captures or pipes to the Host App.
pub(crate) fn is_standard_output(fd: i32) -> bool {
    (fd == 1 || fd == 2) && !lock(&CLOSED_OUTPUTS).contains(&fd)
}

pub(crate) fn is_reachable(fd: i32) -> bool {
    lock(&OPEN_DESCRIPTORS).contains(&fd)
}

pub(crate) fn remember(fd: i32) {
    lock(&OPEN_DESCRIPTORS).insert(fd);
}

/// Whether `fd` was one this guest holds, forgetting it either way.
pub(crate) fn forget(fd: i32) -> bool {
    if is_standard_output(fd) {
        lock(&CLOSED_OUTPUTS).insert(fd);
    }
    lock(&OPEN_DESCRIPTORS).remove(&fd)
}
