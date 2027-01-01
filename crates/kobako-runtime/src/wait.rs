//! Waiting for what another thread brings, as Linux's wait queues and
//! `do_poll` are: a producer wakes the queue its event stands on, and a
//! poller that registered on that queue looks again. A wait ends once its run
//! is to stop, and for any signal where its thread waits interruptible. It
//! sleeps through the registered Parker, as a lock's slow path does.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Waker;
use std::time::Instant;

use crate::Errno;
use crate::sched::{self, ThreadParker};

/// Where the waiters for one event stand, as Linux's `wait_queue_head_t`.
#[derive(Default)]
pub struct WaitQueueHead {
    waiters: Mutex<Vec<Arc<Waiter>>>,
    /// The tasks waiting here, each woken once and then gone, as an entry
    /// `init_waitqueue_func_entry` makes with `autoremove_wake_function`.
    tasks: Mutex<Vec<Waker>>,
}

impl WaitQueueHead {
    /// Wake every waiter standing here, as `wake_up` does once the event
    /// arrived.
    pub fn wake_up(&self) {
        for waiter in self.waiters().iter() {
            waiter.wake();
        }
        let tasks = std::mem::take(&mut *self.tasks.lock().unwrap_or_else(PoisonError::into_inner));
        for task in tasks {
            task.wake();
        }
    }

    /// Have the task `waker` stands for woken by the next wake here, once, as
    /// `add_wait_queue` adds an entry whose wake function is the task's; a
    /// task already waiting is not added twice.
    pub(crate) fn add(&self, waker: &Waker) {
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        if !tasks.iter().any(|task| task.will_wake(waker)) {
            tasks.push(waker.clone());
        }
    }

    fn waiters(&self) -> MutexGuard<'_, Vec<Arc<Waiter>>> {
        self.waiters.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One sleeping thread as whoever wakes it knows it, as a `poll_wqueues`
/// keeps its `polling_task` and whether it was `triggered`: a wake that
/// arrives before the thread sleeps is kept, so none is lost. It is made on
/// the thread that sleeps on it.
pub(crate) struct Waiter {
    woken: AtomicBool,
    parker: Arc<dyn ThreadParker>,
}

impl Default for Waiter {
    fn default() -> Self {
        Self {
            woken: AtomicBool::new(false),
            parker: sched::thread_parker(),
        }
    }
}

impl Waiter {
    /// Wake the thread, as `wake_up_process` wakes a task.
    pub(crate) fn wake(&self) {
        self.woken.store(true, Ordering::SeqCst);
        self.parker.unpark();
    }

    /// Sleep until woken or `until` passes, as `schedule_timeout` does.
    pub(crate) fn sleep_until(&self, until: Option<Instant>) {
        while !self.woken.swap(false, Ordering::SeqCst) {
            if until.is_some_and(|at| Instant::now() >= at) {
                return;
            }
            self.parker.park(until);
        }
    }
}

/// The queues one poll registered on, as Linux's `poll_table`; dropping it
/// leaves each, as `poll_freewait` does.
pub struct PollTable {
    waiter: Arc<Waiter>,
    queues: Vec<Arc<WaitQueueHead>>,
}

impl Drop for PollTable {
    fn drop(&mut self) {
        for queue in &self.queues {
            queue
                .waiters()
                .retain(|waiter| !Arc::ptr_eq(waiter, &self.waiter));
        }
    }
}

/// Have the poll `table` stands for woken by `queue`, as a file's `->poll`
/// calls `poll_wait`; a poll that will not sleep passes no table. A table
/// stands on a queue once, however many of its sources name it, where Linux
/// adds an entry for each, so whoever wakes the queue wakes the poll once.
pub fn poll_wait(queue: &Arc<WaitQueueHead>, table: Option<&mut PollTable>) {
    if let Some(table) = table {
        if table.queues.iter().any(|entry| Arc::ptr_eq(entry, queue)) {
            return;
        }
        queue.waiters().push(table.waiter.clone());
        table.queues.push(queue.clone());
    }
}

/// Ask `poll` until it finds something ready, `end` passes, or the run is to
/// stop, as Linux's `do_poll` asks each file again whenever a queue it
/// registered on wakes. `end` is read afresh each turn, so a wait whose
/// soonest due moves earlier, as an exchange's next timeout starting once the
/// last ends, sleeps only to the new one. The first ask registers through the
/// table it is handed; nothing ready by `end` answers `None`, a run that is to
/// stop answers EINTR, and a signal ending an interruptible wait answers
/// `Errno::Restart`.
pub fn do_poll<T>(
    end: impl Fn() -> Option<Instant>,
    mut poll: impl FnMut(Option<&mut PollTable>) -> Option<T>,
) -> Result<Option<T>, Errno> {
    let mut table = PollTable {
        waiter: Arc::default(),
        queues: Vec::new(),
    };
    if let Some(ready) = poll(Some(&mut table)) {
        return Ok(Some(ready));
    }
    // A poll that stood on no queue waits on time alone, as a sleep does.
    let resource = (!table.queues.is_empty()).then_some(sched::Resource::Io);
    sleep_polling(&table, resource, end, poll)
}

/// Wait on `queue` until `condition`, or the run is to stop, as Linux's
/// `wait_event_killable` looks at its condition each time the queue wakes.
/// The wait counts as a delay on `resource`.
pub(crate) fn wait_event(
    queue: &Arc<WaitQueueHead>,
    resource: sched::Resource,
    mut condition: impl FnMut() -> bool,
) -> Result<(), Errno> {
    let mut table = PollTable {
        waiter: Arc::default(),
        queues: Vec::new(),
    };
    poll_wait(queue, Some(&mut table));
    if condition() {
        return Ok(());
    }
    let poll = |_: Option<&mut PollTable>| condition().then_some(());
    sleep_polling(&table, Some(resource), || None, poll).map(|_| ())
}

/// Sleep on `table`'s waiter, asking `poll` each time it wakes. The run
/// pauses only while it sleeps: a look runs its own code again, as a Linux
/// task woken from `schedule` does.
fn sleep_polling<T>(
    table: &PollTable,
    resource: Option<sched::Resource>,
    end: impl Fn() -> Option<Instant>,
    mut poll: impl FnMut(Option<&mut PollTable>) -> Option<T>,
) -> Result<Option<T>, Errno> {
    let _entry = sched::prepare_to_wait(&table.waiter);
    sched::wait_on(resource, || {
        loop {
            if let Some(ends) = sched::signal_pending_state() {
                return Err(ends);
            }
            let end = end();
            if end.is_some_and(|end| Instant::now() >= end) {
                return Ok(None);
            }
            sched::sleep(|| table.waiter.sleep_until(soonest(end, sched::deadline())));
            if let Some(ready) = poll(None) {
                return Ok(Some(ready));
            }
        }
    })
}

/// The sooner of two times a sleep ends at, either of which may be none.
pub(crate) fn soonest(one: Option<Instant>, other: Option<Instant>) -> Option<Instant> {
    match (one, other) {
        (Some(one), Some(other)) => Some(one.min(other)),
        (one, other) => one.or(other),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::sched::testing::{
        MAX_WAIT, count_waits, is_paused, join, wait_until, within_max_wait,
    };
    use crate::sched::{Task, run_task};

    /// An end `after` from now, the same each time it is read.
    fn end_after(after: Duration) -> impl Fn() -> Option<Instant> {
        let end = Instant::now() + after;
        move || Some(end)
    }

    // @behavior RT-335
    #[test]
    fn a_poll_looks_again_once_the_queue_it_registered_on_wakes() {
        let queue = Arc::new(WaitQueueHead::default());
        let ready = Arc::new(AtomicBool::new(false));
        let waits = count_waits();
        let producer = {
            let (queue, ready) = (queue.clone(), ready.clone());
            thread::spawn(move || {
                // The poller has asked once and sleeps through the `Parker`, so
                // only the wake makes it look again before its run's deadline.
                wait_until("the poll waiting on its queue", || {
                    !queue.waiters().is_empty() && waits.load(Ordering::SeqCst) > 0
                });
                ready.store(true, Ordering::SeqCst);
                queue.wake_up();
            })
        };
        let answer = within_max_wait(|| {
            do_poll(
                || None,
                |table| {
                    poll_wait(&queue, table);
                    // What the poll finds once its run's deadline passed is
                    // what the deadline woke it to, not the wake.
                    let woken = !crate::sched::fatal_signal_pending();
                    (woken && ready.load(Ordering::SeqCst)).then_some("ready")
                },
            )
        });
        join("the producer", producer);
        assert!(
            answer == Ok(Some("ready")) && queue.waiters().is_empty(),
            "do_poll with no timeout over a queue another thread wakes once its event arrives \
             must answer what the poll then finds before its run's deadline ends it with \
             EINTR, and leave the queue, got {answer:?}"
        );
    }

    // @behavior RT-435
    #[test]
    fn a_wait_pauses_its_run_while_it_sleeps_and_not_while_it_looks() {
        assert_eq!(
            looks_of_a_woken_wait(|wait| wait()),
            (Ok(Some(())), vec![false, false], true),
            "do_poll over a queue another thread wakes must pause its run while it sleeps, and \
             run each look outside the pause, the first and the one the wake brings"
        );
    }

    // @behavior RT-436
    #[test]
    fn a_wait_inside_a_pause_leaves_its_run_paused() {
        assert_eq!(
            looks_of_a_woken_wait(|wait| crate::sched::pause(wait)),
            (Ok(Some(())), vec![true, true], true),
            "do_poll inside a pause, as a Host App's code reaches it, must leave its run paused \
             through each look, so none of that code counts as cpu time"
        );
    }

    /// What a `do_poll` that `around` runs answers once another thread wakes
    /// its queue, whether its run was paused at each look, and whether it was
    /// while the wait slept.
    fn looks_of_a_woken_wait(
        around: impl FnOnce(&mut dyn FnMut() -> Result<Option<()>, Errno>) -> Result<Option<()>, Errno>,
    ) -> (Result<Option<()>, Errno>, Vec<bool>, bool) {
        let queue = Arc::new(WaitQueueHead::default());
        let slept_paused = Arc::new(AtomicBool::new(false));
        let waits = count_waits();
        let task = Task::current();
        let producer = {
            let (queue, slept_paused) = (queue.clone(), slept_paused.clone());
            let task = task.clone();
            thread::spawn(move || {
                wait_until("the poll waiting on its queue", || {
                    !queue.waiters().is_empty() && waits.load(Ordering::SeqCst) > 0
                });
                slept_paused.store(is_paused(&task), Ordering::SeqCst);
                queue.wake_up();
            })
        };
        let mut looks = Vec::new();
        let answer = within_max_wait(|| {
            around(&mut || {
                do_poll(
                    || None,
                    |table| {
                        poll_wait(&queue, table);
                        looks.push(is_paused(&task));
                        (looks.len() > 1).then_some(())
                    },
                )
            })
        });
        join("the producer", producer);
        (answer, looks, slept_paused.load(Ordering::SeqCst))
    }

    // A guest may list one source many times over, each through a handle of
    // its own, and the reactor wakes every waiter a queue holds on each
    // event, so the wait must stand there once.
    // @behavior RT-427
    #[test]
    fn a_poll_naming_one_queue_many_times_stands_on_it_once() {
        let queue = Arc::new(WaitQueueHead::default());
        let mut waiter_count = None;
        let answer = do_poll(end_after(Duration::from_millis(20)), |table| {
            match table {
                Some(table) => {
                    for _ in 0..2000 {
                        poll_wait(&queue, Some(&mut *table));
                    }
                }
                None => waiter_count = Some(queue.waiters().len()),
            }
            None::<()>
        });
        assert_eq!(
            (answer, waiter_count, queue.waiters().len()),
            (Ok(None), Some(1), 0),
            "a poll whose 2000 sources all stand on one queue must stand on it once while it \
             sleeps, and leave it as the poll ends"
        );
    }

    /// A task's wake, counted.
    #[derive(Default)]
    struct CountsWakes(std::sync::atomic::AtomicUsize);

    impl std::task::Wake for CountsWakes {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_task_waiting_on_a_queue_is_woken_once_by_its_next_wake() {
        let queue = WaitQueueHead::default();
        let wakes = Arc::new(CountsWakes::default());
        let waker = Waker::from(wakes.clone());
        queue.add(&waker);
        queue.add(&waker);
        queue.wake_up();
        queue.wake_up();
        assert_eq!(
            wakes.0.load(Ordering::SeqCst),
            1,
            "a task added to a wait queue twice must be woken once by the next wake_up and not \
             by a later one, as an autoremoving wait entry leaves once it wakes"
        );
    }

    // @behavior RT-335
    #[test]
    fn a_poll_finding_nothing_answers_none_once_its_timeout_passes() {
        let start = Instant::now();
        let answer = do_poll(end_after(Duration::from_millis(20)), |_| None::<()>);
        assert!(
            answer == Ok(None) && start.elapsed() >= Duration::from_millis(20),
            "do_poll with a 20 ms timeout over nothing ready must answer None once it passes, \
             got {answer:?} after {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn a_poll_on_a_queue_counts_as_io_and_one_on_time_alone_does_not() {
        let queue = Arc::new(WaitQueueHead::default());
        let (_, on_queue) = run_task(None, None, None, || {
            do_poll(end_after(Duration::from_millis(5)), |table| {
                poll_wait(&queue, table);
                None::<()>
            })
        });
        let (_, on_time) = run_task(None, None, None, || {
            do_poll(end_after(Duration::from_millis(5)), |_| None::<()>)
        });
        assert_eq!(
            (on_queue.delays.io.count, on_time.delays.io.count),
            (1, 0),
            "a poll standing on a queue must count one io delay even as it times out, \
             and a poll on time alone, as a sleep, none"
        );
    }

    // @behavior RT-395
    #[test]
    fn a_poll_sleeps_only_to_its_end_once_a_wake_moves_it_earlier() {
        let queue = Arc::new(WaitQueueHead::default());
        let deadline = Arc::new(Mutex::new(None::<Instant>));
        let far = Instant::now() + Duration::from_secs(30);
        let waits = count_waits();
        let waker = {
            let (queue, deadline) = (queue.clone(), deadline.clone());
            thread::spawn(move || {
                wait_until("the poll waiting on its queue", || {
                    !queue.waiters().is_empty() && waits.load(Ordering::SeqCst) > 0
                });
                *deadline.lock().unwrap() = Some(Instant::now() + Duration::from_millis(20));
                queue.wake_up();
            })
        };
        let answer = within_max_wait(|| {
            do_poll(
                || Some(deadline.lock().unwrap().unwrap_or(far)),
                |table| {
                    poll_wait(&queue, table);
                    None::<()>
                },
            )
        });
        join("the waker", waker);
        assert_eq!(
            answer,
            Ok(None),
            "do_poll over nothing ready, its 30 s end moved to 20 ms after a wake, must answer \
             None once the moved end passes, before its run's deadline ends it with EINTR"
        );
    }

    // @behavior RT-267
    #[test]
    fn a_poll_ends_with_eintr_once_its_thread_is_interrupted() {
        let poller_task = Arc::new(Mutex::new(None));
        let poller = {
            let poller_task = poller_task.clone();
            thread::spawn(move || {
                // Past the longest a test waits, so only the interrupt ends
                // the poll before the test gives up on it.
                run_task(Some(Instant::now() + MAX_WAIT * 3), None, None, || {
                    *poller_task.lock().unwrap() = Some((Task::current(), count_waits()));
                    do_poll(|| None, |_| None::<()>)
                })
                .0
            })
        };
        wait_until("the poll going to sleep", || {
            poller_task
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|(_, waits)| waits.load(Ordering::SeqCst) == 1)
        });
        poller_task.lock().unwrap().as_ref().unwrap().0.interrupt();
        let answer = join("the interrupted poll ending", poller);
        assert_eq!(
            answer,
            Err(Errno::Interrupted),
            "a poll with no timeout, its thread interrupted as it sleeps, must answer EINTR \
             before its deadline"
        );
    }

    // @behavior RT-267
    #[test]
    fn a_poll_ends_with_eintr_once_its_deadline_passes() {
        let (answer, _) = run_task(
            Some(Instant::now() + Duration::from_millis(20)),
            None,
            None,
            || do_poll(|| None, |_| None::<()>),
        );
        assert_eq!(
            answer,
            Err(Errno::Interrupted),
            "do_poll with no timeout, past its run's deadline, must answer EINTR"
        );
    }

    // @behavior RT-336
    #[test]
    fn a_poll_that_sleeps_sleeps_through_the_registered_parker() {
        let waits = count_waits();
        let _ = do_poll(end_after(Duration::from_millis(1)), |_| None::<()>);
        let _ = do_poll(end_after(Duration::from_secs(1)), |_| Some(()));
        assert_eq!(
            waits.load(Ordering::SeqCst),
            1,
            "do_poll must sleep through the registered Parker only when its first ask finds \
             nothing ready"
        );
    }
}
