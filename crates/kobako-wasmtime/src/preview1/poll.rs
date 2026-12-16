//! `poll_oneoff`, the guest's wait: for a clock, or for a descriptor to be
//! ready.
//!
//! Each subscription becomes the pollable preview2 waits on, and preview2's
//! poll answers which are ready, as wasmtime-wasi's preview1 builds its
//! `poll_oneoff` on preview2's pollables. A file is ready at once; a
//! standard stream's pipe end, which the Host App may feed or drain, is
//! waited on through the file its stream shares. A clock is due as the
//! profile has it: at once on the hermetic profile's frozen clocks, and in
//! host time on the permissive profile, never past the invocation's
//! deadline. What only preview1 has stays here: which descriptor answers
//! what.

use std::time::{Duration, Instant};

use kobako_runtime::vfs::PollMask;
use wiggle::GuestPtr;

use super::errno::{Answer, Errno};
use super::fd::get_file;
use super::memory::GuestMemory;
use super::types::{self, Clockid, Eventrwflags, Eventtype, Subclockflags, SubscriptionU};
use crate::invocation::Invocation;
use crate::preview2::io::SharedFile;
use crate::preview2::Pollable;

/// One subscription as the guest wrote it, and the error its event reports.
struct Subscription {
    userdata: u64,
    kind: Kind,
    error: Errno,
}

impl Subscription {
    /// The pollable preview2 waits on for this subscription, a clock due
    /// `start` plus what it has left.
    fn to_pollable(&self, start: Instant) -> Pollable {
        match self.kind {
            Kind::Clock(timeout) => Pollable::Clock {
                at: start + Duration::from_nanos(timeout),
            },
            Kind::FdRead(None) | Kind::FdWrite(None) => Pollable::Ready,
            Kind::FdRead(Some(ref file)) => Pollable::File(file.clone(), PollMask::IN),
            Kind::FdWrite(Some(ref file)) => Pollable::File(file.clone(), PollMask::OUT),
        }
    }
}

enum Kind {
    /// A clock, as the nanoseconds left before it fires.
    Clock(u64),
    /// A descriptor to read, and the file to wait on where it is not ready
    /// yet.
    FdRead(Option<SharedFile>),
    /// A descriptor to write, and the file to wait on where it is not ready
    /// yet.
    FdWrite(Option<SharedFile>),
}

pub(crate) fn poll_oneoff(
    invocation: &Invocation,
    mem: &mut GuestMemory<'_, '_>,
    subs: GuestPtr<types::Subscription>,
    events: GuestPtr<types::Event>,
    count: u32,
) -> Answer<types::Size> {
    if count == 0 {
        return Err(Errno::Inval.into());
    }
    mem.consume_array::<types::Subscription>(count)?;
    mem.consume_array::<types::Event>(count)?;
    let subscriptions = subs
        .as_array(count)
        .iter()
        .map(|sub| read_subscription(invocation, mem, sub?))
        .collect::<Answer<Vec<_>>>()?;

    let start = Instant::now();
    let pollables = subscriptions
        .iter()
        .map(|sub| sub.to_pollable(start))
        .collect();
    let ready = invocation
        .poll_ready(pollables)
        .map_err(types::Error::trap)?;

    for (written, index) in ready.iter().enumerate() {
        let sub = &subscriptions[*index as usize];
        let nbytes = match sub.kind {
            Kind::Clock(_) => 0,
            Kind::FdRead(_) | Kind::FdWrite(_) => u64::from(sub.error == Errno::Success),
        };
        mem.write(events.add(written.try_into()?)?, to_event(sub, nbytes))?;
    }
    Ok(ready.len().try_into()?)
}

fn read_subscription(
    invocation: &Invocation,
    mem: &GuestMemory<'_, '_>,
    sub: GuestPtr<types::Subscription>,
) -> Answer<Subscription> {
    let sub = mem.read(sub)?;
    let (readwrite, event, kind): (_, _, fn(Option<SharedFile>) -> Kind) = match sub.u {
        SubscriptionU::Clock(clock) => {
            return Ok(Subscription {
                userdata: sub.userdata,
                kind: read_clock(invocation, &clock)?,
                error: Errno::Success,
            })
        }
        SubscriptionU::FdRead(readwrite) => (readwrite, PollMask::IN, Kind::FdRead),
        SubscriptionU::FdWrite(readwrite) => (readwrite, PollMask::OUT, Kind::FdWrite),
    };
    let (error, wait) = poll_descriptor(invocation, readwrite.file_descriptor.into(), event)?;
    Ok(Subscription {
        userdata: sub.userdata,
        kind: kind(wait),
        error,
    })
}

/// The error a subscription's event reports for what its descriptor would
/// find ready, and the file to wait on where it is not ready yet. A number
/// no descriptor holds, or one standing only for its path, is reported in
/// its event, as Linux's `do_pollfd` marks it `POLLNVAL` when `fdget`
/// refuses it and the wait goes on. A standard stream's pipe end opened for
/// `event` is waited on, as the Host App feeds or drains it; one opened only
/// the other way never finds `event`, so that is `BADF` rather than a wait
/// no event ends.
fn poll_descriptor(
    invocation: &Invocation,
    fd: u32,
    event: PollMask,
) -> Answer<(Errno, Option<SharedFile>)> {
    let wasi = invocation.wasi();
    let Ok(file) = get_file(wasi, fd) else {
        return Ok((Errno::Badf, None));
    };
    if file.poll(None).contains(event) {
        return Ok((Errno::Success, None));
    }
    let opened_for = match event.contains(PollMask::IN) {
        true => file.is_readable(),
        false => file.is_writable(),
    };
    match wasi.stream_file(fd) {
        Some(stream_file) if opened_for => Ok((Errno::Success, Some(stream_file))),
        _ => Err(Errno::Badf.into()),
    }
}

/// A clock, read against the guest's own clocks. Only the realtime and
/// monotonic clocks can be waited on, alone or among other
/// subscriptions, as in wasmtime-wasi.
fn read_clock(invocation: &Invocation, clock: &types::SubscriptionClock) -> Answer<Kind> {
    let absolute = clock
        .flags
        .contains(Subclockflags::SUBSCRIPTION_CLOCK_ABSTIME);
    let clocks = invocation.wasi().clocks();
    let now = match (clock.id, absolute) {
        (Clockid::Realtime | Clockid::Monotonic, false) => 0,
        (Clockid::Monotonic, true) => clocks.monotonic_now(),
        (Clockid::Realtime, true) => clocks.wall_now(),
        _ => return Err(Errno::Inval.into()),
    };
    Ok(Kind::Clock(clock.timeout.saturating_sub(now)))
}

fn to_event(sub: &Subscription, nbytes: u64) -> types::Event {
    types::Event {
        userdata: sub.userdata,
        error: sub.error,
        type_: match sub.kind {
            Kind::Clock(_) => Eventtype::Clock,
            Kind::FdRead(_) => Eventtype::FdRead,
            Kind::FdWrite(_) => Eventtype::FdWrite,
        },
        fd_readwrite: types::EventFdReadwrite {
            nbytes,
            flags: Eventrwflags::empty(),
        },
    }
}

#[cfg(test)]
mod tests {
    //! Witness that a guest's clock wait passes on its profile's clocks:
    //! at once on the frozen ones, and on the live ones no further than
    //! the deadline.
    use std::time::{Duration, Instant};

    use wasmtime::{Module, Store};

    use crate::cache::load_engine;
    use crate::config::Config;
    use crate::imports;
    use crate::invocation::Invocation;
    use crate::run_task;
    use crate::trap::{to_trap, NO_TIMEOUT_EPOCH_DELTA};
    use crate::wasi::Wasi;
    use kobako_runtime::error::Trap;
    use kobako_runtime::profile::Profile;
    use kobako_runtime::sched::{FatalSignal, Task};

    /// One clock subscription at 0, its event written at 64 and the event
    /// count at 96: a relative monotonic one of ten seconds, or an absolute
    /// realtime one a fifth of a second past the realtime clock it reads.
    const WAIT_WAT: &str = r#"
        (module
          (import "wasi_snapshot_preview1" "poll_oneoff"
            (func $poll (param i32 i32 i32 i32) (result i32)))
          (import "wasi_snapshot_preview1" "clock_time_get"
            (func $clock (param i32 i64 i32) (result i32)))
          (memory (export "memory") 1)
          (func (export "wait_ten_seconds") (result i32)
            (i32.store8 (i32.const 8) (i32.const 0))
            (i32.store (i32.const 16) (i32.const 1))
            (i64.store (i32.const 24) (i64.const 10000000000))
            (call $poll (i32.const 0) (i32.const 64) (i32.const 1) (i32.const 96)))
          (func (export "wait_the_largest_duration") (result i32)
            (i32.store8 (i32.const 8) (i32.const 0))
            (i32.store (i32.const 16) (i32.const 1))
            (i64.store (i32.const 24) (i64.const -1))
            (call $poll (i32.const 0) (i32.const 64) (i32.const 1) (i32.const 96)))
          (func (export "wait_until_a_fifth_past_now") (result i32)
            (drop (call $clock (i32.const 0) (i64.const 1) (i32.const 128)))
            (i32.store8 (i32.const 8) (i32.const 0))
            (i32.store (i32.const 16) (i32.const 0))
            (i64.store (i32.const 24)
              (i64.add (i64.load (i32.const 128)) (i64.const 200000000)))
            (i32.store16 (i32.const 40) (i32.const 1))
            (call $poll (i32.const 0) (i32.const 64) (i32.const 1) (i32.const 96)))
          (func (export "poll_count") (param $count i32) (result i32)
            (call $poll (i32.const 0) (i32.const 0) (local.get $count) (i32.const 96)))
          (func (export "events_of_two_clocks") (result i32)
            (i32.store8 (i32.const 8) (i32.const 0))
            (i32.store (i32.const 16) (i32.const 1))
            (i64.store (i32.const 24) (i64.const 1000000000))
            (i32.store8 (i32.const 56) (i32.const 0))
            (i32.store (i32.const 64) (i32.const 1))
            (i64.store (i32.const 72) (i64.const 2000000000))
            (drop (call $poll (i32.const 0) (i32.const 160) (i32.const 2) (i32.const 240)))
            (i32.load (i32.const 240))))
    "#;

    /// Run the ten-second wait at `profile` under `deadline`, handing the
    /// running thread's Task to `interrupted` first, answering how it ended
    /// and how long the host spent on it.
    fn wait_ten_seconds(
        profile: Profile,
        deadline: Option<Duration>,
        interrupted: Option<fn(Task)>,
    ) -> (wasmtime::Result<i32>, Duration) {
        call_wait("wait_ten_seconds", profile, deadline, interrupted)
    }

    /// Run the wait `export` as `wait_ten_seconds` runs its own.
    fn call_wait(
        export: &str,
        profile: Profile,
        deadline: Option<Duration>,
        interrupted: Option<fn(Task)>,
    ) -> (wasmtime::Result<i32>, Duration) {
        let engine = load_engine().expect("shared engine must be constructible");
        let config = Config::for_profile(profile);
        let wasi = Wasi::for_invocation(&config, &[], None).expect("WASI context must build");
        let mut store = Store::new(engine, Invocation::new(wasi));
        store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
        let linker = imports::linker().expect("host imports must link");
        let module = Module::new(engine, WAIT_WAT).expect("wait module must compile");
        let instance = linker
            .instantiate(&mut store, &module)
            .expect("wait module must instantiate");
        let wait = instance
            .get_typed_func::<(), i32>(&mut store, export)
            .expect("wait export must resolve");
        let started = Instant::now();
        let deadline = deadline.map(|left| started + left);
        let ended = run_task(deadline, || {
            if let Some(interrupted) = interrupted {
                interrupted(Task::current());
            }
            wait.call(&mut store, ())
        });
        (ended, started.elapsed())
    }

    // @behavior RT-337
    #[test]
    fn an_interrupted_wait_ends_its_run_at_once() {
        let (ended, _) = wait_ten_seconds(
            Profile::Permissive,
            Some(Duration::from_secs(20)),
            Some(|task: Task| {
                let waits = crate::waits::count_waits();
                std::thread::spawn(move || {
                    crate::waits::wait_until("the clock wait going to sleep", || {
                        waits.load(std::sync::atomic::Ordering::SeqCst) == 1
                    });
                    task.interrupt();
                });
            }),
        );
        assert!(
            ended
                .as_ref()
                .err()
                .is_some_and(|trap| crate::trap::signal_of(trap) == Some(FatalSignal::Interrupt)),
            "a ten-second clock wait through a permissive guest's poll_oneoff, its thread \
             interrupted as it sleeps, must end the run as interrupted, not wait out the clock; \
             got {:?}",
            ended.map_err(|trap| trap.to_string())
        );
    }

    /// Poll `count` subscriptions at 0 in a fresh instance whose one page
    /// holds few of them, answering the errno or the trap.
    fn poll_count(count: i32) -> wasmtime::Result<i32> {
        let engine = load_engine().expect("shared engine must be constructible");
        let config = Config::for_profile(Profile::Hermetic);
        let wasi = Wasi::for_invocation(&config, &[], None).expect("WASI context must build");
        let mut store = Store::new(engine, Invocation::new(wasi));
        store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
        let linker = imports::linker().expect("host imports must link");
        let module = Module::new(engine, WAIT_WAT).expect("wait module must compile");
        let instance = linker
            .instantiate(&mut store, &module)
            .expect("wait module must instantiate");
        instance
            .get_typed_func::<i32, i32>(&mut store, "poll_count")
            .expect("poll export must resolve")
            .call(&mut store, count)
    }

    // The memory holds neither array, so a count the fuel admits fails only
    // once the host reads past the page, and one past it before.
    // @behavior RT-399
    #[test]
    fn a_poll_spends_its_fuel_as_the_host_holds_each_subscription() {
        // 128 MiB of fuel over the 32-byte subscription and 32-byte event
        // the host holds for each.
        let admitted = 2_097_152;
        let within = poll_count(admitted).ok();
        let past = poll_count(admitted + 1).ok();
        assert!(
            within != Some(ERRNO_NOMEM) && past == Some(ERRNO_NOMEM),
            "poll_oneoff must spend its hostcall fuel by the host's size of each subscription \
             and event, as wasmtime-wasi does, answering NOMEM only past 2097152 of them, got \
             {within:?} and {past:?}"
        );
    }

    const ERRNO_NOMEM: i32 = 48;

    // @behavior RT-382
    #[test]
    fn a_wait_on_the_largest_duration_lasts_until_the_deadline() {
        let (ended, spent) = call_wait(
            "wait_the_largest_duration",
            Profile::Permissive,
            Some(Duration::from_millis(100)),
            None,
        );
        assert!(
            ended.is_err() && spent >= Duration::from_millis(100),
            "a poll_oneoff on a clock of the largest duration through a permissive guest must \
             wait until the deadline ends it; got {:?} after {spent:?}",
            ended.map_err(|trap| trap.to_string())
        );
    }

    // @behavior RT-073
    #[test]
    fn a_hermetic_wait_ends_without_the_host_waiting() {
        let waits = crate::waits::count_waits();
        let (ended, _) = wait_ten_seconds(Profile::Hermetic, None, None);
        assert_eq!(
            ended.ok(),
            Some(0),
            "a ten-second clock wait through a hermetic guest's poll_oneoff must succeed"
        );
        assert_eq!(
            waits.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "a ten-second clock wait through a hermetic guest's poll_oneoff must return without \
             the host waiting"
        );
    }

    /// What a lone relative wait of no time on clock `id` answers.
    fn wait_alone_on(id: i32) -> i32 {
        const WAIT_ON_WAT: &str = r#"
            (module
              (import "wasi_snapshot_preview1" "poll_oneoff"
                (func $poll (param i32 i32 i32 i32) (result i32)))
              (memory (export "memory") 1)
              (func (export "wait_on") (param $id i32) (result i32)
                (i32.store (i32.const 16) (local.get $id))
                (call $poll (i32.const 0) (i32.const 64) (i32.const 1) (i32.const 96))))
        "#;
        let engine = load_engine().expect("shared engine must be constructible");
        let config = Config::for_profile(Profile::Hermetic);
        let wasi = Wasi::for_invocation(&config, &[], None).expect("WASI context must build");
        let mut store = Store::new(engine, Invocation::new(wasi));
        store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
        let linker = imports::linker().expect("host imports must link");
        let module = Module::new(engine, WAIT_ON_WAT).expect("wait module must compile");
        linker
            .instantiate(&mut store, &module)
            .expect("wait module must instantiate")
            .get_typed_func::<i32, i32>(&mut store, "wait_on")
            .expect("wait export must resolve")
            .call(&mut store, id)
            .expect("the wait must not trap")
    }

    // @behavior RT-131
    #[test]
    fn a_lone_wait_on_a_cpu_time_clock_is_invalid() {
        assert_eq!(
            [0, 1, 2, 3].map(wait_alone_on),
            [0, 0, ERRNO_INVAL, ERRNO_INVAL],
            "a lone relative wait through poll_oneoff on the process or thread CPU-time clock \
             must answer EINVAL as wasmtime-wasi does, while the realtime and monotonic clocks wait"
        );
    }

    const ERRNO_INVAL: i32 = 28;

    /// What a lone wait on standard output answers for event `tag`, 1 to read
    /// and 2 to write.
    fn wait_on_stdout(tag: i32) -> i32 {
        const WAIT_ON_FD_WAT: &str = r#"
            (module
              (import "wasi_snapshot_preview1" "poll_oneoff"
                (func $poll (param i32 i32 i32 i32) (result i32)))
              (memory (export "memory") 1)
              (func (export "wait_on") (param $tag i32) (result i32)
                (i32.store8 (i32.const 8) (local.get $tag))
                (i32.store (i32.const 16) (i32.const 1))
                (call $poll (i32.const 0) (i32.const 64) (i32.const 1) (i32.const 96))))
        "#;
        let engine = load_engine().expect("shared engine must be constructible");
        let config = Config::for_profile(Profile::Hermetic);
        let wasi = Wasi::for_invocation(&config, &[], None).expect("WASI context must build");
        let mut store = Store::new(engine, Invocation::new(wasi));
        store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
        let linker = imports::linker().expect("host imports must link");
        let module = Module::new(engine, WAIT_ON_FD_WAT).expect("wait module must compile");
        linker
            .instantiate(&mut store, &module)
            .expect("wait module must instantiate")
            .get_typed_func::<i32, i32>(&mut store, "wait_on")
            .expect("wait export must resolve")
            .call(&mut store, tag)
            .expect("the wait must not trap")
    }

    const ERRNO_BADF: i32 = 8;

    // Nothing ever makes standard output ready to read, so without the refusal
    // the wait would only end with the invocation.
    // @behavior RT-285
    #[test]
    fn a_wait_on_what_a_descriptor_never_does_answers_ebadf() {
        assert_eq!(
            [1, 2].map(wait_on_stdout),
            [ERRNO_BADF, 0],
            "poll_oneoff on standard output must answer EBADF waiting to read and be ready to \
             write"
        );
    }

    // @behavior RT-371
    #[test]
    fn a_hermetic_wait_on_two_clocks_fires_both_at_once() {
        let waits = crate::waits::count_waits();
        let (ended, _) = call_wait(
            "events_of_two_clocks",
            Profile::Hermetic,
            Some(Duration::from_secs(20)),
            None,
        );
        let waited = waits.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            matches!(ended, Ok(2)) && waited == 0,
            "a hermetic poll_oneoff on a one- and a two-second clock must report both events \
             without the host waiting, not {ended:?} after {waited} waits"
        );
    }

    // @behavior RT-370
    #[test]
    fn a_wait_until_a_wall_time_reads_the_clock_the_guest_reads() {
        let (ended, spent) = call_wait(
            "wait_until_a_fifth_past_now",
            Profile::Permissive,
            Some(Duration::from_secs(5)),
            None,
        );
        assert!(
            matches!(ended, Ok(0)) && spent >= Duration::from_millis(150),
            "an absolute realtime wait a fifth of a second past clock_time_get's realtime must \
             end about then, not as {ended:?} after {spent:?}"
        );
    }

    // @behavior RT-074
    #[test]
    fn a_permissive_wait_ends_at_the_deadline_as_a_timeout() {
        let (ended, spent) =
            wait_ten_seconds(Profile::Permissive, Some(Duration::from_millis(50)), None);
        let trap = ended.expect_err("a wait past the deadline must not return to the guest");
        assert!(
            matches!(to_trap(&trap), Trap::Timeout(_)),
            "a clock wait past the deadline through a permissive guest's poll_oneoff must end \
             as a timeout"
        );
        assert!(
            spent >= Duration::from_millis(50) && spent < Duration::from_secs(5),
            "a clock wait past the deadline through a permissive guest's poll_oneoff must end \
             at the deadline, not after {spent:?}"
        );
    }
}
