//! What the Wasm Driver answers `wasi:clocks`: each clock reads the clocks
//! the purpose grants, which the guest's waits pass on too.

use std::time::{Duration, Instant};

use wasmtime::component::Resource;

use super::bindings::wasi::clocks::{monotonic_clock, timezone, wall_clock};
use super::io::Pollable;
use super::unoffered_error;
use crate::invocation::Invocation;

impl Invocation {
    /// A pollable on the guest's own clocks, `nanos` of host time from now;
    /// the wait holding it decides when it is due.
    fn subscribe_clock(&mut self, nanos: u64) -> wasmtime::Result<Resource<Pollable>> {
        self.table_mut().push(Pollable::Clock {
            at: Instant::now() + Duration::from_nanos(nanos),
        })
    }
}

impl monotonic_clock::Host for Invocation {
    fn now(&mut self) -> wasmtime::Result<monotonic_clock::Instant> {
        Ok(self.wasi().clocks().monotonic_now())
    }

    /// A pollable ready once the monotonic clock reads `when`, at once where
    /// it already does.
    fn subscribe_instant(
        &mut self,
        when: monotonic_clock::Instant,
    ) -> wasmtime::Result<Resource<Pollable>> {
        let now = self.wasi().clocks().monotonic_now();
        self.subscribe_clock(when.saturating_sub(now))
    }

    fn subscribe_duration(
        &mut self,
        when: monotonic_clock::Duration,
    ) -> wasmtime::Result<Resource<Pollable>> {
        self.subscribe_clock(when)
    }

    fn resolution(&mut self) -> wasmtime::Result<monotonic_clock::Duration> {
        Ok(self.wasi().clocks().monotonic_resolution())
    }
}

impl wall_clock::Host for Invocation {
    fn now(&mut self) -> wasmtime::Result<wall_clock::Datetime> {
        let nanos = self.wasi().clocks().wall_now();
        Ok(wall_clock::Datetime {
            seconds: nanos / 1_000_000_000,
            nanoseconds: (nanos % 1_000_000_000) as u32,
        })
    }

    fn resolution(&mut self) -> wasmtime::Result<wall_clock::Datetime> {
        let resolution = self.wasi().clocks().wall_resolution();
        Ok(wall_clock::Datetime {
            seconds: resolution.as_secs(),
            nanoseconds: resolution.subsec_nanos(),
        })
    }
}

/// `@unstable`, so the linker leaves it out and no guest reaches it.
impl timezone::Host for Invocation {
    fn display(&mut self, _: wall_clock::Datetime) -> wasmtime::Result<timezone::TimezoneDisplay> {
        Err(unoffered_error("timezone.display"))
    }

    fn utc_offset(&mut self, _: wall_clock::Datetime) -> wasmtime::Result<i32> {
        Err(unoffered_error("timezone.utc-offset"))
    }
}

#[cfg(test)]
mod tests {
    use kobako_runtime::profile::Profile;
    use kobako_runtime::sched::FatalSignal;

    use super::super::guest::invocation;
    use super::*;
    use crate::run_task;

    // @behavior RT-049
    #[test]
    fn permissive_grants_live_ambient_time() {
        let now =
            wall_clock::Host::now(&mut invocation(Profile::Permissive)).expect("the clock answers");
        let host = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the host clock reads past the epoch")
            .as_secs();
        assert!(
            now.seconds.abs_diff(host) < 60,
            "wall-clock.now for a permissive guest must read live host time, not {} seconds \
             past the epoch against the host's {host}",
            now.seconds
        );
    }

    // @behavior RT-426
    #[test]
    fn a_host_call_returning_past_its_runs_deadline_ends_the_run_there() {
        let mut guest = invocation(Profile::Hermetic);
        let (is_ok, exit) = run_task(Some(Instant::now()), || {
            let is_ok = wall_clock::Host::now(&mut guest).is_ok();
            (is_ok, guest.syscall_exit_to_user_mode())
        });
        assert!(
            is_ok
                && exit
                    .as_ref()
                    .is_some_and(|trap| crate::trap::signal_of(trap) == Some(FatalSignal::Deadline)),
            "wall-clock.now returning once its run's deadline passed must answer, and the exit \
             each WASI 0.2 import makes before the guest reads its answer must end the run as \
             timed out; got {:?}",
            exit.map(|trap| trap.to_string())
        );
    }
}
