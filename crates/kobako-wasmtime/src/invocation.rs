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
//! The slot also carries the per-invocation wall-clock deadline and the
//! `MemoryLimiter` charging the guest's growth to the memory budget its
//! Cred carries, both read from the wasmtime
//! `epoch_deadline_callback` / `ResourceLimiter` callbacks installed in
//! `Driver::new_store`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use kobako_runtime::dispatch::DispatchHandler;
use kobako_runtime::endpoint::{Calls, ABANDONED};
use kobako_runtime::profile::Profile;
use kobako_runtime::sched::Pauses;

use wasmtime::{Engine, Store};

use crate::cache::TickedStore;
use crate::exports::Exports;
use crate::limiter::MemoryLimiter;
use crate::wasi::Wasi;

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
    deadline: Option<Instant>,
    cpu_timeout: Option<Duration>,
    ticked: Option<TickedStore>,
    limiter: MemoryLimiter,
    wall_entry: Option<Instant>,
    wall_time: Duration,
    in_task: bool,
    pauses: Pauses,
    exports: Option<Exports>,
    hostcall_fuel: usize,
    preamble: Arc<[u8]>,
}

impl Invocation {
    /// The guest's growth is charged to the budget `wasi`'s Cred carries, which
    /// counts it against the run's `memory_limit`.
    pub(crate) fn new(wasi: Wasi) -> Self {
        let limiter = MemoryLimiter::new(wasi.cred().memory_budget().clone());
        Self {
            wasi,
            calls: Calls::default(),
            deadline: None,
            cpu_timeout: None,
            ticked: None,
            limiter,
            wall_entry: None,
            wall_time: Duration::ZERO,
            in_task: false,
            pauses: Pauses::default(),
            exports: None,
            hostcall_fuel: 0,
            preamble: Arc::from([]),
        }
    }

    /// The Store the invocation's guest runs in. Each host call may have the
    /// host copy at most the run's `memory_limit` out of the guest, or
    /// wasmtime's default with no limit, as a one-call lift is overhead the
    /// limit sizes.
    pub(crate) fn into_store(self, engine: &Engine) -> wasmtime::Result<Store<Self>> {
        let fuel = self.limiter.budget().limit();
        let mut store = Store::try_new(engine, self)?;
        if let Some(fuel) = fuel {
            store.set_hostcall_fuel(fuel);
        }
        Ok(store)
    }

    /// The Preamble bytes the `preamble` import hands the guest; empty until
    /// an entry sets them.
    pub(crate) fn preamble(&self) -> Arc<[u8]> {
        Arc::clone(&self.preamble)
    }

    pub(crate) fn set_preamble(&mut self, preamble: Vec<u8>) {
        self.preamble = Arc::from(preamble);
    }

    /// How much of the guest's memory the call under way may have the host
    /// copy or walk, as wasmtime hands each host call.
    pub(crate) fn hostcall_fuel(&self) -> usize {
        self.hostcall_fuel
    }

    pub(crate) fn set_hostcall_fuel(&mut self, fuel: usize) {
        self.hostcall_fuel = fuel;
    }

    pub(crate) fn set_exports(&mut self, exports: Exports) {
        self.exports = Some(exports);
    }

    /// `None` until the instance exists, so a host import reached before
    /// then finds no guest to call back into.
    pub(crate) fn exports(&self) -> Option<Exports> {
        self.exports.clone()
    }

    /// The state of the Calls open on this instance.
    pub(crate) fn calls_mut(&mut self) -> &mut Calls<wasmtime::Error> {
        &mut self.calls
    }

    pub(crate) fn bind_on_dispatch(&mut self, handler: Arc<dyn DispatchHandler>) {
        self.calls.bind(handler);
    }

    /// The trap ending an invocation its host gave up on.
    pub(crate) fn abandonment(&self) -> Option<wasmtime::Error> {
        self.calls
            .abandoned()
            .then(|| wasmtime::Error::msg(ABANDONED))
    }

    pub(crate) fn wasi(&self) -> &Wasi {
        &self.wasi
    }

    pub(crate) fn wasi_mut(&mut self) -> &mut Wasi {
        &mut self.wasi
    }

    /// A deadline for a test's Store, which no tick reaches.
    #[cfg(test)]
    pub(crate) fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }

    /// Have the ticker tick for this Store from now on, towards `deadline`.
    pub(crate) fn tick_until(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
        self.ticked.get_or_insert_with(TickedStore::new);
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    pub(crate) fn profile(&self) -> Profile {
        self.wasi.profile()
    }

    pub(crate) fn limiter_mut(&mut self) -> &mut MemoryLimiter {
        &mut self.limiter
    }

    /// Growth past the `declared` bytes the Guest Binary's memories and
    /// tables start with is charged from now on.
    pub(crate) fn arm_memory_budget(&mut self, declared: usize) {
        self.limiter.budget().arm(declared);
    }

    /// Disarmed once the export returns, so post-run host bookkeeping such
    /// as reading the answer back is not charged to the script.
    pub(crate) fn disarm_memory_budget(&mut self) {
        self.limiter.budget().disarm();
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

    /// The cpu time the invocation may take, counted from where its wall
    /// clock starts.
    pub(crate) fn set_cpu_timeout(&mut self, cpu_timeout: Option<Duration>) {
        self.cpu_timeout = cpu_timeout;
    }

    /// The cpu time left to the invocation: its cpu timeout less its wall
    /// time so far, as nothing pauses before the guest's run starts.
    pub(crate) fn cpu_time_left(&self) -> Option<Duration> {
        let entry = self.wall_entry?;
        Some(self.cpu_timeout?.saturating_sub(entry.elapsed()))
    }

    /// Whether the invocation took its cpu timeout before the guest's run
    /// started. The run itself answers through its fatal signal.
    pub(crate) fn is_past_cpu_timeout(&self) -> bool {
        !self.in_task && self.cpu_time_left().is_some_and(|left| left.is_zero())
    }

    /// The guest's run starts on the calling thread, which counts its pauses
    /// from here.
    pub(crate) fn begin_task(&mut self) {
        self.in_task = true;
    }

    /// The guest's run ended, having paused for `pauses` within the wall time.
    pub(crate) fn end_task(&mut self, pauses: Pauses) {
        self.in_task = false;
        self.pauses = pauses;
    }

    pub(crate) fn pauses(&self) -> Pauses {
        self.pauses
    }

    pub(crate) fn memory_peak(&self) -> usize {
        self.limiter.budget().peak()
    }
}

#[cfg(test)]
impl Invocation {
    /// An invocation under `config` whose one network entry holds
    /// `endpoints`.
    pub(crate) fn with_network(
        config: &crate::config::Config,
        endpoints: impl IntoIterator<Item = kobako_runtime::network::Endpoint>,
    ) -> Self {
        use kobako_runtime::grant::Grant;
        use kobako_runtime::network::{Builder, Network};

        let mut entry = Builder::default();
        for endpoint in endpoints {
            entry.endpoint(endpoint);
        }
        let grant = Grant::Network(Network::new("local", Arc::new(entry)).unwrap());
        let wasi = Wasi::for_invocation(config, &[grant]).expect("WASI context must build");
        Self::new(wasi)
    }

    /// A hermetic invocation whose one network entry holds `endpoints`, or
    /// with no network for `None`, under the hermetic config `adjust` moves.
    pub(crate) fn hermetic(
        endpoints: Option<Vec<kobako_runtime::network::Endpoint>>,
        adjust: impl FnOnce(&mut crate::config::Config),
    ) -> Self {
        let mut config =
            crate::config::Config::for_profile(kobako_runtime::profile::Profile::Hermetic);
        adjust(&mut config);
        match endpoints {
            Some(endpoints) => Self::with_network(&config, endpoints),
            None => {
                let wasi = Wasi::for_invocation(&config, &[]).expect("WASI context must build");
                Self::new(wasi)
            }
        }
    }
}
