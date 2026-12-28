//! The descriptors an `IO` may stand for: the three standard streams, for
//! the whole process, and each file or socket this guest opened, until it
//! closes it or lets go of the last value standing for it.
//!
//! The record lives in guest memory, which every invocation starts from
//! the baked image, so no invocation inherits another's. A copy of an
//! `IO` keeps its descriptor after the original closes it, so each read
//! and write checks it here again, by the opening it was made from: a
//! number a later file opens under is another opening, which the copy no
//! longer reaches, as a `dup`'d descriptor never follows its number.

use std::collections::BTreeMap;
use std::io;
use std::os::fd::{AsRawFd, IntoRawFd, OwnedFd, RawFd};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// One descriptor the guest holds, as Linux's `struct file` counts who holds
/// it.
struct Opening {
    id: u64,
    holders: usize,
}

struct OpenDescriptors {
    openings: BTreeMap<RawFd, Opening>,
    next_id: u64,
}

static OPEN_DESCRIPTORS: Mutex<OpenDescriptors> = Mutex::new(OpenDescriptors {
    openings: BTreeMap::new(),
    next_id: 1,
});

fn open_descriptors() -> MutexGuard<'static, OpenDescriptors> {
    OPEN_DESCRIPTORS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

impl OpenDescriptors {
    /// The opening `fd` was given, unless its number stands for another now.
    fn opening_of(&mut self, fd: &SharedFd) -> Option<&mut Opening> {
        self.openings
            .get_mut(&fd.fd)
            .filter(|opening| opening.id == fd.opening)
    }
}

unsafe extern "C" {
    /// wasi-libc `close(2)`: dropping an `OwnedFd` closes it but discards the
    /// failure a Filesystem reports.
    fn close(fd: core::ffi::c_int) -> core::ffi::c_int;
}

/// Descriptor 0, 1, or 2, which the guest holds for the whole process, as
/// CRuby never closes them.
fn is_standard(fd: RawFd) -> bool {
    (0..=2).contains(&fd)
}

/// Descriptor 1 or 2, which the host captures or pipes to the Host App.
pub(crate) fn is_stdout_or_stderr(fd: RawFd) -> bool {
    fd == 1 || fd == 2
}

/// Records that `fd` is this guest's, held by nothing yet.
pub(crate) fn remember(fd: RawFd) {
    let mut open = open_descriptors();
    let id = open.next_id;
    open.next_id += 1;
    open.openings.insert(fd, Opening { id, holders: 0 });
}

/// How many descriptors this guest opened and still holds, past the standard
/// three.
pub(crate) fn count_opened() -> usize {
    open_descriptors()
        .openings
        .keys()
        .filter(|&&fd| !is_standard(fd))
        .count()
}

/// A descriptor held in common by every value standing for it: a file or a
/// socket, its copies, and each `IO` made from its number. The last of them
/// mruby collects closes it, as CRuby's finalizer closes an `IO` a script let
/// go of, and any of them may close it for all before then.
pub(crate) struct SharedFd {
    fd: RawFd,
    opening: u64,
}

impl SharedFd {
    pub(crate) fn new(fd: OwnedFd) -> Self {
        let fd = fd.into_raw_fd();
        remember(fd);
        Self::of(fd).expect("a descriptor just remembered is held")
    }

    /// One more holder of the descriptor numbered `fd`, or `None` for one this
    /// guest does not hold.
    pub(crate) fn of(fd: RawFd) -> Option<Self> {
        let mut open = open_descriptors();
        let opening = open.openings.get_mut(&fd)?;
        opening.holders += 1;
        Some(Self {
            fd,
            opening: opening.id,
        })
    }

    /// Whether nothing closed the descriptor since this held it.
    pub(crate) fn is_open(&self) -> bool {
        open_descriptors().opening_of(self).is_some()
    }

    /// Closes the descriptor for every holder, answering what the Filesystem
    /// reported if that failed. One closed already, or a standard stream's,
    /// stays as it is.
    pub(crate) fn close(&self) -> io::Result<()> {
        if is_standard(self.fd) || !self.is_open() {
            return Ok(());
        }
        open_descriptors().openings.remove(&self.fd);
        // SAFETY: `fd` stood for this opening until the line above, and
        // nothing closes a descriptor that is not recorded.
        if unsafe { close(self.fd) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

impl AsRawFd for SharedFd {
    fn as_raw_fd(&self) -> RawFd {
        self.fd
    }
}

impl Clone for SharedFd {
    fn clone(&self) -> Self {
        if let Some(opening) = open_descriptors().opening_of(self) {
            opening.holders += 1;
        }
        Self {
            fd: self.fd,
            opening: self.opening,
        }
    }
}

impl Drop for SharedFd {
    fn drop(&mut self) {
        let is_last = open_descriptors().opening_of(self).is_some_and(|opening| {
            opening.holders -= 1;
            opening.holders == 0
        });
        if is_last {
            // No script is left to hear of a failure.
            let _ = self.close();
        }
    }
}
