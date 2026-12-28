//! The Kobako surface installed on an mruby VM, and the class handles the
//! dispatch layer reads from it.
//!
//! It stands apart from `beni::Mrb`, which owns only the language VM. Like
//! `magnus::Ruby` for CRuby, a `Kobako` is a token proving the runtime can
//! be reached, with liveness the caller's contract. Reading or building VM
//! values lives in `values`, which is also what a payload codec is handed.

mod bindings;
pub(crate) mod block_exit;
pub(crate) mod block_stack;
pub(crate) mod bridges;
pub(crate) mod codec_slot;
mod init;
mod instrument;
mod proxy_names;
mod values;

pub use bindings::InstallError;

use beni::Mrb;
use beni::ReprValue;
use beni::sys;
use beni::value::Opaque;

/// Handle to a Kobako runtime installed on a live mruby VM.
///
/// `Kobako` is a value-type token: it carries the raw `*mut mrb_state`
/// pointer plus the resolved class handles, but does not own the VM —
/// the caller is responsible for keeping the underlying state live for
/// the duration of any `Kobako` method call. Constructed through one of
/// two entry points:
///
///   * `Kobako::init` — register every boot-time entity then
///     return a fully populated handle. Takes an `Mrb` borrow so the
///     pipeline below it stays in safe Rust.
///   * `Kobako::from_mrb_unchecked` — re-resolve class handles produced by
///     a prior init, taking the `&Mrb` that `beni::method!` hands a
///     C-bridge body. Stays `unsafe`: the returned token keeps a raw
///     pointer the caller must keep live past the borrow.
///
/// ## Two seams, one token
///
/// The public methods serve the two things a third party replaces, and
/// which group a method belongs to says who it is for:
///
///   * **The payload codec seam** (`PayloadCodec`) — `mrb`, `is_handle`,
///     `mint_handle`, `handle_id_of`. A codec walking its own value
///     tree needs all four: VM access and the Handle spelling.
///   * **The invocation flow seam** (`MrbGuest::run` and friends) —
///     `init`, `from_mrb_unchecked`, `install_bindings`, `top_level_constants`,
///     `exc_backtrace`, `transport_error`.
///     These look internal to the bundled flows, and are exactly what
///     someone writing their own flow reaches for.
pub struct Kobako {
    mrb: *mut sys::mrb_state,
    registrations: Registrations,
}

/// The entities `Kobako::init` registered, resolved once per instance.
///
/// Every guest→host dispatch enters a bridge body that needs them, and
/// resolving them is seven constant lookups — so the first resolution
/// caches them and the rest of the invocation reads the cache. The mruby
/// GC keeps each handle alive for the VM's lifetime; a handle stays on the
/// interpreter's thread, so the `static` holds it as an `Opaque` that a
/// reader unwraps through the `Mrb` it runs on.
///
/// ## Cross-invocation isolation
///
/// Same argument as `block_stack`: the host drives every invocation on a
/// fresh instance, so this static lives in that instance's own linear
/// memory and no two invocations share it. A baked artifact carries the
/// resolution the bake performed, in the same memory the handles live in.
///
/// ## The VM it answers for
///
/// These handles name objects in one `mrb_state`, so the cache is only
/// sound while the slot holds that same VM. What keeps it so is where it
/// is filled: `from_mrb_unchecked` sets it, and `Kobako::init` reaches
/// `from_mrb_unchecked` only once every registration succeeded — a boot that
/// fails returns before the cache is touched, having cleared the slot. A
/// path that discarded a *booted* VM and opened another would break that,
/// leaving these handles naming objects the new VM never had.
#[derive(Clone, Copy)]
struct Registrations {
    /// `Kobako::Proxy` capability module — extended onto every bound
    /// constant installed via `Kobako::install_bindings`.
    proxy_module: Opaque<beni::RModule>,
    handle_class: Opaque<beni::RClass>,
    service_error_class: Opaque<beni::ExceptionClass>,
    transport_error_class: Opaque<beni::ExceptionClass>,
}

static REGISTRATIONS: std::sync::OnceLock<Registrations> = std::sync::OnceLock::new();

impl Registrations {
    /// Look each entity up on `mrb`. `mrb_define_module` is idempotent
    /// (it answers the existing module) and each fetch answers what
    /// `KobakoBridge::init` registered, so every `expect` here is that
    /// init precondition restated.
    fn resolve(mrb: &Mrb) -> Self {
        use beni::Module;

        const INITIALIZED_MESSAGE: &str = "Kobako::init registered this entity";
        let kobako_mod = mrb.define_module(c"Kobako").expect(INITIALIZED_MESSAGE);
        let transport_mod = kobako_mod
            .define_module(mrb, c"Transport")
            .expect(INITIALIZED_MESSAGE);
        let runtime_error_class = mrb.exception_runtime_error().expect(INITIALIZED_MESSAGE);
        Self {
            proxy_module: Opaque::from(
                kobako_mod
                    .define_module(mrb, c"Proxy")
                    .expect(INITIALIZED_MESSAGE),
            ),
            handle_class: Opaque::from(
                kobako_mod
                    .class_get(mrb, c"Handle")
                    .expect(INITIALIZED_MESSAGE),
            ),
            service_error_class: Opaque::from(
                kobako_mod
                    .define_error(mrb, c"ServiceError", runtime_error_class)
                    .expect(INITIALIZED_MESSAGE),
            ),
            transport_error_class: Opaque::from(
                transport_mod
                    .define_error(mrb, c"Error", runtime_error_class)
                    .expect(INITIALIZED_MESSAGE),
            ),
        }
    }
}

impl Kobako {
    /// Install the built-in `KobakoBridge` gem, then `G`'s gem set, onto
    /// `mrb`. Fails when mruby rejects a boot-time registration.
    pub fn init<G: crate::MrbGuest>(mrb: &Mrb) -> Result<Self, beni::Error> {
        // The dispatch bridge mruby calls is a bare function pointer, so it
        // reads the guest's codec from here rather than from `G`.
        codec_slot::install::<G::Codec>();
        mrb.init_gem::<init::KobakoBridge>()?;
        G::init_gems(mrb)?;
        proxy_names::keep_free(mrb, &Registrations::resolve(mrb))?;

        // SAFETY: `KobakoBridge::init` just registered every entity
        // `from_mrb_unchecked` looks up, satisfying its init precondition; the
        // invocation VM behind `mrb` outlives the returned token.
        Ok(unsafe { Self::from_mrb_unchecked(mrb) })
    }

    /// Resolve the class handles produced by a prior init, from the
    /// `&Mrb` that `beni::method!` hands a C-bridge body — the way
    /// those bodies recover the `Kobako` handle.
    ///
    /// # Safety
    ///
    /// `Kobako::init` must already have run on the state behind `mrb`,
    /// and that state must outlive the returned token, which keeps a
    /// raw pointer to it with no lifetime binding. The C-bridge entry
    /// points uphold both by construction — they run on the live
    /// invocation VM through registrations done at init time. (Missing
    /// init does not corrupt: each `expect` below panics instead.)
    pub unsafe fn from_mrb_unchecked(mrb: &Mrb) -> Self {
        Self {
            mrb: mrb.as_ptr(),
            registrations: *REGISTRATIONS.get_or_init(|| Registrations::resolve(mrb)),
        }
    }

    /// `Kobako::Transport::Error` carrying `msg` — the wire-level failure a
    /// bridge body hands back, which beni raises at the guest call site.
    pub fn transport_error(&self, msg: &str) -> beni::Error {
        let class = self
            .mrb()
            .get_inner(self.registrations.transport_error_class);
        beni::Error::new(self.mrb(), class, msg)
    }

    /// The exception this Fault's category names, carrying its message, so
    /// guest code branches on the class with `rescue` rather than by
    /// reading the text.
    pub(crate) fn service_error(&self, fault: &kobako_transport::envelope::Fault) -> beni::Error {
        beni::Error::new(self.mrb(), self.class_by_kind(fault.kind), &fault.message)
    }

    /// The class a Fault category raises under, so guest code branches
    /// with `rescue` rather than by reading the message. `Internal` is not
    /// a Service failure — the exchange produced no Service outcome to
    /// report, which is what `Kobako::Transport::Error` already means.
    ///
    /// Only the two base classes are cached on this token; a narrowed one
    /// is resolved here, on the failure path, so a dispatch that succeeds
    /// pays nothing for it. A category this build predates, or a class an
    /// alternative shell did not register, falls back to the base — the
    /// same fallback the wire takes when it meets a category it predates.
    fn class_by_kind(&self, kind: kobako_transport::envelope::FaultKind) -> beni::ExceptionClass {
        use kobako_transport::envelope::FaultKind;

        let mrb = self.mrb();
        let base = mrb.get_inner(self.registrations.service_error_class);
        let name = match kind {
            FaultKind::Internal => return mrb.get_inner(self.registrations.transport_error_class),
            FaultKind::Undefined => c"NoServiceError",
            FaultKind::Argument => c"ServiceArgumentError",
            _ => return base,
        };
        self.class_by_name(name).unwrap_or(base)
    }

    /// `Kobako::UnsupportedError` carrying the host's message: the host
    /// answered that it does not serve the call, which the script may
    /// rescue and fall back from. A shell that did not register the class
    /// falls back to `Kobako::Transport::Error`.
    pub(crate) fn unsupported_error(&self, message: &str) -> beni::Error {
        let class = self.class_by_name(c"UnsupportedError").unwrap_or_else(|| {
            self.mrb()
                .get_inner(self.registrations.transport_error_class)
        });
        beni::Error::new(self.mrb(), class, message)
    }

    /// An exception class under `Kobako`, resolved on the failure path so
    /// a call that succeeds pays nothing for it.
    fn class_by_name(&self, name: &std::ffi::CStr) -> Option<beni::ExceptionClass> {
        use beni::FromValue;
        use beni::Module;

        self.mrb()
            .define_module(c"Kobako")
            .and_then(|kobako_mod| kobako_mod.class_get(self.mrb(), name))
            .ok()
            .and_then(|class| beni::ExceptionClass::from_value(class.as_value()))
    }

    /// Make `call`, a protected call into guest code, and end the run where
    /// it unwound frames below its own: the trap is blamed on the memory
    /// budget that refused a growth.
    ///
    /// mruby's `cipop` drops a frame before it raises that the frame's
    /// captured locals found no memory, so the raise can pass the frame the
    /// call began at. A `rescue` below then runs on inside the call, or none
    /// does and the exception comes back as the call's value, still pending.
    /// Either way the frames the caller returns to are gone.
    pub(crate) fn call_guest<T>(&self, call: impl FnOnce(&Mrb) -> T) -> T {
        let mrb = self.mrb();
        // SAFETY: both read the live state's own fields, between calls.
        let depth = || unsafe { sys::mrb_current_ci_index_func(mrb.as_ptr()) };
        let is_exception_pending = || unsafe { !(*mrb.as_ptr()).exc.is_null() };

        let depth_before = depth();
        let result = call(mrb);
        if depth() < depth_before || is_exception_pending() {
            std::process::abort();
        }
        result
    }

    // ----------------------------------------------------------------
    // VM access. The `mrb` accessor synthesises a borrowed `Mrb`
    // reference over the raw pointer so callers can use the safe
    // builder / accessor methods (`intern_cstr`, `exc_get`, etc.)
    // without each method re-implementing the same FFI dispatch.
    // ----------------------------------------------------------------

    /// Borrow `self.mrb` as `&Mrb`. The borrow lives for the duration
    /// of `&self`, which the `Kobako` construction contract ties
    /// to the underlying `mrb_state`'s liveness.
    #[inline]
    pub fn mrb(&self) -> &Mrb {
        // SAFETY: `Kobako` is only constructed against a live
        // `mrb_state` (via `init` / `from_mrb_unchecked`), and the caller
        // upholds liveness for the duration of any method call on it.
        unsafe { Mrb::borrow_raw(&self.mrb) }
    }
}

#[cfg(test)]
mod tests {
    //! A shell whose hook installs nothing still boots: the harness puts
    //! its own bridge in place before the hook runs, so a bridge-only
    //! guest is what `Ok(())` asks for.
    use std::cell::Cell;

    use beni::{Error, Mrb};

    use super::Kobako;
    use crate::codec::ServesNothing;

    thread_local! {
        static BRIDGE_SEEN_BY_HOOK: Cell<bool> = const { Cell::new(false) };
    }

    struct RecordsBridge;

    impl crate::MrbGuest for RecordsBridge {
        type Codec = ServesNothing;

        fn init_gems(mrb: &Mrb) -> Result<(), Error> {
            let bridged = mrb.module_get(c"Kobako").is_ok();
            BRIDGE_SEEN_BY_HOOK.with(|seen| seen.set(bridged));
            Ok(())
        }
    }

    // @behavior MR-014
    #[test]
    fn a_hook_installing_nothing_boots() {
        let mrb = Mrb::open().expect("the interpreter must open");

        assert!(
            Kobako::init::<RecordsBridge>(&mrb).is_ok(),
            "a shell whose init_gems installs nothing must still boot"
        );
    }

    // @behavior MR-016
    #[test]
    fn a_hook_finds_the_bridge_already_installed() {
        let mrb = Mrb::open().expect("the interpreter must open");
        Kobako::init::<RecordsBridge>(&mrb).expect("a bridge-only shell must boot");

        assert!(
            BRIDGE_SEEN_BY_HOOK.with(Cell::get),
            "the bridge must already be installed when init_gems runs"
        );
    }
}
