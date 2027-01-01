//! The Ruby handle of the contract `Runtime` a Sandbox runs each
//! invocation on.
//!
//! The Ruby-visible classes are
//!
//!   Kobako::Runtime  — holds one contract `Runtime`
//!   Kobako::Snapshot — one invocation's completion + captures + usage
//!
//! `Kobako::Runtime` is constructed via `Kobako::Runtime.from_path(path,
//! **options)`, the options keyed by the `Kobako::SandboxOptions` members. Every
//! invocation (`#eval`, `#run`, `#main`) takes that run's dispatch handler as a call
//! argument, instantiates a fresh instance, and returns a `Snapshot` — the
//! whole per-invocation result — so the Runtime holds no per-invocation
//! state and one Runtime is safe to drive concurrently. The run mechanics —
//! engine/module caches, caps, trap classification — live in the Wasm
//! Driver `from_path` builds, behind the `kobako_runtime` contract; no wasm
//! engine type reaches this crate or the Host App.
//!
//! Each module holds one responsibility and opens with its own doc.

mod bridge;
mod snapshot;
mod trace;

use magnus::{
    Error as MagnusError, RArray, RClass, RHash, RModule, RString, Ruby, StaticSymbol, Symbol,
    TypedData, Value, error::ErrorType, function, method, prelude::*,
    typed_data::DataTypeFunctions, value::Opaque,
};

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use kobako_runtime::dispatch::{DispatchHandler, Exception};
use kobako_runtime::error::Trap;
use kobako_runtime::limits::{Cap, Limits};
use kobako_runtime::profile::Profile;
use kobako_runtime::runtime::{ChildPipes, Entry, Runtime as ContractRuntime};
use kobako_runtime::snapshot::{Completion, Snapshot as RuntimeSnapshot, completion_exit_of};
use kobako_runtime::trace::{
    ABORTED, EXCEPTION, Key, ROOT_SPAN, Recorder, TraceBuffer, Value as TraceValue,
};
use kobako_transport::envelope::{Bindings, Flag, Preamble, Snippet, Snippets};
use kobako_wasmtime::{Config, Driver};

use crate::{
    append_to, caller, egress, errors, filesystem, gvl, handoff, name_of, network, run,
    symbol_name_of, to_bytes, value_by_name, waiting_runs::WaitingRuns,
};
use snapshot::Snapshot;
use trace::Trace;

/// A run's `Snapshot`, its trace when it was sampled, and the host exception
/// behind a trap one caused.
type RunOutput = (Snapshot, Option<Trace>, Option<magnus::Exception>);

/// What the root `sandbox:invocation` exit says ended the run: the Host App's
/// exception or `throw` held from a callback, the trap, or the guest's own
/// failure or exit, by its class and message as each was raised; nothing for
/// a run that answered. An interrupt landing as Ruby is asked for either goes
/// to `on_interrupt`, as the run it would be pending in has ended.
fn root_exit_of(
    ruby: &Ruby,
    snapshot: &RuntimeSnapshot,
    verb: &str,
    pending_error: Option<&run::PendingError>,
    on_interrupt: &mut dyn FnMut(MagnusError),
) -> Vec<(Key, TraceValue)> {
    let exception = |failure: Exception| vec![(EXCEPTION, TraceValue::from(&failure))];
    if let Some(pending_error) = pending_error {
        if let ErrorType::Jump(tag) = pending_error.error().error_type() {
            return vec![(ABORTED, TraceValue::text(tag.to_string().to_lowercase()))];
        }
        return read_exception(ruby, pending_error.error(), on_interrupt)
            .map(exception)
            .unwrap_or_default();
    }
    match &snapshot.completion {
        Completion::Trap(trap) => exception(Exception::new(
            class_name_of(
                ruby,
                errors::trap_class(ruby, trap).as_r_class(),
                on_interrupt,
            ),
            trap.to_string(),
        )),
        completion => completion_exit_of(completion, verb).unwrap_or_default(),
    }
}

/// `error` as the run's trace names an exception, by its class and
/// message; `None` for what is no exception, as a `throw`. The message reads
/// empty where Ruby cannot answer it, and an interrupt landing meanwhile is
/// left pending.
pub(crate) fn exception_of(ruby: &Ruby, error: &MagnusError) -> Option<Exception> {
    read_exception(ruby, error, &mut run::set_pending)
}

/// What `exception_of` answers, an interrupt landing meanwhile handed to
/// `on_interrupt`.
fn read_exception(
    ruby: &Ruby,
    error: &MagnusError,
    on_interrupt: &mut dyn FnMut(MagnusError),
) -> Option<Exception> {
    match error.error_type() {
        ErrorType::Jump(_) => None,
        ErrorType::Error(class, message) => Some(Exception::new(
            class_name_of(ruby, class.as_r_class(), on_interrupt),
            message.to_string(),
        )),
        ErrorType::Exception(exception) => {
            let class = class_name_of(ruby, exception.class(), on_interrupt);
            let message = || {
                exception
                    .funcall::<_, _, RString>("message", ())
                    .and_then(|message| to_utf8(ruby, message))
            };
            Some(Exception::new(
                class,
                run::ok_unless_interrupted(ruby, message, on_interrupt).unwrap_or_default(),
            ))
        }
    }
}

/// `text` in UTF-8, as the run's trace carries text: Ruby core builds
/// some messages as ASCII-8BIT, as the arity `ArgumentError`, so a byte
/// UTF-8 cannot spell is replaced rather than the message lost.
fn to_utf8(ruby: &Ruby, text: RString) -> Result<String, MagnusError> {
    text.funcall::<_, _, String>(
        "encode",
        (
            ruby.utf8_encoding(),
            magnus::kwargs!("invalid" => ruby.sym_new("replace"), "undef" => ruby.sym_new("replace")),
        ),
    )
}

/// The name of `class`, or of the nearest class above it that has one: Ruby
/// names a class no constant reaches by its address, which differs every time.
fn class_name_of(
    ruby: &Ruby,
    mut class: RClass,
    on_interrupt: &mut dyn FnMut(MagnusError),
) -> String {
    loop {
        let name = || class.funcall::<_, _, Option<String>>("name", ());
        let name = run::ok_unless_interrupted(ruby, name, on_interrupt).flatten();
        if let Some(name) = name.filter(|name| !name.starts_with("#<")) {
            return name;
        }
        let Ok(superclass) = class.superclass() else {
            return String::new();
        };
        class = superclass;
    }
}

/// `kind` arrives as a Symbol so the registry never names the wire's
/// discriminant; an unknown kind raises rather than defaulting.
fn to_snippets(ruby: &Ruby, entries: RArray) -> Result<Snippets, MagnusError> {
    let mut snippets = Snippets {
        entries: Vec::with_capacity(entries.len()),
    };
    for entry in entries {
        let entry = RArray::try_convert(entry)?;
        let kind: Symbol = entry.entry(0)?;
        snippets.entries.push(match kind.name()?.as_ref() {
            "source" => Snippet::Source {
                name: entry.entry(1)?,
                body: entry.entry(2)?,
            },
            "bytecode" => Snippet::Bytecode {
                body: to_bytes(entry.entry(2)?),
            },
            other => {
                return Err(MagnusError::new(
                    ruby.exception_arg_error(),
                    format!("snippet kind must be :source or :bytecode, got :{other}"),
                ));
            }
        });
    }
    Ok(snippets)
}

/// One owner for the Preamble every guest entry reads, so an invocation
/// and a compile cannot drift in what they send. A seal and a compile both
/// take its paths, snippets, and flags.
fn to_preamble(ruby: &Ruby, parts: RArray) -> Result<Preamble, MagnusError> {
    let paths: RArray = parts.entry(0)?;
    let flags: RArray = parts.entry(2)?;
    let mut preamble = Preamble::default();
    preamble.bindings = Bindings {
        paths: paths.to_vec()?,
    };
    preamble.snippets = to_snippets(ruby, parts.entry(1)?)?;
    preamble.flags = flags
        .to_vec::<(String, String, bool)>()?
        .into_iter()
        .map(|(name, value, critical)| Flag {
            name,
            value,
            critical,
        })
        .collect();
    Ok(preamble)
}

/// The Preamble a Sandbox sealed when its registration closed, held here so
/// every invocation sends the same bytes rather than reading the parts out
/// of Ruby and encoding them again.
#[derive(TypedData)]
#[magnus(class = "Kobako::Runtime::SealedPreamble", free_immediately, size)]
struct SealedPreamble(kobako_runtime::runtime::SealedPreamble);

impl DataTypeFunctions for SealedPreamble {}

impl SealedPreamble {
    /// `parts` are the Preamble's paths, snippets, and flags.
    fn new(ruby: &Ruby, parts: RArray) -> Result<Self, MagnusError> {
        let preamble = to_preamble(ruby, parts)?;
        Ok(SealedPreamble(
            kobako_runtime::runtime::SealedPreamble::new(&preamble),
        ))
    }
}

// ---------------------------------------------------------------------------
// Ruby init
// ---------------------------------------------------------------------------

pub(crate) fn register(ruby: &Ruby, kobako: RModule) -> Result<(), MagnusError> {
    let runtime = crate::define_wrapped::<Runtime>(ruby, kobako, "Runtime")?;
    runtime.define_singleton_method("from_path", function!(Runtime::from_path, 2))?;
    let sealed_preamble = crate::define_wrapped_subclass::<SealedPreamble>(
        ruby,
        runtime,
        "SealedPreamble",
        ruby.class_object(),
    )?;
    sealed_preamble.define_singleton_method("new", function!(SealedPreamble::new, 1))?;
    crate::define_wrapped_subclass::<RunTrace>(ruby, runtime, "RunTrace", ruby.class_object())?;
    let child_pipes = crate::define_wrapped_subclass::<HeldPipes>(
        ruby,
        runtime,
        "ChildPipes",
        ruby.class_object(),
    )?;
    child_pipes.define_singleton_method("take", function!(HeldPipes::take, 1))?;
    child_pipes.define_method("close", method!(HeldPipes::close, 0))?;
    runtime.const_set("DEFAULT_OPTIONS", Runtime::default_options(ruby)?)?;
    runtime.define_singleton_method("normalize_caps", function!(normalize_caps, 1))?;
    runtime.define_singleton_method("max_guest_threads", function!(max_guest_threads, 0))?;
    runtime.define_singleton_method("max_guest_threads=", function!(set_max_guest_threads, 1))?;
    runtime.define_method("eval", method!(Runtime::eval, 5))?;
    runtime.define_method("run", method!(Runtime::run, 6))?;
    runtime.define_method("main", method!(Runtime::main, 6))?;
    runtime.define_method("profile", method!(Runtime::profile, 0))?;
    runtime.define_method("compile", method!(Runtime::compile, 1))?;
    runtime.define_method("stat", method!(Runtime::stat, 0))?;
    // The guest re-enters for a block yield through a frame-scoped
    // `Kobako::GuestYielder` the dispatcher hands the Proc, not a method on
    // Runtime.
    bridge::register(kobako)?;

    // Snapshot — the per-invocation result object each entry point returns.
    snapshot::register(ruby, kobako)?;
    trace::register(ruby, kobako)?;

    Ok(())
}

/// Each cap in `caps`, read as `to_limits` reads it and keyed as
/// `Kobako::SandboxOptions` names it.
fn normalize_caps(caps: RHash) -> Result<RHash, MagnusError> {
    let ruby = Ruby::get().expect("Ruby thread");
    caps_of(&ruby, &to_limits(&ruby, caps)?)
}

/// The most guest threads of this process that carry a run at once.
fn max_guest_threads() -> usize {
    handoff::GuestThread::max()
}

/// Set the most guest threads of this process that carry a run at once. One
/// run and a run nested in its callback each stand on one, so fewer than two
/// is refused as an argument error.
fn set_max_guest_threads(max: usize) -> Result<usize, MagnusError> {
    if max < handoff::MIN_GUEST_THREADS {
        let ruby = Ruby::get().expect("Ruby thread");
        return Err(MagnusError::new(
            ruby.exception_arg_error(),
            format!(
                "max_guest_threads must be at least {}, got {max}",
                handoff::MIN_GUEST_THREADS
            ),
        ));
    }
    handoff::GuestThread::set_max(max);
    Ok(max)
}

/// The caps in `caps`, keyed as `Kobako::SandboxOptions` names them, each read
/// as its kind: a deadline as seconds, a positive finite Numeric, and every
/// other cap as a positive Integer, `nil` asking for none. One outside its
/// kind is refused as an argument error, and a zero by the runtime's own
/// check, which the Rust SDK asks too.
fn to_limits(ruby: &Ruby, caps: RHash) -> Result<Limits, MagnusError> {
    let mut limits = Limits::default();
    for (name, cap) in limits.caps_mut() {
        let value = caps.fetch(ruby.sym_new(name))?;
        match cap {
            Cap::Deadline(deadline) => *deadline = to_deadline(ruby, name, value)?,
            Cap::Count(count) => *count = to_count(ruby, name, value)?,
        }
    }
    limits
        .check()
        .map_err(|zero| MagnusError::new(ruby.exception_arg_error(), zero.to_string()))?;
    Ok(limits)
}

/// Each cap `limits` holds, keyed as `Kobako::SandboxOptions` names it, a
/// deadline in seconds.
fn caps_of(ruby: &Ruby, limits: &Limits) -> Result<RHash, MagnusError> {
    let caps = ruby.hash_new();
    let mut limits = *limits;
    for (name, cap) in limits.caps_mut() {
        let key = ruby.sym_new(name);
        match cap {
            Cap::Deadline(deadline) => caps.aset(key, deadline.map(|d| d.as_secs_f64()))?,
            Cap::Count(count) => caps.aset(key, *count)?,
        }
    }
    Ok(caps)
}

/// The deadline `value` names in seconds for `name`, none for `nil`. A
/// deadline that never arrives, is past what a `Duration` counts, or is not a
/// number, is refused: the way to ask for none is `nil`.
fn to_deadline(ruby: &Ruby, name: &str, value: Value) -> Result<Option<Duration>, MagnusError> {
    if value.is_nil() {
        return Ok(None);
    }
    if !value.is_kind_of(ruby.class_numeric()) {
        return Err(MagnusError::new(
            ruby.exception_type_error(),
            format!(
                "{name} must be Numeric or nil, got {}",
                value.class().inspect()
            ),
        ));
    }
    let seconds: f64 = value.funcall("to_f", ())?;
    let refusal = if seconds > 0.0 && seconds.is_finite() {
        ruby.exception_range_error()
    } else {
        ruby.exception_arg_error()
    };
    match Duration::try_from_secs_f64(seconds) {
        Ok(deadline) if seconds.is_finite() => Ok(Some(deadline)),
        _ => Err(MagnusError::new(
            refusal,
            format!(
                "{name} must be > 0 and at most {} seconds (got {})",
                Duration::MAX.as_secs(),
                value.inspect()
            ),
        )),
    }
}

/// The count `value` names for the cap `name`, none for `nil`; anything but
/// an Integer a `usize` holds is refused.
fn to_count(ruby: &Ruby, name: &str, value: Value) -> Result<Option<usize>, MagnusError> {
    if value.is_nil() {
        return Ok(None);
    }
    let Some(integer) = magnus::Integer::from_value(value) else {
        return Err(MagnusError::new(
            ruby.exception_type_error(),
            format!(
                "{name} must be an Integer or nil, got {}",
                value.class().inspect()
            ),
        ));
    };
    let refusal = if value.funcall::<_, _, bool>("negative?", ())? {
        ruby.exception_arg_error()
    } else {
        ruby.exception_range_error()
    };
    match integer.to_usize().ok() {
        Some(count) => Ok(Some(count)),
        None => Err(MagnusError::new(
            refusal,
            format!(
                "{name} must be a positive Integer or nil, got {}",
                value.inspect()
            ),
        )),
    }
}

/// What a sampled run records, on its caller's stack while the run lasts, so
/// the collector frees it with a `Fiber` left suspended in the run and never
/// resumed.
#[magnus::wrap(class = "Kobako::Runtime::RunTrace", free_immediately, size)]
struct RunTrace(Arc<TraceBuffer>);

/// The guest's ends of a process's host pipes, one for each standard stream
/// piped, held from before `Sandbox#open` returns until its run takes them. A
/// forked child holds none, as `Open3` closes a child's ends before it returns.
#[derive(TypedData)]
#[magnus(class = "Kobako::Runtime::ChildPipes", free_immediately, size)]
struct HeldPipes(Mutex<[Option<pipe_end::HeldEnd>; 3]>);

impl DataTypeFunctions for HeldPipes {}

impl HeldPipes {
    /// Take the ends `ios` holds, an IO or `nil` for each standard stream,
    /// closing each IO.
    fn take(ruby: &Ruby, ios: RArray) -> Result<Self, MagnusError> {
        let mut ends = [None, None, None];
        for (index, end) in (0..).zip(&mut ends) {
            let Some(io) = ios.entry::<Option<Value>>(index)? else {
                continue;
            };
            let dup =
                pipe_end::dup(io.funcall("fileno", ())?).map_err(|err| dup_refusal(ruby, &err))?;
            *end = Some(pipe_end::hold(dup));
            let _: Value = io.funcall("close", ())?;
        }
        Ok(Self(Mutex::new(ends)))
    }

    /// Hand the ends over to the run, none on a second call.
    fn to_child_pipes(&self) -> ChildPipes {
        let ends = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        let [stdin, stdout, stderr] = ends.map(|end| end.and_then(pipe_end::release));
        ChildPipes {
            stdin: stdin.map(std::io::PipeReader::from),
            stdout: stdout.map(std::io::PipeWriter::from),
            stderr: stderr.map(std::io::PipeWriter::from),
        }
    }

    /// Close the ends no run took.
    fn close(&self) {
        drop(self.to_child_pipes());
    }
}

/// Why the host refused to copy a pipe end: the `SystemCallError` its errno
/// names, as `IO#dup` raises, or an `IOError` for a refusal carrying none.
fn dup_refusal(ruby: &Ruby, err: &std::io::Error) -> MagnusError {
    pipe_end::errno(err)
        .and_then(|code| {
            ruby.exception_system_call_error()
                .new_instance(("dup", code))
                .ok()
        })
        .map(MagnusError::from)
        .unwrap_or_else(|| MagnusError::new(ruby.exception_io_error(), err.to_string()))
}

/// A pipe end as the host names it: a descriptor on Unix, a handle on
/// Windows, where Ruby's descriptors live in its C runtime.
mod pipe_end {
    #[cfg(unix)]
    pub(super) type End = std::os::fd::OwnedFd;
    #[cfg(windows)]
    pub(super) type End = std::os::windows::io::OwnedHandle;

    /// An end held for a run yet to start, which a forked child closes.
    #[cfg(unix)]
    pub(super) type HeldEnd = kobako_runtime::fork::CloseOnFork<End>;
    #[cfg(windows)]
    pub(super) type HeldEnd = End;

    /// Hold `end` for a run yet to start.
    #[cfg(unix)]
    pub(super) fn hold(end: End) -> HeldEnd {
        HeldEnd::new(end)
    }

    /// Hold `end` for a run yet to start. Windows forks no child to close it.
    #[cfg(windows)]
    pub(super) fn hold(end: End) -> HeldEnd {
        end
    }

    /// The end for the run that starts, no fork going on meanwhile, and none
    /// in a forked child.
    #[cfg(unix)]
    pub(super) fn release(end: HeldEnd) -> Option<End> {
        end.into_inner()
    }

    /// The end for the run that starts.
    #[cfg(windows)]
    pub(super) fn release(end: HeldEnd) -> Option<End> {
        Some(end)
    }

    /// A duplicate of the pipe end `fd` names.
    #[cfg(unix)]
    pub(super) fn dup(fd: i32) -> std::io::Result<End> {
        // SAFETY: the caller's IO holds `fd` open across this call.
        unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()
    }

    /// A duplicate of the handle behind Ruby's descriptor `fd`.
    #[cfg(windows)]
    pub(super) fn dup(fd: i32) -> std::io::Result<End> {
        unsafe extern "C" {
            // Ruby's own, declared in `ruby/win32.h`.
            fn rb_w32_get_osfhandle(fd: std::ffi::c_int) -> usize;
        }
        // SAFETY: Ruby answers the handle of a descriptor it holds, or an
        // invalid one.
        let handle = unsafe { rb_w32_get_osfhandle(fd) };
        if handle == usize::MAX {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        // SAFETY: the caller's IO holds the handle open across this call.
        unsafe {
            std::os::windows::io::BorrowedHandle::borrow_raw(
                handle as std::os::windows::io::RawHandle,
            )
        }
        .try_clone_to_owned()
    }

    /// The errno Ruby names `err` by.
    #[cfg(unix)]
    pub(super) fn errno(err: &std::io::Error) -> Option<i32> {
        err.raw_os_error()
    }

    /// The errno Ruby names `err` by, mapped from its Windows error code as
    /// Ruby maps its own.
    #[cfg(windows)]
    pub(super) fn errno(err: &std::io::Error) -> Option<i32> {
        unsafe extern "C" {
            // Ruby's own, declared in `ruby/win32.h`.
            fn rb_w32_map_errno(code: u32) -> std::ffi::c_int;
        }
        // SAFETY: Ruby maps any Windows error code, holding no state.
        err.raw_os_error()
            .map(|code| unsafe { rb_w32_map_errno(code.cast_unsigned()) })
    }
}

#[derive(TypedData)]
#[magnus(class = "Kobako::Runtime", free_immediately, size)]
struct Runtime {
    // The runtime every invocation runs on, held behind the contract so the
    // driver is named only where it is built. The Runtime holds no
    // per-invocation state — each invocation takes its dispatch
    // handler as an argument and returns its whole result as a `Snapshot`
    // — so the contract's `Send + Sync` carries the type with no interior
    // mutability to guard. A run's guest holds it too, as a guest outlives a
    // caller that never came back for it.
    runtime: Arc<dyn ContractRuntime + Send + Sync>,
    // Whether each invocation releases Ruby's GVL while its guest runs
    // (`gvl: :release`) or holds it throughout (`gvl: :hold`). Fixed at
    // construction; a `bool` carries no interior mutability, so the type
    // stays `Send + Sync`.
    release_gvl: bool,
    // Its runs waiting now, as each run counts its own waits.
    waiting_runs: Arc<WaitingRuns>,
}

impl DataTypeFunctions for Runtime {}

impl Runtime {
    /// Each option `from_path` takes, keyed as `Kobako::SandboxOptions` names
    /// it, at the runtime's default, so every frontend applies one set. A
    /// run holds the GVL unless the Host App asks to release it. The defaults
    /// never change in a process, so they are read once, frozen.
    fn default_options(ruby: &Ruby) -> Result<RHash, MagnusError> {
        let options = caps_of(ruby, &Limits::default())?;
        options.aset(
            ruby.sym_new("profile"),
            to_profile_name(ruby, Profile::default()),
        )?;
        options.aset(ruby.sym_new("gvl"), ruby.sym_new("hold"))?;
        options.aset(ruby.sym_new("network"), ruby.qnil())?;
        options.freeze();
        Ok(options)
    }

    /// The only Ruby-facing constructor, so Engine and Module are never
    /// visible to Ruby. Every option is a required keyword, as
    /// `DEFAULT_OPTIONS` holds each.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "magnus converts a Ruby argument to an owned value, having no borrowed str to give"
    )]
    fn from_path(path: String, options: RHash) -> Result<Self, MagnusError> {
        let ruby = Ruby::get().expect("Ruby thread");
        let limits = to_limits(&ruby, options)?;
        let profile: Value = options.fetch(ruby.sym_new("profile"))?;
        let gvl: Value = options.fetch(ruby.sym_new("gvl"))?;
        // A value kobako does not name a profile has no profile to stand
        // for, so it is refused rather than read as a weaker one.
        let Some(profile) =
            symbol_name_of(profile)?.and_then(|name| value_by_name(&PROFILE_NAMES, &name))
        else {
            return Err(MagnusError::new(
                ruby.exception_arg_error(),
                format!(
                    "profile must be :permissive or :hermetic, got {}",
                    profile.inspect()
                ),
            ));
        };
        // A mode kobako does not name is refused as a profile is.
        let release_gvl = match symbol_name_of(gvl)?.as_deref() {
            Some("hold") => false,
            Some("release") => true,
            _ => {
                return Err(MagnusError::new(
                    ruby.exception_arg_error(),
                    format!("gvl must be :hold or :release, got {}", gvl.inspect()),
                ));
            }
        };

        let mut config = Config::default();
        config.limits = limits;
        config.profile = profile;
        // `nil` keeps the host's own network; anything else must be a Mock,
        // standing as both the network stack and the resolver.
        let mock: Value = options.fetch(ruby.sym_new("network"))?;
        if !mock.is_nil() {
            let mock = <&network::MockNet>::try_convert(mock)?.mock().clone();
            config.stack = mock.clone();
            config.resolver = mock;
        }
        let driver = Driver::from_file(Path::new(&path), config)
            .map_err(|e| errors::from_setup(&ruby, e))?;
        Ok(Self {
            runtime: Arc::new(driver),
            release_gvl,
            waiting_runs: Arc::default(),
        })
    }

    // -----------------------------------------------------------------
    // Run-path methods. Each takes the run's dispatch handler as its first
    // argument and returns a `Snapshot` for any completed invocation —
    // success or trap alike. Only a could-not-start fault (a missing export
    // or a fault before the export call) raises directly, as the class
    // `errors::from_invoke` gives its cause, since it yields no `Snapshot`.
    //
    // `recording` is the run's `[sampled, content]`: whether it is recorded,
    // and whether a recorded run keeps its content.
    //
    // `setup` is the invocation's `[preamble, mounts, egresses]`: the
    // `SealedPreamble`, then the Mounts as `filesystem::to_grants` reads them
    // and the egress entries as `egress::to_grants` reads them.
    // -----------------------------------------------------------------

    fn eval(
        &self,
        on_dispatch: Value,
        on_held: Value,
        recording: (bool, bool),
        setup: RArray,
        source: RString,
    ) -> Result<RunOutput, MagnusError> {
        self.invoke(
            on_dispatch,
            on_held,
            recording,
            setup,
            Entry::eval(|message| append_to(source, message)),
            None,
        )
    }

    fn run(
        &self,
        on_dispatch: Value,
        on_held: Value,
        recording: (bool, bool),
        setup: RArray,
        entrypoint: RString,
        payload: RString,
    ) -> Result<RunOutput, MagnusError> {
        let ruby = Ruby::get().expect("Ruby thread");
        let entry = Entry::run(&entrypoint.to_string()?, |message| {
            append_to(payload, message)
        })
        .map_err(|trap| errors::from_trap(&ruby, &trap))?;
        self.invoke(on_dispatch, on_held, recording, setup, entry, None)
    }

    /// Run the guest as a process from `argv`, its standard streams on
    /// `child_pipes`.
    fn main(
        &self,
        on_dispatch: Value,
        on_held: Value,
        recording: (bool, bool),
        setup: RArray,
        argv: Vec<String>,
        child_pipes: &HeldPipes,
    ) -> Result<RunOutput, MagnusError> {
        self.invoke(
            on_dispatch,
            on_held,
            recording,
            setup,
            Entry::Main {
                argv,
                pipes: ChildPipes::default(),
            },
            Some(child_pipes),
        )
    }

    /// One owner for the wiring both verbs share, so a Preamble, a Grant,
    /// or a handler change cannot drift between them.
    ///
    /// A `sampled` run records itself as `sandbox:invocation` and answers its
    /// trace beside its `Snapshot`, its content too when `content` holds. A
    /// run the Host App ended by raising or throwing from a callback is
    /// handed to `on_held` with its trace before what ended it is raised
    /// again, since the caller never sees its `Snapshot`; `on_held` runs once
    /// the run has ended, so a run it starts is a run of its own, and a
    /// `throw` keeps its target across it.
    ///
    /// A process takes the pipes it stands on from `child_pipes` once it is in
    /// progress, so no fork finds them unmarked.
    fn invoke(
        &self,
        on_dispatch: Value,
        on_held: Value,
        (sampled, content): (bool, bool),
        setup: RArray,
        mut entry: Entry,
        child_pipes: Option<&HeldPipes>,
    ) -> Result<RunOutput, MagnusError> {
        let ruby = Ruby::get().expect("Ruby thread");
        let yielder_stack = Arc::<bridge::YielderStack>::default();
        let handler = handler(on_dispatch, yielder_stack.clone());
        let preamble = setup.entry::<&SealedPreamble>(0)?.0.clone();
        let runtime = self.runtime.clone();
        let run_trace = sampled.then(|| {
            let buffer = TraceBuffer::new().with_content(content);
            ruby.obj_wrap(RunTrace(Arc::new(buffer)))
        });
        let root_entry = content.then(|| entry.content());
        let root = run_trace
            .as_ref()
            .and_then(|run_trace| run_trace.0.enter(ROOT_SPAN, None, root_entry.as_slice()));
        let recorder = run_trace
            .as_ref()
            .map(|run_trace| run_trace.0.clone() as Arc<dyn Recorder>);
        let (answer, pending_error, gvl) =
            caller::run(&ruby, self.release_gvl, &self.waiting_runs, || {
                let (mut grants, mut pins) = filesystem::to_grants(setup.entry(1)?)?;
                let (egresses, egress_pins) = egress::to_grants(&ruby, setup.entry(2)?)?;
                grants.extend(egresses);
                pins.extend(egress_pins);
                if let (Entry::Main { pipes, .. }, Some(child_pipes)) = (&mut entry, child_pipes) {
                    *pipes = child_pipes.to_child_pipes();
                }
                // The closure touches no Ruby VALUE (the runtime is magnus-free, and
                // a guest→host dispatch, or a mount's block, comes back to this
                // `Fiber`), and owns all it reads, as the guest's thread runs it. It
                // lets the pins go once the Store, which reaches them, is gone.
                Ok(move || {
                    let verb_name = entry.verb();
                    let snapshot = runtime
                        .invoke(entry, &preamble, handler, &grants, recorder)
                        .map(|snapshot| (snapshot, verb_name));
                    drop(grants);
                    drop(pins);
                    snapshot
                })
            })?;
        let (mut snapshot, verb_name) = match answer {
            Ok(value) => value,
            Err(error) => {
                return Err(match pending_error {
                    Some(pending_error) => pending_error.into_error(),
                    None => errors::from_invoke(&ruby, error),
                });
            }
        };
        // Nested Calls running out of the host's stack end the run as a trap,
        // as they do running out of the guest's own.
        let overflow = pending_error
            .as_ref()
            .and_then(|pending_error| yielder_stack.overflow_of(&ruby, pending_error.error()));
        let mut pending_error = pending_error.filter(|_| overflow.is_none());
        if overflow.is_some() {
            snapshot.completion = Completion::Trap(Trap::Host(
                "calls nested through blocks used up the host's stack".to_string(),
            ));
        }
        let trace = run_trace.map(|run_trace| {
            let buffer = &run_trace.0;
            if let Some(root) = root {
                let mut interrupt = None;
                let mut exit = root_exit_of(
                    &ruby,
                    &snapshot,
                    verb_name,
                    pending_error.as_ref(),
                    &mut |error| interrupt = Some(run::PendingError::new(error)),
                );
                if content {
                    exit.extend(snapshot.content());
                }
                buffer.exit(root, &exit);
                // What lands last is what the run ends with, as in a run.
                pending_error = interrupt.or(pending_error.take());
            }
            Trace::new(buffer.finish())
        });
        let snapshot = Snapshot::new(snapshot, verb_name, gvl);
        let Some(pending_error) = pending_error else {
            return Ok((snapshot, trace, overflow));
        };
        if let Some(trace) = trace {
            let exception = pending_error.error().value();
            // A subscriber failing after a host app exception comes back as
            // that exception, its cause set. Whatever else leaves here came
            // after what the run held, so it is raised in its place, as from a
            // Ruby `ensure`.
            let emit = || on_held.funcall::<_, _, Value>("call", (snapshot, trace, exception));
            match exception {
                Some(_) => emit()?,
                None => gvl::keep_jump(emit)?,
            };
        }
        Err(pending_error.into_error())
    }

    /// What this Runtime's runs are doing now, as `GC.stat` answers the
    /// collector's: how many wait, on a lock or an event.
    fn stat(&self) -> Result<RHash, MagnusError> {
        let ruby = Ruby::get().expect("Ruby thread");
        let stat = ruby.hash_new();
        stat.aset(ruby.sym_new("waiting_runs"), self.waiting_runs.count())?;
        Ok(stat)
    }

    /// The bytecode of the source snippets, one binary String each in
    /// order, or `nil` when the guest compiled nothing; no failure raises,
    /// since the Sandbox keeps the source either way. Takes the Preamble an
    /// invocation sends, `paths` included, so the runtime can tell whether
    /// the bytecode still fits it; no dispatch handler is bound, since
    /// compiling runs no script.
    fn compile(&self, preamble: RArray) -> Result<Option<RArray>, MagnusError> {
        let ruby = Ruby::get().expect("Ruby thread");
        let preamble = to_preamble(&ruby, preamble)?;
        let runtime = self.runtime.clone();
        let (bytecodes, pending_error, _) =
            caller::run(&ruby, self.release_gvl, &self.waiting_runs, || {
                Ok(move || runtime.compile(&preamble))
            })?;
        if let Some(pending_error) = pending_error {
            return Err(pending_error.into_error());
        }
        Ok(bytecodes.map(|bytecodes| {
            ruby.ary_from_iter(
                bytecodes
                    .iter()
                    .map(|bytecode| ruby.str_from_slice(bytecode)),
            )
        }))
    }

    /// The isolation profile the runtime declares it built.
    fn profile(&self) -> StaticSymbol {
        let ruby = Ruby::get().expect("Ruby thread");
        to_profile_name(&ruby, self.runtime.profile())
    }
}

/// Each profile beside the name the `profile:` option takes it by.
const PROFILE_NAMES: [(Profile, &str); 2] = [
    (Profile::Hermetic, "hermetic"),
    (Profile::Permissive, "permissive"),
];

/// `profile` as the Symbol the `profile:` option names it by.
fn to_profile_name(ruby: &Ruby, profile: Profile) -> StaticSymbol {
    ruby.sym_new(name_of(&PROFILE_NAMES, &profile).expect("every profile has a name"))
}

/// The Proc stays GC-rooted for the synchronous invocation call as a
/// live method argument on the Ruby stack, so the runtime only borrows it
/// (the safety contract on `kobako_runtime::runtime::Runtime`).
fn handler(
    on_dispatch: Value,
    yielder_stack: Arc<bridge::YielderStack>,
) -> Option<Arc<dyn DispatchHandler>> {
    if on_dispatch.is_nil() {
        return None;
    }
    Some(Arc::new(bridge::RubyDispatchHandler::new(
        Opaque::from(on_dispatch),
        yielder_stack,
    )) as Arc<dyn DispatchHandler>)
}
