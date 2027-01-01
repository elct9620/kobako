//! How many runs of one Sandbox wait now, on a lock, an event, a guest
//! thread, or a fork under way, as Linux's `nr_iowait` counts the tasks that
//! wait.

use std::sync::Arc;

use kobako_runtime::fork::{Loan, ProcessLocal};

/// A Sandbox's runs waiting. The count is the process's own: a forked child,
/// which none of its parent's waits goes on in, starts from none.
#[derive(Default)]
pub(crate) struct WaitingRuns(ProcessLocal<usize>);

impl WaitingRuns {
    /// How many wait now.
    pub(crate) fn count(&self) -> usize {
        self.0.with(|count| count.unwrap_or(0))
    }
}

/// Counts one run as waiting until it drops.
pub(crate) struct WaitingRunGuard(Loan<Arc<WaitingRuns>>);

impl WaitingRunGuard {
    pub(crate) fn new(waiting_runs: &Arc<WaitingRuns>) -> Self {
        waiting_runs.0.with(|count| *count.get_or_insert(0) += 1);
        Self(Loan::new(waiting_runs.clone()))
    }
}

impl Drop for WaitingRunGuard {
    fn drop(&mut self) {
        if let Some(waiting_runs) = self.0.take_back() {
            waiting_runs.0.with(|count| {
                if let Some(count) = count {
                    *count -= 1;
                }
            });
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::raw::c_int;

    use super::*;

    #[test]
    fn a_wait_a_forked_child_inherits_takes_nothing_off_the_childs_own_count() {
        let waiting_runs = Arc::default();
        let parent_guard = WaitingRunGuard::new(&waiting_runs);
        // SAFETY: the child counts and exits, touching no Ruby.
        let child = unsafe { libc::fork() };
        if child == 0 {
            let _own = WaitingRunGuard::new(&waiting_runs);
            drop(parent_guard);
            let count = c_int::try_from(waiting_runs.count()).unwrap_or(c_int::MAX);
            // SAFETY: the child exits at once.
            unsafe { libc::_exit(count) };
        }
        let mut status: c_int = 0;
        // SAFETY: reaping the child this test forked.
        unsafe { libc::waitpid(child, &raw mut status, 0) };
        assert_eq!(
            (libc::WIFEXITED(status), libc::WEXITSTATUS(status)),
            (true, 1),
            "a forked child that counts one wait of its own must still count it once a wait its \
             parent counted drops there"
        );
    }
}
