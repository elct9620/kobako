//! A lock its readers never wait on, as Linux's `seqlock_t`: a writer
//! counts each write, and a reader that a write overlapped reads again.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

pub(crate) struct SeqLock {
    /// Holds one writer at a time, as `write_seqlock` takes the lock's
    /// spinlock.
    writer: Mutex<()>,
    /// How many times a write began or ended, odd while one is under way.
    sequence: AtomicUsize,
    /// How many readers wait out a write, for a test to see one waiting.
    #[cfg(test)]
    waiter_count: AtomicUsize,
}

impl SeqLock {
    pub(crate) const fn new() -> Self {
        Self {
            writer: Mutex::new(()),
            sequence: AtomicUsize::new(0),
            #[cfg(test)]
            waiter_count: AtomicUsize::new(0),
        }
    }

    /// How many readers wait out a write, for a test to see one waiting.
    #[cfg(test)]
    pub(crate) fn waiter_count(&self) -> usize {
        self.waiter_count.load(Ordering::SeqCst)
    }

    /// Run `write` with every reader overlapping it told to read again, as
    /// `write_seqlock` and `write_sequnlock` bracket a write.
    pub(crate) fn write<T>(&self, write: impl FnOnce() -> T) -> T {
        let _guard = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        self.sequence.fetch_add(1, Ordering::SeqCst);
        let _ends = WriteEnd(&self.sequence);
        write()
    }

    /// Where the writes stand once none is under way, to ask `read_seqretry`
    /// about later, as `__read_seqcount_begin` spins past an odd count. Holding
    /// the writer's lock a moment waits out the one write it guards.
    pub(crate) fn read_seqbegin(&self) -> usize {
        loop {
            let sequence = self.sequence.load(Ordering::SeqCst);
            if sequence.is_multiple_of(2) {
                return sequence;
            }
            #[cfg(test)]
            self.waiter_count.fetch_add(1, Ordering::SeqCst);
            drop(self.writer.lock().unwrap_or_else(PoisonError::into_inner));
            #[cfg(test)]
            self.waiter_count.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Whether a write began since `read_seqbegin` answered `seq`.
    pub(crate) fn read_seqretry(&self, seq: usize) -> bool {
        self.sequence.load(Ordering::SeqCst) != seq
    }

    /// What `read` answers with no write overlapping it, as
    /// `read_seqbegin_or_lock` reads: first without waiting, then, once a
    /// write overlapped, holding writers off, so writes one after another
    /// never keep a reader reading again.
    pub(crate) fn read<T>(&self, mut read: impl FnMut() -> T) -> T {
        let seq = self.sequence.load(Ordering::SeqCst);
        if seq.is_multiple_of(2) {
            let answer = read();
            if self.sequence.load(Ordering::SeqCst) == seq {
                return answer;
            }
        }
        let _guard = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        read()
    }
}

/// Counts a write as ended once it goes, as Linux's `write_sequnlock` ends
/// every write. A panic unwinding past it ends the write too, an exit the
/// kernel has no counterpart for, so no reader spins on an odd count. Declared
/// after the writer's lock is held, it goes before that lock is let go.
struct WriteEnd<'a>(&'a AtomicUsize);

impl Drop for WriteEnd<'_> {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
