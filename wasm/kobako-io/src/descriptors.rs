//! The descriptors an `IO` may stand for: the three standard streams, for
//! the whole process, and each file or socket this guest opened, until it
//! closes it.
//!
//! The record lives in guest memory, which every invocation starts from
//! the baked image, so no invocation inherits another's. A copy of an
//! `IO` keeps its descriptor after the original closes it, so each read
//! and write checks it here again, by the opening it was made from: a
//! number a later file opens under is another opening, which the copy no
//! longer reaches, as a `dup`'d descriptor never follows its number.

use std::collections::BTreeMap;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Each descriptor this guest holds, with the opening it stands for.
static OPEN_DESCRIPTORS: Mutex<BTreeMap<i32, u64>> = Mutex::new(BTreeMap::new());

static NEXT_OPENING: AtomicU64 = AtomicU64::new(1);

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Descriptor 0, 1, or 2, which the guest holds for the whole process, as
/// CRuby never closes them.
pub(crate) fn is_standard(fd: i32) -> bool {
    (0..=2).contains(&fd)
}

/// Descriptor 1 or 2, which the host captures or pipes to the Host App.
pub(crate) fn is_stdout_or_stderr(fd: i32) -> bool {
    fd == 1 || fd == 2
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

pub(crate) fn remember(fd: i32) -> u64 {
    let opening = NEXT_OPENING.fetch_add(1, Ordering::Relaxed);
    lock(&OPEN_DESCRIPTORS).insert(fd, opening);
    opening
}

/// A socket's descriptor, numbered from the table its files share, as
/// Linux numbers both, so an `IO` may wrap its number. An `IO` closing it
/// first ends the opening, after which dropping this closes nothing a
/// later file opened under the number.
pub(crate) struct SocketFd {
    fd: RawFd,
    opening: u64,
}

impl SocketFd {
    pub(crate) fn new(fd: OwnedFd) -> Self {
        let fd = fd.into_raw_fd();
        Self {
            fd,
            opening: remember(fd),
        }
    }
}

impl AsRawFd for SocketFd {
    fn as_raw_fd(&self) -> RawFd {
        self.fd
    }
}

impl Drop for SocketFd {
    fn drop(&mut self) {
        if is_reachable(self.fd, self.opening) {
            forget(self.fd);
            // SAFETY: the descriptor still stands for this opening, which
            // nothing else closes now that it is forgotten.
            drop(unsafe { OwnedFd::from_raw_fd(self.fd) });
        }
    }
}

/// Whether `fd` was one this guest holds, forgetting it either way.
pub(crate) fn forget(fd: i32) -> bool {
    lock(&OPEN_DESCRIPTORS).remove(&fd).is_some()
}
