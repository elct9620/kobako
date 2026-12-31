//! The connections a guest holds open, counted against its Sandbox and the
//! process, as a cgroup's `pids.max` bounds the tasks beneath it. A socket
//! and an HTTP request each hold one charge until released, and a request's
//! connection still sending holds it until it closes; a name lookup holds one
//! until it answers or is dropped, which cancels its query. A budget bounds
//! how many one Invocation makes in all.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use crate::Errno;
use crate::fork::{Loan, ProcessLocal};

/// The process's own count, which bounds nothing until a Host App sets a
/// limit: what its Sandboxes hold together is the Host App's to size, as the
/// host's descriptors are shared with every other program on it.
static PROCESS: LazyLock<Arc<OpenConnections>> = LazyLock::new(|| OpenConnections::new(None));

/// Every connection the process's Sandboxes hold open together, unbounded
/// until `set_limit` bounds it.
pub fn process_connections() -> &'static Arc<OpenConnections> {
    &PROCESS
}

/// How many connections one owner holds open, and the most it may. A count is
/// the process's own: a forked child, which inherits no socket of its
/// parent's runs, starts from none.
pub struct OpenConnections {
    /// The most held at once; `None` lifts the limit.
    limit: Mutex<Option<usize>>,
    /// How many are held, counted in this process alone.
    count: ProcessLocal<usize>,
}

impl OpenConnections {
    /// None held yet, at most `limit` at once; `None` lifts the limit.
    pub fn new(limit: Option<usize>) -> Arc<Self> {
        Arc::new(Self {
            limit: Mutex::new(limit),
            count: ProcessLocal::new(),
        })
    }

    /// Move the limit, as writing `pids.max` does: one held past a lowered
    /// limit stays open, and the next is refused.
    pub fn set_limit(&self, limit: Option<usize>) {
        *self.limit.lock().unwrap_or_else(PoisonError::into_inner) = limit;
    }

    /// One given back at this level alone, as `pids_cancel` takes one off a
    /// single cgroup.
    fn cancel(&self) {
        self.count.with(|count| {
            if let Some(count) = count {
                *count -= 1;
            }
        });
    }
}

/// The most connections the process goes on sending on past the Invocations
/// that made them, as `tcp_max_orphans` bounds a system's. Each holds a host
/// descriptor and up to 64 KiB, and no one run's limit counts another's, so
/// they stay well under the 256 descriptors a macOS process starts with.
const MAX_ORPHANS: usize = 64;

/// The connections still sending past their Invocations.
static ORPHANS: LazyLock<Arc<OpenConnections>> =
    LazyLock::new(|| OpenConnections::new(Some(MAX_ORPHANS)));

/// Every connection the process still sends on past its Invocation.
pub(super) fn orphans() -> &'static Arc<OpenConnections> {
    &ORPHANS
}

/// One connection charged to each count it is held within, uncharged at them
/// all as it drops, as `pids_uncharge` gives a task back up its hierarchy.
pub(crate) struct ConnectionCharge(Loan<Vec<Arc<OpenConnections>>>);

impl Drop for ConnectionCharge {
    fn drop(&mut self) {
        for owner in self.0.take_back().iter().flatten() {
            owner.cancel();
        }
    }
}

/// One connection charged to `sandbox` and the process, or `None` when either
/// is full.
pub(crate) fn try_charge(sandbox: &Arc<OpenConnections>) -> Option<ConnectionCharge> {
    try_charge_within(sandbox, &PROCESS)
}

/// One connection charged to `sandbox` and then `process`, or `None` when
/// either is full.
pub(super) fn try_charge_within(
    sandbox: &Arc<OpenConnections>,
    process: &Arc<OpenConnections>,
) -> Option<ConnectionCharge> {
    try_charge_each(vec![sandbox.clone(), process.clone()])
}

/// One connection charged to each of `owners` in turn, or `None`, charging
/// nothing, when any is full, as `pids_try_charge` charges each level up the
/// hierarchy and cancels those it charged at the first one past its limit.
pub(super) fn try_charge_each(owners: Vec<Arc<OpenConnections>>) -> Option<ConnectionCharge> {
    for (charged, owner) in owners.iter().enumerate() {
        let limit = *owner.limit.lock().unwrap_or_else(PoisonError::into_inner);
        let fits = owner.count.with(|count| {
            let count = count.get_or_insert(0);
            let fits = limit.is_none_or(|limit| *count < limit);
            *count += usize::from(fits);
            fits
        });
        if !fits {
            for owner in &owners[..charged] {
                owner.cancel();
            }
            return None;
        }
    }
    Some(ConnectionCharge(Loan::new(owners)))
}

/// The connections one Invocation may still make, as a Worker spends its
/// subrequests: one is spent as a lookup or a dial is about to leave the host,
/// and none comes back, whether that attempt fails or the connection closes.
pub struct ConnectionBudget {
    /// What is left; `None` lifts the budget.
    left: Option<AtomicUsize>,
}

impl ConnectionBudget {
    /// A budget of `limit` connections; `None` lifts it.
    pub fn new(limit: Option<usize>) -> Arc<Self> {
        Arc::new(Self {
            left: limit.map(AtomicUsize::new),
        })
    }

    /// Spend one, or answer `WouldBlock`, spending nothing, once none is left.
    pub(crate) fn spend(&self) -> Result<(), Errno> {
        let Some(left) = &self.left else {
            return Ok(());
        };
        left.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
            .map(drop)
            .map_err(|_| Errno::WouldBlock)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // @behavior NW-022
    #[test]
    fn a_full_sandbox_opens_no_more_until_one_is_given_back() {
        let sandbox = OpenConnections::new(Some(2));
        let charges = [try_charge(&sandbox), try_charge(&sandbox)];
        let full = try_charge(&sandbox).is_none();
        drop(charges);
        assert!(
            full && try_charge(&sandbox).is_some(),
            "a Sandbox at its open connection limit must open no more until one is given back"
        );
    }

    // @behavior NW-022
    #[test]
    fn a_full_process_opens_no_more_for_any_sandbox() {
        let process = OpenConnections::new(Some(2));
        let (first, second) = (OpenConnections::new(None), OpenConnections::new(None));
        let charges = [
            try_charge_within(&first, &process),
            try_charge_within(&first, &process),
        ];
        let refused = try_charge_within(&second, &process).is_none();
        let counted_while_refused = second.count.with(|count| count.unwrap_or(0));
        drop(charges);
        assert!(
            refused && counted_while_refused == 0 && try_charge_within(&second, &process).is_some(),
            "a process at its limit must open no more for another Sandbox until one is given \
             back, counting nothing against the Sandbox it refused"
        );
    }

    // @behavior NW-022
    #[test]
    fn a_count_made_in_another_process_starts_from_none() {
        let sandbox = OpenConnections::new(Some(2));
        sandbox.count.with(|count| *count = Some(2));
        sandbox.count.inherit();
        assert!(
            try_charge(&sandbox).is_some(),
            "a connection count inherited across a fork must start from none in the child"
        );
    }

    // @behavior NW-022
    #[test]
    fn a_charge_another_process_made_is_not_given_back() {
        let sandbox = OpenConnections::new(Some(1));
        let mut inherited = try_charge(&sandbox).expect("the count has room");
        inherited.0.inherit();
        drop(inherited);
        assert!(
            try_charge(&sandbox).is_none(),
            "a connection a parent counted must free no room in the forked child that drops it"
        );
    }

    // @behavior NW-060
    #[test]
    fn a_lowered_limit_keeps_what_is_open_and_refuses_the_next() {
        let process = OpenConnections::new(Some(3));
        let sandbox = OpenConnections::new(None);
        let charges = [
            try_charge_within(&sandbox, &process),
            try_charge_within(&sandbox, &process),
        ];
        process.set_limit(Some(1));
        let refused = try_charge_within(&sandbox, &process).is_none();
        process.set_limit(None);
        let lifted = try_charge_within(&sandbox, &process).is_some();
        assert!(
            charges.iter().all(Option::is_some) && refused && lifted,
            "OpenConnections::set_limit below what is open must keep each one open and refuse \
             the next, and None must lift the limit"
        );
    }

    // @behavior NW-060
    #[test]
    fn the_processs_limit_starts_lifted() {
        assert_eq!(
            *process_connections()
                .limit
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
            None,
            "process_connections must bound nothing until a Host App sets a limit"
        );
    }
}
