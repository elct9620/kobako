//! What a forked child keeps of its parent, as Linux's `kernel/fork.c` copies
//! the memory but only the thread that called `fork`. A value made for the
//! process — a count of what its own threads hold, a thread it started, or a
//! descriptor it holds for a guest — is the parent's alone, so the child
//! starts from none.

use std::marker::PhantomData;
use std::ptr;
#[cfg(unix)]
use std::sync::MutexGuard;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

/// How many forks this process descends through, as each child counts one
/// more in the handler `pthread_atfork` runs for it.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The process a value was made in, as Linux's `struct pid` names a task
/// apart from any later one given its number: a forked child inherits the
/// value, but not having made it, and neither does a descendant that the
/// number came round to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Pid {
    number: u32,
    generation: u64,
}

impl Pid {
    /// This process.
    pub(crate) fn current() -> Self {
        watch_forks();
        Self {
            number: std::process::id(),
            generation: GENERATION.load(Ordering::Relaxed),
        }
    }

    /// Whether this process is the one named.
    pub(crate) fn is_current(self) -> bool {
        self == Self::current()
    }

    /// Another process than this one, as a forked child sees its parent.
    #[cfg(test)]
    pub(crate) fn parent() -> Self {
        let current = Self::current();
        Self {
            number: current.number.wrapping_add(1),
            ..current
        }
    }
}

/// Handle each fork from here on, as `pthread_atfork` runs its handlers. The
/// child counts the fork, so a descendant given a dead ancestor's number
/// still tells itself apart, and closes what `CloseOnFork` marks, whose list
/// the forking thread holds across the fork, as glibc holds its own locks.
/// The child's handler only adds and closes, as a child may before it
/// returns from `fork`.
#[cfg(unix)]
fn watch_forks() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    extern "C" fn on_prepare() {
        MARKS_ACROSS_FORK.set(Some(marks()));
    }
    extern "C" fn on_parent() {
        drop(MARKS_ACROSS_FORK.take());
    }
    extern "C" fn on_child() {
        GENERATION.fetch_add(1, Ordering::Relaxed);
        if let Some(mut fds) = MARKS_ACROSS_FORK.take() {
            for fd in fds.drain(..) {
                // SAFETY: each descriptor is the parent's own, closed once
                // here, as the child's copy of a `CloseOnFork` closes nothing.
                unsafe { libc::close(fd) };
            }
        }
    }
    REGISTER.call_once(|| {
        // SAFETY: each handler touches only an atomic, a lock its thread
        // holds, and `close`, as a fork's handlers may.
        let err =
            unsafe { libc::pthread_atfork(Some(on_prepare), Some(on_parent), Some(on_child)) };
        assert_eq!(err, 0, "pthread_atfork must take the fork handlers");
    });
}

/// A process that cannot fork has no child to tell apart.
#[cfg(not(unix))]
fn watch_forks() {}

/// The descriptors `CloseOnFork` marks, which a forked child closes.
#[cfg(unix)]
static CLOSE_ON_FORK: Mutex<Vec<std::os::fd::RawFd>> = Mutex::new(Vec::new());

#[cfg(unix)]
thread_local! {
    /// The marks of `CLOSE_ON_FORK`, held by the thread that forks from
    /// before the fork until the parent and the child each go on.
    static MARKS_ACROSS_FORK: std::cell::Cell<Option<MutexGuard<'static, Vec<std::os::fd::RawFd>>>> =
        const { std::cell::Cell::new(None) };
}

/// The marks of `CLOSE_ON_FORK`, locked.
#[cfg(unix)]
fn marks() -> MutexGuard<'static, Vec<std::os::fd::RawFd>> {
    CLOSE_ON_FORK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A descriptor the process holds for itself, which a forked child closes as
/// it starts, as POSIX's `FD_CLOFORK` marks one where Linux offers none. It
/// closes and loses its mark under the marks' lock, as Linux closes and
/// copies descriptors under one `file_lock`: a fork finds it marked or
/// closed, and no child closes a number the parent has since reused. The
/// child's copy closes nothing as it drops, as the number may be its own by
/// then.
#[cfg(unix)]
pub struct CloseOnFork<T: std::os::fd::AsRawFd> {
    fd: std::os::fd::RawFd,
    io: std::mem::ManuallyDrop<T>,
    maker: Pid,
}

#[cfg(unix)]
impl<T: std::os::fd::AsRawFd> CloseOnFork<T> {
    pub fn new(io: T) -> Self {
        let maker = Pid::current();
        let fd = io.as_raw_fd();
        marks().push(fd);
        Self {
            fd,
            io: std::mem::ManuallyDrop::new(io),
            maker,
        }
    }

    /// The descriptor without its mark, which a forked child keeps from
    /// here on: none in a child of the process that marked it, which closed
    /// it as it started.
    pub fn into_inner(self) -> Option<T> {
        if !self.maker.is_current() {
            return None;
        }
        let mut this = std::mem::ManuallyDrop::new(self);
        unmark(&mut marks(), this.fd);
        // SAFETY: taken once, here, as `this` never drops.
        Some(unsafe { std::mem::ManuallyDrop::take(&mut this.io) })
    }
}

/// Take `fd`'s mark off `fds`.
#[cfg(unix)]
fn unmark(fds: &mut Vec<std::os::fd::RawFd>, fd: std::os::fd::RawFd) {
    if let Some(at) = fds.iter().position(|&marked| marked == fd) {
        fds.swap_remove(at);
    }
}

#[cfg(unix)]
impl<T: std::os::fd::AsRawFd> std::ops::Deref for CloseOnFork<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.io
    }
}

#[cfg(unix)]
impl<T: std::os::fd::AsRawFd> std::ops::DerefMut for CloseOnFork<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.io
    }
}

#[cfg(unix)]
impl<T: std::os::fd::AsRawFd> Drop for CloseOnFork<T> {
    fn drop(&mut self) {
        if !self.maker.is_current() {
            return;
        }
        let mut fds = marks();
        // SAFETY: dropped once, here, and never touched after.
        unsafe { std::mem::ManuallyDrop::drop(&mut self.io) };
        #[cfg(test)]
        testing::closed_still_marked();
        unmark(&mut fds, self.fd);
    }
}

/// The value as it is, on a host whose processes never fork.
#[cfg(not(unix))]
pub(crate) struct CloseOnFork<T>(T);

#[cfg(not(unix))]
impl<T> CloseOnFork<T> {
    pub(crate) fn new(io: T) -> Self {
        Self(io)
    }
}

#[cfg(not(unix))]
impl<T> std::ops::Deref for CloseOnFork<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

#[cfg(not(unix))]
impl<T> std::ops::DerefMut for CloseOnFork<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

#[cfg(all(unix, test))]
pub(crate) mod testing {
    use crate::sched::testing::PausePoint;

    thread_local! {
        static ON_CLOSED_STILL_MARKED: PausePoint = const { PausePoint::new() };
    }

    /// Runs `pause` the next time this thread has closed a `CloseOnFork`'s
    /// descriptor and not yet dropped its mark, so a test holds it there.
    pub(crate) fn on_closed_still_marked(pause: impl FnOnce() + 'static) {
        ON_CLOSED_STILL_MARKED.with(|point| point.once(pause));
    }

    /// Where this thread has closed a `CloseOnFork`'s descriptor, its mark
    /// not yet dropped.
    pub(super) fn closed_still_marked() {
        ON_CLOSED_STILL_MARKED.with(PausePoint::reach);
    }
}

/// A value a process hands out and takes back: a charge to a count, a thread
/// from a pool, a descriptor kept for the next one to wait. A forked child
/// inherits the holder but lent it nothing, so what it lets go of never
/// reaches the child's own count, pool, or slot.
pub struct Loan<T> {
    value: Option<T>,
    lender: Pid,
}

impl<T> Loan<T> {
    /// `value` lent by this process.
    pub fn new(value: T) -> Self {
        Self {
            value: Some(value),
            lender: Pid::current(),
        }
    }

    /// The value for its lender to take back, once: none in a process that
    /// did not lend it, where it drops with the loan.
    pub fn take_back(&mut self) -> Option<T> {
        self.value.take_if(|_| self.lender.is_current())
    }

    /// Stand in for a fork: another process lent the value.
    #[cfg(test)]
    pub(crate) fn inherit(&mut self) {
        self.lender = Pid::parent();
    }
}

impl<T> std::ops::Deref for Loan<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value
            .as_ref()
            .expect("a loan is read until given back")
    }
}

impl<T> std::ops::DerefMut for Loan<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.value
            .as_mut()
            .expect("a loan is read until given back")
    }
}

/// A value of the process that made it, as `thread_local!` keeps one per
/// thread: a forked child, which inherits the memory but none of the parent's
/// other threads, sees none until it makes its own.
pub struct ProcessLocal<T> {
    slot: AtomicPtr<Slot<T>>,
    /// Shared across threads as each slot's lock is.
    _value: PhantomData<Mutex<Option<T>>>,
}

/// One process's value, behind a lock of its own.
struct Slot<T> {
    owner: Pid,
    value: Mutex<Option<T>>,
}

impl<T> ProcessLocal<T> {
    /// None made yet.
    pub const fn new() -> Self {
        Self {
            slot: AtomicPtr::new(ptr::null_mut()),
            _value: PhantomData,
        }
    }

    /// Run `f` on what this process holds, none when another process made
    /// what is held.
    pub fn with<R>(&self, f: impl FnOnce(&mut Option<T>) -> R) -> R {
        let mut value = self
            .own_slot()
            .value
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        f(&mut value)
    }

    /// This process's slot, put in place of another process's, which is left
    /// as it was: a thread that never came along may hold its lock, and its
    /// value may close what this process no longer owns, as a kqueue the
    /// fork did not copy.
    fn own_slot(&self) -> &Slot<T> {
        let current = Pid::current();
        let mut ptr = self.slot.load(Ordering::Acquire);
        loop {
            // SAFETY: a slot in place is freed only as the `ProcessLocal` drops.
            if let Some(slot) = unsafe { ptr.as_ref() }
                && slot.owner == current
            {
                return slot;
            }
            let new_slot = Box::into_raw(Box::new(Slot {
                owner: current,
                value: Mutex::new(None),
            }));
            match self
                .slot
                .compare_exchange(ptr, new_slot, Ordering::AcqRel, Ordering::Acquire)
            {
                // SAFETY: `new_slot` is in place, freed only as the `ProcessLocal` drops.
                Ok(_) => return unsafe { &*new_slot },
                Err(now) => {
                    // SAFETY: `new_slot` never left this thread.
                    drop(unsafe { Box::from_raw(new_slot) });
                    ptr = now;
                }
            }
        }
    }

    /// Stand in for a fork: what is held now was made by another process.
    #[cfg(test)]
    pub(crate) fn inherit(&self) {
        self.inherit_from(Pid::parent());
    }

    /// Stand in for a fork from `parent`. The slot this process made is left
    /// in place for any thread still holding it, as a fork leaves the
    /// parent's.
    #[cfg(test)]
    fn inherit_from(&self, parent: Pid) {
        let value = self.with(Option::take);
        let inherited = Box::into_raw(Box::new(Slot {
            owner: parent,
            value: Mutex::new(value),
        }));
        self.slot.store(inherited, Ordering::Release);
    }
}

impl<T> Default for ProcessLocal<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Drop for ProcessLocal<T> {
    fn drop(&mut self) {
        let ptr = *self.slot.get_mut();
        // SAFETY: a slot in place is freed only here.
        if unsafe { ptr.as_ref() }.is_some_and(|slot| slot.owner.is_current()) {
            // SAFETY: as above, and nothing borrows `self` any more.
            drop(unsafe { Box::from_raw(ptr) });
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::os::fd::AsRawFd;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Barrier};
    use std::thread;

    use super::*;

    /// Counts each drop of itself.
    struct CountsDrops(Arc<AtomicUsize>);

    impl Drop for CountsDrops {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_loan_goes_back_once_in_the_process_that_lent_it() {
        let mut loan = Loan::new(1);
        assert_eq!(
            [loan.take_back(), loan.take_back()],
            [Some(1), None],
            "a value lent in this process must go back to it, once"
        );
    }

    #[test]
    fn a_loan_another_process_lent_drops_without_going_back() {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut loan = Loan::new(CountsDrops(drops.clone()));
        loan.inherit();
        let given_back = loan.take_back().is_some();
        drop(loan);
        assert_eq!(
            (given_back, drops.load(Ordering::SeqCst)),
            (false, 1),
            "a value a parent lent must never go back to its forked child, and must drop there \
             with its holder"
        );
    }

    #[test]
    fn a_value_made_in_another_process_is_not_handed_out() {
        let local = ProcessLocal::new();
        local.with(|slot| *slot = Some(1));
        local.inherit();
        assert_eq!(
            local.with(|slot| *slot),
            None,
            "a ProcessLocal must hand a forked child none of what its parent made"
        );
    }

    #[test]
    fn a_value_made_in_this_process_is_kept() {
        let local = ProcessLocal::new();
        local.with(|slot| *slot = Some(1));
        assert_eq!(
            local.with(|slot| *slot),
            Some(1),
            "a ProcessLocal must keep what this process made"
        );
    }

    #[test]
    fn a_value_an_ancestor_under_the_same_number_made_is_not_handed_out() {
        let local = ProcessLocal::new();
        local.with(|slot| *slot = Some(1));
        let current = Pid::current();
        local.inherit_from(Pid {
            generation: current.generation.wrapping_sub(1),
            ..current
        });
        assert_eq!(
            local.with(|slot| *slot),
            None,
            "a ProcessLocal must hand none of what an ancestor made to a descendant that its \
             process number came round to"
        );
    }

    #[test]
    fn a_value_made_in_another_process_is_never_dropped() {
        let drops = Arc::new(AtomicUsize::new(0));
        let local = ProcessLocal::new();
        local.with(|slot| *slot = Some(CountsDrops(drops.clone())));
        local.inherit();
        local.with(|slot| *slot = Some(CountsDrops(Arc::new(AtomicUsize::new(0)))));
        drop(local);
        assert_eq!(
            drops.load(Ordering::SeqCst),
            0,
            "a ProcessLocal must never drop what another process made, which may close what \
             the forked child no longer owns"
        );
    }

    #[test]
    fn a_value_made_in_this_process_drops_with_it() {
        let drops = Arc::new(AtomicUsize::new(0));
        let local = ProcessLocal::new();
        local.with(|slot| *slot = Some(CountsDrops(drops.clone())));
        drop(local);
        assert_eq!(
            drops.load(Ordering::SeqCst),
            1,
            "a ProcessLocal must drop what this process made as it drops"
        );
    }

    #[test]
    fn threads_replacing_an_inherited_value_at_once_share_one() {
        const THREADS: usize = 8;
        let local = Arc::new(ProcessLocal::<usize>::new());
        local.with(|slot| *slot = Some(100));
        local.inherit();
        let start = Arc::new(Barrier::new(THREADS));
        let threads: Vec<_> = (0..THREADS)
            .map(|_| {
                let (local, start) = (local.clone(), start.clone());
                thread::spawn(move || {
                    start.wait();
                    local.with(|slot| *slot.get_or_insert(0) += 1);
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(
            local.with(|slot| *slot),
            Some(THREADS),
            "threads of a forked child replacing an inherited value at once must all count on \
             the one value this process puts in place"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_forked_child_closes_what_close_on_fork_marks_alone() {
        let (closed_end, _closed_writer) = std::io::pipe().unwrap();
        let (kept_end, _kept_writer) = std::io::pipe().unwrap();
        let fds = [closed_end.as_raw_fd(), kept_end.as_raw_fd()];
        let _close_on_fork = CloseOnFork::new(closed_end);
        let mut ends = [0; 2];
        // SAFETY: a pipe into two descriptors this test owns.
        assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0, "a pipe opens");
        // SAFETY: the child only asks after two descriptors, writes, and exits.
        let child = unsafe { libc::fork() };
        if child == 0 {
            // SAFETY: asking after a descriptor's flags changes nothing.
            let open = fds.map(|fd| u8::from(unsafe { libc::fcntl(fd, libc::F_GETFD) } != -1));
            // SAFETY: the child writes what it found and exits at once.
            unsafe {
                libc::write(ends[1], open.as_ptr().cast(), open.len());
                libc::_exit(0);
            }
        }
        let mut open = [9u8; 2];
        // SAFETY: reading into a buffer this test owns, then reaping the child.
        unsafe {
            libc::close(ends[1]);
            libc::read(ends[0], open.as_mut_ptr().cast(), open.len());
            libc::close(ends[0]);
            libc::waitpid(child, ptr::null_mut(), 0);
        }
        assert_eq!(
            open,
            [0, 1],
            "a forked child must start with a descriptor CloseOnFork marks closed, and one it \
             does not mark still open"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_close_on_fork_another_process_made_closes_nothing_as_it_drops() {
        let (reader, _writer) = std::io::pipe().unwrap();
        let fd = reader.as_raw_fd();
        let mut close_on_fork = CloseOnFork::new(reader);
        close_on_fork.maker = Pid::parent();
        drop(close_on_fork);
        // SAFETY: asking after a descriptor's flags changes nothing.
        let open = unsafe { libc::fcntl(fd, libc::F_GETFD) } != -1;
        let mut fds = marks();
        // SAFETY: the reader never closed it, so the test does, under the
        // marks' lock, as another test may open the number at once.
        unsafe { libc::close(fd) };
        unmark(&mut fds, fd);
        drop(fds);
        assert!(
            open,
            "a forked child letting go of a descriptor its parent marked must leave the number \
             alone, as one the child opened since may bear it"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_descriptor_taken_out_of_close_on_fork_bears_no_mark() {
        let (reader, _writer) = std::io::pipe().unwrap();
        let fd = reader.as_raw_fd();
        let reader = CloseOnFork::new(reader).into_inner();
        assert_eq!(
            (
                reader.as_ref().map(AsRawFd::as_raw_fd),
                marks().contains(&fd)
            ),
            (Some(fd), false),
            "CloseOnFork::into_inner must hand the descriptor back open and unmarked"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_close_on_fork_another_process_made_hands_no_descriptor_out() {
        let (reader, _writer) = std::io::pipe().unwrap();
        let fd = reader.as_raw_fd();
        let mut close_on_fork = CloseOnFork::new(reader);
        close_on_fork.maker = Pid::parent();
        let handed_out = close_on_fork.into_inner();
        if handed_out.is_none() {
            let mut fds = marks();
            // SAFETY: nothing else closes it where none was handed out; under
            // the marks' lock, as another test may open the number at once.
            unsafe { libc::close(fd) };
            unmark(&mut fds, fd);
        }
        assert!(
            handed_out.is_none(),
            "a forked child must be handed no descriptor its parent marked, as the number may be \
             one the child opened since"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_fork_finds_a_dropping_close_on_fork_marked_or_closed() {
        use std::sync::mpsc;

        let (reader, _writer) = std::io::pipe().unwrap();
        let fd = reader.as_raw_fd();
        let close_on_fork = CloseOnFork::new(reader);
        let (pause_tx, pause_rx) = mpsc::channel();
        let (resume_tx, resume_rx) = mpsc::channel::<()>();
        let dropper = std::thread::spawn(move || {
            testing::on_closed_still_marked(move || {
                pause_tx.send(()).unwrap();
                resume_rx.recv().unwrap();
            });
            drop(close_on_fork);
        });
        pause_rx
            .recv_timeout(crate::sched::testing::MAX_WAIT)
            .expect("the drop must reach the point between closing and unmarking");
        // A fork takes the marks as `on_prepare` does; one taking them now
        // must find the descriptor still marked, or already closed.
        let state = CLOSE_ON_FORK.try_lock().ok().map(|fds| {
            // SAFETY: asking after a descriptor's flags changes nothing.
            let open = unsafe { libc::fcntl(fd, libc::F_GETFD) } != -1;
            (fds.contains(&fd), open)
        });
        resume_tx.send(()).unwrap();
        dropper.join().unwrap();
        assert!(
            !matches!(state, Some((false, true))),
            "a fork while a host pipe's descriptor closes must find it marked or closed, never \
             open and unmarked, or the child inherits the end"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_forked_child_counts_one_generation_more() {
        let parent = Pid::current();
        let mut ends = [0; 2];
        // SAFETY: a pipe into two descriptors this test owns.
        assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0, "a pipe opens");
        // SAFETY: the child only reads an atomic, writes, and exits.
        let child = unsafe { libc::fork() };
        if child == 0 {
            let generation = Pid::current().generation.to_ne_bytes();
            // SAFETY: the child writes its generation and exits at once.
            unsafe {
                libc::write(ends[1], generation.as_ptr().cast(), generation.len());
                libc::_exit(0);
            }
        }
        let mut read = [0u8; 8];
        // SAFETY: reading into a buffer this test owns, then reaping the child.
        unsafe {
            libc::close(ends[1]);
            libc::read(ends[0], read.as_mut_ptr().cast(), read.len());
            libc::close(ends[0]);
            libc::waitpid(child, ptr::null_mut(), 0);
        }
        assert_eq!(
            u64::from_ne_bytes(read),
            parent.generation + 1,
            "a child forked after kobako named its process must count one fork more than its \
             parent, so a descendant given the parent's number tells itself apart"
        );
    }
}
