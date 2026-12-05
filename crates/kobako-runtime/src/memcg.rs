//! The memory one Invocation's guest may take, as a virtual machine's RAM is
//! bounded apart from what its runtime holds for it: the guest's pages count
//! in one `memory.current` against `memory.max`, and what the host holds for
//! the guest is bounded by counts and fixed sizes instead.

use std::sync::{Arc, Mutex, PoisonError};

/// What one Invocation's guest has taken against its `memory_limit`: its
/// memories, tables, and heaps grown past what its Guest Binary declares.
/// `None` bounds nothing, while the growth is still counted so the peak is
/// reported either way.
pub struct MemoryBudget {
    limit: Option<usize>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Whether the guest's growth is charged; it is not before the run's
    /// Store opens, nor once the run returns.
    armed: bool,
    /// What the Guest Binary declares, which the growth that creates its
    /// memories and tables fills without charge.
    declared_size: usize,
    /// Every growth since the budget was armed, whichever memory, table, or
    /// heap it lands in.
    growth: usize,
    peak: usize,
    /// The last growth refused since the budget was armed.
    refusal: Option<MemoryLimitExceeded>,
}

impl State {
    fn total(&self) -> usize {
        self.growth.saturating_sub(self.declared_size)
    }
}

impl MemoryBudget {
    pub fn new(limit: Option<usize>) -> Arc<Self> {
        Arc::new(Self {
            limit,
            state: Mutex::default(),
        })
    }

    /// The `memory_limit` the budget holds the run to; `None` lifts it.
    pub fn limit(&self) -> Option<usize> {
        self.limit
    }

    /// Charge the guest's growth from now on, as the run's Store opens, past
    /// the `declared_size` bytes its Guest Binary's memories and tables
    /// start with, so what the binary declares takes none of it.
    pub fn arm(&self, declared_size: usize) {
        let mut state = self.state();
        state.armed = true;
        state.declared_size = declared_size;
        state.growth = 0;
        state.peak = 0;
        state.refusal = None;
    }

    /// Stop charging the guest's growth once the run returns, so reading its
    /// answer back costs the script nothing.
    pub fn disarm(&self) {
        self.state().armed = false;
    }

    /// The most the run held at once, never past `memory_limit`, since a
    /// growth the budget refused never raises it.
    pub fn peak(&self) -> usize {
        self.state().peak
    }

    /// The last growth the budget refused this run, as a cgroup's
    /// `memory.events` counts each charge past `memory.max`. The guest only
    /// sees the growth fail, so this is what tells a run that then fails
    /// apart as the budget's.
    pub(crate) fn refusal(&self) -> Option<MemoryLimitExceeded> {
        self.state().refusal.clone()
    }

    /// Charge `bytes` the guest's memory, table, or heap grows by, refused
    /// where they and what is already taken would pass the limit, as each
    /// page a cgroup's task faults in adds to one `memory.current`. What it
    /// answers gives the charge back should the growth then fail.
    pub fn charge_growth(&self, bytes: usize) -> Result<GrowthCharge, MemoryLimitExceeded> {
        let mut state = self.state();
        if !state.armed {
            return Ok(GrowthCharge { bytes: 0 });
        }
        let before = state.growth;
        state.growth = before.saturating_add(bytes);
        let total = state.total();
        if let Some(limit) = self.limit.filter(|&limit| total > limit) {
            state.growth = before;
            let refusal = MemoryLimitExceeded::new(total, limit);
            state.refusal = Some(refusal.clone());
            return Err(refusal);
        }
        state.peak = state.peak.max(total);
        Ok(GrowthCharge { bytes })
    }

    /// Give back `charge`, a growth the Engine failed to make once the budget
    /// allowed it, so what the run holds counts no memory it never had, as
    /// `page_counter_cancel` gives a charge back. The peak keeps it, as the
    /// watermark the charge raised stays.
    pub fn cancel_growth(&self, charge: GrowthCharge) {
        let mut state = self.state();
        state.growth = state.growth.saturating_sub(charge.bytes);
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The bytes one growth charged, which a growth the Engine fails to make
/// gives back through `MemoryBudget::cancel_growth`.
#[must_use]
pub struct GrowthCharge {
    bytes: usize,
}

/// A growth past the per-invocation memory budget, which the budget records
/// as its refusal, so a run that then fails is told apart as the budget's.
/// Callers use the `Display` impl below — no field is read directly — so the
/// inner state stays private.
#[derive(Clone, Debug)]
pub struct MemoryLimitExceeded {
    requested_size: usize,
    limit: usize,
}

impl MemoryLimitExceeded {
    fn new(requested_size: usize, limit: usize) -> Self {
        Self {
            requested_size,
            limit,
        }
    }
}

impl std::fmt::Display for MemoryLimitExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "memory usage exceeded memory_limit: \
             requested={} bytes, limit={} bytes",
            self.requested_size, self.limit
        )
    }
}

impl std::error::Error for MemoryLimitExceeded {}

#[cfg(test)]
mod tests {
    //! The arithmetic of one budget, so a regression that breaks the baseline
    //! (dropping its subtraction, or letting `arm` carry stale state across
    //! invocations) is caught without a wasmtime `Engine`.
    use super::MemoryBudget;

    fn assert_charged(budget: &MemoryBudget, bytes: usize, what: &str) {
        assert!(
            budget.charge_growth(bytes).is_ok(),
            "{what} through MemoryBudget::charge_growth must be allowed"
        );
    }

    fn assert_refused(budget: &MemoryBudget, bytes: usize, what: &str) {
        assert!(
            budget.charge_growth(bytes).is_err(),
            "{what} through MemoryBudget::charge_growth must be refused"
        );
    }

    // @behavior S-113
    #[test]
    fn what_the_guest_binary_declares_takes_none_of_the_budget() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(2 << 20);
        assert_charged(&budget, 2 << 20, "creating 2 MiB a guest binary declares");
        assert_eq!(
            budget.peak(),
            0,
            "creating the 2 MiB a guest binary declares under a 1 MiB limit must leave the \
             peak memory at 0"
        );
    }

    // @behavior S-256
    #[test]
    fn growths_of_apart_memories_add_up() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(0);
        assert_charged(&budget, 3 << 18, "a 768 KiB growth of one memory");
        assert_refused(
            &budget,
            3 << 18,
            "a 768 KiB growth of another memory beside it under a 1 MiB limit",
        );
    }

    // @behavior S-114
    #[test]
    fn a_growth_within_the_limit_is_allowed() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(2 << 20);
        assert_charged(
            &budget,
            (2 << 20) + (1 << 19),
            "a 512 KiB growth past a 2 MiB baseline under a 1 MiB limit",
        );
    }

    // @behavior S-121
    #[test]
    fn a_growth_past_the_limit_is_refused() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(2 << 20);
        assert_refused(
            &budget,
            4 << 20,
            "a 2 MiB growth past a 2 MiB baseline under a 1 MiB limit",
        );
    }

    // @behavior S-008
    #[test]
    fn each_arming_charges_from_its_own_baseline() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(2 << 20);
        assert_charged(&budget, 3 << 20, "a 1 MiB growth in the first invocation");
        budget.arm(3 << 20);
        assert_charged(
            &budget,
            4 << 20,
            "a 1 MiB growth in the second invocation, past the first one's residue",
        );
    }

    // @behavior S-009
    #[test]
    fn a_budget_without_a_limit_allows_any_growth() {
        let budget = MemoryBudget::new(None);
        budget.arm(0);
        assert_charged(&budget, 100 << 20, "a 100 MiB growth with no limit");
    }

    // @behavior S-116
    #[test]
    fn the_peak_is_zero_before_any_growth() {
        let budget = MemoryBudget::new(Some(1 << 20));
        assert_eq!(
            budget.peak(),
            0,
            "a new budget through MemoryBudget::peak must report 0"
        );
    }

    // @behavior S-115
    #[test]
    fn the_peak_is_the_most_held_at_once() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(2 << 20);
        assert_charged(&budget, (2 << 20) + (1 << 18), "a 256 KiB growth");
        let failed = budget
            .charge_growth(1 << 18)
            .expect("another 256 KiB growth within the limit must be allowed");
        budget.cancel_growth(failed);
        assert_eq!(
            budget.peak(),
            1 << 19,
            "a 256 KiB growth, then one wasmtime failed to make, must leave the peak memory \
             at the 512 KiB the watermark reached"
        );
    }

    // @behavior S-062
    #[test]
    fn a_refused_growth_leaves_the_peak_alone() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(2 << 20);
        assert_charged(&budget, (2 << 20) + (1 << 19), "a 512 KiB growth");
        assert_refused(&budget, 4 << 20, "a 2 MiB growth under a 1 MiB limit");
        assert_eq!(
            budget.peak(),
            1 << 19,
            "a refused 2 MiB growth through MemoryBudget::peak must leave 512 KiB reported"
        );
    }

    // @behavior S-117
    #[test]
    fn each_arming_resets_the_peak() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(2 << 20);
        assert_charged(&budget, (2 << 20) + (1 << 19), "a 512 KiB growth");
        budget.arm(3 << 20);
        assert_eq!(
            budget.peak(),
            0,
            "a second arm through MemoryBudget::peak must report 0"
        );
    }

    // @behavior S-118
    #[test]
    fn a_budget_without_a_limit_still_reports_its_peak() {
        let budget = MemoryBudget::new(None);
        budget.arm(1 << 20);
        assert_charged(&budget, 5 << 20, "a 4 MiB growth with no limit");
        assert_eq!(
            budget.peak(),
            4 << 20,
            "a 4 MiB growth with no limit through MemoryBudget::peak must report 4 MiB"
        );
    }
}
