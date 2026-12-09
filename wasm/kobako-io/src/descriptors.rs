//! The descriptors an `IO` may stand for: the three standard streams and
//! each file this guest opened, until it closes them.
//!
//! The record lives in guest memory, which every invocation starts from
//! the baked image, so no invocation inherits another's. A copy of an
//! `IO` keeps its descriptor after the original closes it, so each read
//! and write checks it here again, by the opening it was made from: a
//! number a later file opens under is another opening, which the copy no
//! longer reaches, as a `dup`'d descriptor never follows its number.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

/// Each descriptor this guest holds, with the opening it stands for.
static OPEN_DESCRIPTORS: Mutex<BTreeMap<i32, u64>> = Mutex::new(BTreeMap::new());

static NEXT_OPENING: AtomicU64 = AtomicU64::new(1);

/// The standard outputs this guest closed, so a file it opens later under
/// the same number is judged as that file.
static CLOSED_OUTPUTS: Mutex<BTreeSet<i32>> = Mutex::new(BTreeSet::new());

fn lock<T>(set: &'static Mutex<T>) -> MutexGuard<'static, T> {
    set.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Descriptor 1 or 2 while it is still the standard output or error, which
/// the host captures or pipes to the Host App.
pub(crate) fn is_standard_output(fd: i32) -> bool {
    (fd == 1 || fd == 2) && !lock(&CLOSED_OUTPUTS).contains(&fd)
}

/// The opening `fd` stands for now, or `None` for one this guest does not
/// hold.
pub(crate) fn opening(fd: i32) -> Option<u64> {
    lock(&OPEN_DESCRIPTORS).get(&fd).copied()
}

/// Whether `fd` still stands for `opening`.
pub(crate) fn is_reachable(fd: i32, opening: u64) -> bool {
    self::opening(fd) == Some(opening)
}

pub(crate) fn remember(fd: i32) {
    let opening = NEXT_OPENING.fetch_add(1, Ordering::Relaxed);
    lock(&OPEN_DESCRIPTORS).insert(fd, opening);
}

/// Whether `fd` was one this guest holds, forgetting it either way.
pub(crate) fn forget(fd: i32) -> bool {
    if is_standard_output(fd) {
        lock(&CLOSED_OUTPUTS).insert(fd);
    }
    lock(&OPEN_DESCRIPTORS).remove(&fd).is_some()
}
