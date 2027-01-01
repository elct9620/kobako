//! Room for what the host writes during a Call, its Reply or the arguments of
//! a yield, made before the host writes it.
//!
//! The host takes that room while no collection may run, so a run whose memory
//! is full of garbage would end there. Making the room first collects where
//! there is none. Only the host knows how much it writes, so a Call as it
//! leaves, and a yield as it ends, makes a quarter of what the run has grown
//! by: a run that took little has little to collect, and one that makes many
//! Calls peaks little higher for it.

use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The memory the run started with.
static STARTED_WITH: AtomicUsize = AtomicUsize::new(0);

/// The most room made at once. Halved each time a collection could not make
/// it, so a run whose live objects leave less does not collect every time.
static MOST: AtomicUsize = AtomicUsize::new(256 * 1024);

/// Records the memory a run starts with.
pub(crate) fn start_run() {
    STARTED_WITH.store(memory_len(), Ordering::Relaxed);
}

/// Makes room for what the host writes next, collecting where there is none.
pub(crate) fn reserve() {
    let growth = memory_len().saturating_sub(STARTED_WITH.load(Ordering::Relaxed));
    let len = MOST.load(Ordering::Relaxed).min(growth / 4);
    let mut room = Vec::<u8>::new();
    if room.try_reserve_exact(len).is_err() {
        MOST.store(len / 2, Ordering::Relaxed);
    }
    // Kept from the optimizer, which may leave out room nothing uses.
    drop(black_box(room));
}

/// The bytes the guest's linear memory holds, 0 outside a Guest Binary.
fn memory_len() -> usize {
    #[cfg(target_arch = "wasm32")]
    {
        core::arch::wasm32::memory_size::<0>() * 64 * 1024
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}
