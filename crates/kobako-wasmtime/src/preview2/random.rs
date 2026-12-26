//! What the Wasm Driver answers `wasi:random`. Entropy, insecure or not, and
//! the seed are drawn from what the purpose grants, so a hermetic run reads
//! the same bytes each time; Linux has one `getrandom` for both.

use super::bindings::wasi::random::{insecure, insecure_seed, random};
use crate::invocation::Invocation;
use crate::trap::trap_if_fatal;

/// What one step of drawing entropy draws, Linux's `PAGE_SIZE`.
const PAGE_SIZE: usize = 4096;

impl Invocation {
    /// `len` bytes drawn a page at a time, as Linux's `getrandom` copies a
    /// page at a time: a run past its deadline or interrupted stops between
    /// pages, and more than one call may hold for the guest traps before any
    /// is drawn.
    fn draw_entropy(&mut self, len: u64) -> wasmtime::Result<Vec<u8>> {
        use wasmtime_wasi::p2::bindings::random::random::Host as _;
        let len = usize::try_from(len)
            .ok()
            .filter(|len| *len <= self.per_call_limit() && u32::try_from(*len).is_ok())
            .ok_or_else(|| {
                wasmtime::Error::msg("the guest asked for more entropy than one call may hold")
            })?;
        let random = wasmtime_wasi::WasiView::ctx(self.wasi_mut().ambient_mut())
            .ctx
            .random();
        let mut bytes = Vec::with_capacity(len);
        while bytes.len() < len {
            if !bytes.is_empty() {
                trap_if_fatal()?;
            }
            let page = (len - bytes.len()).min(PAGE_SIZE);
            bytes.extend(random.get_random_bytes(page as u64)?);
        }
        Ok(bytes)
    }

    /// One `u64` drawn from the entropy the purpose grants.
    fn draw_u64(&mut self) -> wasmtime::Result<u64> {
        use wasmtime_wasi::p2::bindings::random::random::Host as _;
        wasmtime_wasi::WasiView::ctx(self.wasi_mut().ambient_mut())
            .ctx
            .random()
            .get_random_u64()
    }
}

impl random::Host for Invocation {
    fn get_random_bytes(&mut self, len: u64) -> wasmtime::Result<Vec<u8>> {
        self.draw_entropy(len)
    }

    fn get_random_u64(&mut self) -> wasmtime::Result<u64> {
        self.draw_u64()
    }
}

impl insecure::Host for Invocation {
    fn get_insecure_random_bytes(&mut self, len: u64) -> wasmtime::Result<Vec<u8>> {
        self.draw_entropy(len)
    }

    fn get_insecure_random_u64(&mut self) -> wasmtime::Result<u64> {
        self.draw_u64()
    }
}

impl insecure_seed::Host for Invocation {
    fn insecure_seed(&mut self) -> wasmtime::Result<(u64, u64)> {
        Ok((self.draw_u64()?, self.draw_u64()?))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use kobako_runtime::profile::Profile;
    use kobako_runtime::sched::FatalSignal;

    use super::super::bindings::wasi::clocks::wall_clock;
    use super::super::bindings::wasi::random::{
        insecure::Host as _, insecure_seed::Host as _, random::Host as _,
    };
    use super::super::guest::invocation;
    use super::*;
    use crate::run_task;

    /// What each `wasi:random` function answers once, a byte read as a
    /// `u64`, so one comparison holds every source to the same stream.
    fn every_entropy_source(guest: &mut Invocation) -> [u64; 6] {
        let byte = |bytes: wasmtime::Result<Vec<u8>>| u64::from(bytes.expect("entropy answers")[0]);
        let seed = guest.insecure_seed().expect("the seed answers");
        [
            byte(guest.get_random_bytes(1)),
            guest.get_random_u64().expect("entropy answers"),
            byte(guest.get_insecure_random_bytes(1)),
            guest.get_insecure_random_u64().expect("entropy answers"),
            seed.0,
            seed.1,
        ]
    }

    // @behavior RT-047 RT-048
    #[test]
    fn hermetic_denies_ambient_time_and_entropy() {
        let mut guest = invocation(Profile::Hermetic);
        let now = wall_clock::Host::now(&mut guest).expect("the clock answers");
        assert_eq!(
            (
                (now.seconds, now.nanoseconds),
                every_entropy_source(&mut guest)
            ),
            ((0, 0), [0; 6]),
            "a hermetic guest's wall-clock.now must read the Unix epoch, and get-random-bytes, \
             get-random-u64, their insecure pair, and insecure-seed the constant stream, not \
             host time or entropy"
        );
    }

    // @behavior RT-050
    #[test]
    fn permissive_grants_host_entropy() {
        let mut guest = invocation(Profile::Permissive);
        // A byte of host entropy is zero one time in 256, so each source is
        // drawn until it answers non-zero; the constant stream never does.
        let drawn = (0..64).fold([0u64; 6], |seen, _| {
            let next = every_entropy_source(&mut guest);
            std::array::from_fn(|i| seen[i] | next[i])
        });
        assert!(
            drawn.iter().all(|value| *value != 0),
            "a permissive guest's get-random-bytes, get-random-u64, their insecure pair, and \
             insecure-seed must each be drawn from host entropy, not the constant stream; got \
             {drawn:?}"
        );
    }

    // One page fits the limit and two do not, so only a check of the whole
    // length before drawing tells them apart.
    // @behavior RT-416
    #[test]
    fn entropy_asked_for_past_the_memory_limit_traps_before_any_is_drawn() {
        let mut guest = Invocation::hermetic(None, |config| {
            config.limits.memory_limit = Some(4096);
        });
        let (fits, past) = (
            guest.get_random_bytes(4096).map(|bytes| bytes.len()),
            guest.get_random_bytes(8192).map(|bytes| bytes.len()),
        );
        assert!(
            matches!(fits, Ok(4096)) && past.is_err(),
            "get-random-bytes of a guest whose memory_limit is one page must answer one page, \
             and trap for two before drawing any; got {:?} and {:?}",
            fits.map_err(|trap| trap.to_string()),
            past.map_err(|trap| trap.to_string())
        );
    }

    // The host's constant stream answers any length, so only the check keeps
    // the bytes from being held.
    // @behavior RT-416
    #[test]
    fn entropy_asked_for_with_no_memory_limit_traps_past_128_mib() {
        let mut guest = invocation(Profile::Hermetic);
        let past = (128 << 20) + 1;
        let (fits, secure, insecure) = (
            guest.get_random_bytes(4096).map(|bytes| bytes.len()),
            guest.get_random_bytes(past).map(|bytes| bytes.len()),
            guest
                .get_insecure_random_bytes(past)
                .map(|bytes| bytes.len()),
        );
        assert!(
            matches!(fits, Ok(4096)) && secure.is_err() && insecure.is_err(),
            "get-random-bytes of a guest with no memory_limit must answer one page, and it and \
             get-insecure-random-bytes must trap for a byte past 128 MiB; got {:?}, {:?}, and {:?}",
            fits.map_err(|trap| trap.to_string()),
            secure.map_err(|trap| trap.to_string()),
            insecure.map_err(|trap| trap.to_string())
        );
    }

    // A page is drawn before any check, so one page answers past the
    // deadline and only a check between pages ends a run of two.
    // @behavior RT-417
    #[test]
    fn a_run_reading_entropy_stops_at_its_deadline_between_pages() {
        let mut guest = invocation(Profile::Permissive);
        let (one, two) = run_task(Some(Instant::now()), || {
            (
                guest.get_random_bytes(4096).map(|bytes| bytes.len()),
                guest.get_random_bytes(8192).map(|bytes| bytes.len()),
            )
        });
        assert!(
            matches!(one, Ok(4096))
                && two
                    .as_ref()
                    .err()
                    .is_some_and(|trap| crate::trap::signal_of(trap) == Some(FatalSignal::Deadline)),
            "get-random-bytes by a permissive guest whose run's deadline passed must draw one \
             page, and end a draw of two as timed out between them; got {:?} and {:?}",
            one.map_err(|trap| trap.to_string()),
            two.map_err(|trap| trap.to_string())
        );
    }

    // A fork copies a thread's generator along with the memory, so a child
    // building its context from one would draw what its parent draws. The
    // test reruns alone first: a fork while other tests hold the VFS's locks
    // could leave the child waiting on one of them.
    // @behavior RT-411
    #[cfg(unix)]
    #[test]
    fn a_forked_childs_permissive_guest_reads_entropy_apart_from_its_parents() {
        const ALONE: &str = "KOBAKO_TEST_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let rerun = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "preview2::random::tests::a_forked_childs_permissive_guest_reads_entropy_apart_from_its_parents",
                    "--test-threads=1",
                ])
                .env(ALONE, "1")
                .output()
                .expect("the test binary must run again");
            let printed = String::from_utf8_lossy(&rerun.stdout);
            assert!(
                rerun.status.success() && printed.contains("test result: ok. 1 passed"),
                "a forked child's permissive guest must read an insecure-seed apart from its \
                 parent's, the rerun alone passing this one test; it printed:\n{printed}{}",
                String::from_utf8_lossy(&rerun.stderr)
            );
            return;
        }
        let draw = || {
            let (high, low) = invocation(Profile::Permissive)
                .insecure_seed()
                .expect("entropy must be drawn");
            let mut bytes = [0u8; 16];
            bytes[..8].copy_from_slice(&high.to_le_bytes());
            bytes[8..].copy_from_slice(&low.to_le_bytes());
            bytes
        };
        draw();
        let mut ends = [0; 2];
        // SAFETY: a pipe into two descriptors this test owns.
        assert_eq!(
            unsafe { libc::pipe(ends.as_mut_ptr()) },
            0,
            "a pipe must open"
        );
        // SAFETY: the child is the only test in its process; it draws,
        // writes, and exits without returning to the harness.
        let child = unsafe { libc::fork() };
        if child == 0 {
            let code = match std::panic::catch_unwind(draw) {
                // SAFETY: writing bytes this child owns to its pipe.
                Ok(bytes) => unsafe {
                    i32::from(libc::write(ends[1], bytes.as_ptr().cast(), bytes.len()) != 16)
                },
                Err(_) => 1,
            };
            // SAFETY: the child ends here.
            unsafe { libc::_exit(code) };
        }
        let parent = draw();
        let mut drawn = [0u8; 16];
        let mut status = 0;
        // SAFETY: reading into a buffer this test owns, then reaping the child.
        let read = unsafe {
            libc::close(ends[1]);
            let read = libc::read(ends[0], drawn.as_mut_ptr().cast(), drawn.len());
            libc::close(ends[0]);
            libc::waitpid(child, &mut status, 0);
            read
        };
        assert_eq!(
            (
                read,
                libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0
            ),
            (16, true),
            "a forked child must build a permissive context and draw its insecure-seed"
        );
        assert_ne!(
            drawn, parent,
            "a forked child's permissive guest must read an insecure-seed apart from its parent's"
        );
    }
}
