//! Per-invocation host state — one `Invocation` per OS thread for the
//! lifetime of one `Driver` invoke call.
//!
//! Owned as the data of each per-invocation `wasmtime::Store`
//! and threaded through every host import —
//! the `upcall` dispatcher reads the bound dispatch handler, the `preamble`
//! import the Invocation's Preamble,
//! and the WASI imports read the invocation's `Wasi` context, which the
//! Store is created with.
//!
//! The slot also carries the `MemoryLimiter` charging the guest's growth to
//! the memory budget its Cred carries, read from the wasmtime
//! `ResourceLimiter` callback installed in `Driver::store`.

use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kobako_runtime::dispatch::DispatchHandler;
use kobako_runtime::endpoint::Calls;
use kobako_runtime::memcg::MemoryBudget;
use kobako_runtime::profile::Profile;

use wasmtime::{CallHook, Engine, Store};

use crate::cache::TickedStore;
use crate::exports::EntryPoint;
use crate::limiter::MemoryLimiter;
use crate::trap;
use crate::wasi::Wasi;

/// What one host call may hold for a guest with no `memory_limit`,
/// wasmtime's default `hostcall_fuel`.
const UNLIMITED_PER_CALL: usize = 128 << 20;

/// Per-invocation host state, owned by the invocation's own Store.
/// Threaded through every host import callback.
///
/// All field access is mediated by methods on this type — the `Wasi`
/// context arrives with the invocation, the dispatch handler is set once
/// via `Invocation::bind_on_dispatch`, and the captures are read back
/// through `Invocation::wasi` after the run. The fields are private so
/// the mutation surface stays narrow.
pub(crate) struct Invocation {
    wasi: Wasi,
    calls: Calls<wasmtime::Error>,
    ticked_store: Option<TickedStore>,
    limiter: MemoryLimiter,
    wall_entry: Option<Instant>,
    wall_time: Duration,
    entry_point: Option<EntryPoint>,
    preamble: Arc<[u8]>,
    /// Whether a WASI call is under way and not checked yet as it returns.
    in_syscall: bool,
}

impl Invocation {
    /// The guest's growth is charged to the budget `wasi`'s Cred carries, which
    /// counts it against the run's `memory_limit`.
    pub(crate) fn new(wasi: Wasi) -> Self {
        let limiter = MemoryLimiter::new(wasi.cred().memory_budget().clone());
        Self {
            wasi,
            calls: Calls::default(),
            ticked_store: None,
            limiter,
            wall_entry: None,
            wall_time: Duration::ZERO,
            entry_point: None,
            preamble: Arc::from([]),
            in_syscall: false,
        }
    }

    /// The most bytes one host call may hold for the guest: the run's
    /// `memory_limit`, or `UNLIMITED_PER_CALL` with none, as what one call
    /// copies is overhead the limit sizes.
    pub(crate) fn per_call_limit(&self) -> usize {
        self.limiter.budget().limit().unwrap_or(UNLIMITED_PER_CALL)
    }

    /// The Store the invocation's guest runs in. Each host call may have the
    /// host copy at most `per_call_limit` out of the guest. Each WASI call that
    /// answers ends the run as it returns if the run is to stop there, as
    /// Linux checks on leaving each syscall. wasmtime calls the hook on leaving
    /// its own runtime too, as an allocation or a caught exception does, where
    /// no host call stopped the run; kobako's own imports check as they answer.
    pub(crate) fn into_store(self, engine: &Engine) -> wasmtime::Result<Store<Self>> {
        let fuel = self.per_call_limit();
        let mut store = Store::try_new(engine, self)?;
        store.set_hostcall_fuel(fuel);
        store.call_hook(|mut invocation, hook| {
            let invocation = invocation.data_mut();
            match hook {
                CallHook::ReturningFromHost if mem::take(&mut invocation.in_syscall) => {
                    invocation.syscall_exit_to_user_mode().map_or(Ok(()), Err)
                }
                _ => Ok(()),
            }
        });
        Ok(store)
    }

    /// The state a WASI call answers from, the call checked as it returns.
    pub(crate) fn syscall_enter_from_user_mode(&mut self) -> &mut Self {
        self.in_syscall = true;
        self
    }

    /// The Preamble bytes the `preamble` import hands the guest; empty until
    /// an entry sets them.
    pub(crate) fn preamble(&self) -> Arc<[u8]> {
        Arc::clone(&self.preamble)
    }

    pub(crate) fn set_preamble(&mut self, preamble: Arc<[u8]>) {
        self.preamble = preamble;
    }

    pub(crate) fn set_entry_point(&mut self, entry_point: EntryPoint) {
        self.entry_point = Some(entry_point);
    }

    /// `None` until the instance exists, so a host import reached before
    /// then finds no guest to call back into.
    pub(crate) fn entry_point(&self) -> Option<EntryPoint> {
        self.entry_point.clone()
    }

    /// The state of the Calls open on this instance.
    pub(crate) fn calls_mut(&mut self) -> &mut Calls<wasmtime::Error> {
        &mut self.calls
    }

    pub(crate) fn bind_on_dispatch(&mut self, handler: Arc<dyn DispatchHandler>) {
        self.calls.bind(handler);
    }

    /// The trap a host call ends the run with as it returns, if the run is to
    /// stop there.
    pub(crate) fn syscall_exit_to_user_mode(&self) -> Option<wasmtime::Error> {
        self.calls.syscall_exit_to_user_mode().map(trap::error_of)
    }

    pub(crate) fn wasi(&self) -> &Wasi {
        &self.wasi
    }

    pub(crate) fn wasi_mut(&mut self) -> &mut Wasi {
        &mut self.wasi
    }

    /// Have the ticker tick for this Store from now on.
    pub(crate) fn tick(&mut self) {
        self.ticked_store.get_or_insert_with(TickedStore::new);
    }

    pub(crate) fn profile(&self) -> Profile {
        self.wasi.profile()
    }

    pub(crate) fn limiter_mut(&mut self) -> &mut MemoryLimiter {
        &mut self.limiter
    }

    /// The budget the guest's growth is charged to, which keeps the growth it
    /// refused.
    pub(crate) fn memory_budget(&self) -> &MemoryBudget {
        self.limiter.budget()
    }

    /// Stamped as the Store opens, so instantiating the guest and writing its
    /// request count as the `timeout` counts them, and post-run host
    /// bookkeeping stays out.
    pub(crate) fn start_wall_clock(&mut self) {
        self.wall_entry = Some(Instant::now());
    }

    pub(crate) fn stop_wall_clock(&mut self) {
        if let Some(entry) = self.wall_entry.take() {
            self.wall_time = entry.elapsed();
        }
    }

    pub(crate) fn wall_time(&self) -> Duration {
        self.wall_time
    }
}

#[cfg(test)]
impl Invocation {
    /// An invocation under `config` whose one egress entry holds
    /// `endpoints`.
    pub(crate) fn with_egress(
        config: &crate::config::Config,
        endpoints: impl IntoIterator<Item = kobako_runtime::egress::Endpoint>,
    ) -> Self {
        use kobako_runtime::egress::{Builder, Egress};
        use kobako_runtime::grant::Grant;

        let mut entry = Builder::default();
        for endpoint in endpoints {
            entry.endpoint(endpoint);
        }
        let grant = Grant::Egress(Egress::new("local", Arc::new(entry)).unwrap());
        let wasi = Wasi::for_invocation(config, &[grant], None).expect("WASI context must build");
        Self::new(wasi)
    }

    /// A hermetic invocation whose one egress entry holds `endpoints`, or
    /// with no network for `None`, under the hermetic config `adjust` moves.
    pub(crate) fn hermetic(
        endpoints: Option<Vec<kobako_runtime::egress::Endpoint>>,
        adjust: impl FnOnce(&mut crate::config::Config),
    ) -> Self {
        let mut config =
            crate::config::Config::for_profile(kobako_runtime::profile::Profile::Hermetic);
        adjust(&mut config);
        match endpoints {
            Some(endpoints) => Self::with_egress(&config, endpoints),
            None => {
                let wasi =
                    Wasi::for_invocation(&config, &[], None).expect("WASI context must build");
                Self::new(wasi)
            }
        }
    }
}
