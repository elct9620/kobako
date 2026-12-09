//! The `KobakoBridge` gem behind `super::Kobako::init`.
//!
//! Registers the Kobako class hierarchy + C bridges, and the status
//! `SystemExit` reads. The IO surface
//! is the sibling `kobako-io` crate's gem, composed alongside this
//! one by `super::Kobako::init`. `Mrb::init_gem` owns the panic
//! boundary around each `init`.

use beni::{Error, Gem, Module, Mrb, Object};

use super::bridges;

/// The Kobako module / class hierarchy and its C bridges — the unit
/// the published `kobako-mruby` crate ships as its one built-in gem.
/// `super::Kobako` re-resolves the registered handles afterwards
/// via `from_mrb_unchecked`; `init` itself stays stateless per the `Gem`
/// contract.
///
/// The gem carries no codec: `mrb_func_t` is a bare function pointer,
/// so the dispatch bridge reads the guest's choice from the table
/// `Kobako::init` installs rather than from a type parameter.
pub(super) struct KobakoBridge;

impl Gem for KobakoBridge {
    /// Function pointers come from `bridges`, the only producer of
    /// `mrb_func_t` in this crate. The handles the definitions produce are
    /// owned by mruby and live for the duration of `mrb`.
    fn init(mrb: &Mrb) -> Result<(), Error> {
        let object_class = mrb.class_object();

        // Kobako module.
        let kobako_mod = mrb.define_module(c"Kobako")?;
        kobako_mod.define_singleton_method(
            mrb,
            c"instrument",
            beni::method!(super::instrument::instrument, -1),
        )?;

        // Kobako::Transport module — host↔guest message namespace shared
        // with the host gem's lib/kobako/transport.rb. Houses the Error
        // fault (a transport-layer wire violation).
        let transport_mod = kobako_mod.define_module(mrb, c"Transport")?;

        // Kobako::Proxy — the guest capability module that carries the
        // shared forwarding seam and nothing else. A bound-Service constant
        // extends it, so class-level calls forward with the constant's path
        // as `Target`; a `Kobako::Handle` includes it, so instance-level
        // calls forward with the instance's id. `method_missing` derives the
        // `Target` from the receiver's identity; `respond_to_missing?`
        // answers every probe optimistically.
        let proxy_module = kobako_mod.define_module(mrb, c"Proxy")?;
        proxy_module.define_method(
            mrb,
            c"method_missing",
            beni::method!(bridges::proxy_method_missing, -1),
        )?;
        proxy_module.define_method(
            mrb,
            c"respond_to_missing?",
            beni::method!(bridges::proxy_respond_to_missing, -1),
        )?;

        // `Kobako::Handle` — capability-handle proxy. Includes `Kobako::Proxy`
        // for instance-level forwarding to a `Target::Handle`. Guest
        // construction is blocked at the class level, so every exact
        // `Kobako::Handle` comes from `Kobako::mint_handle` and carries an id
        // the host issued — what `proxy_method_missing`'s exact-identity
        // check relies on.
        let handle_class = kobako_mod.define_class(mrb, c"Handle", object_class)?;
        handle_class.include_module(mrb, proxy_module)?;
        // Freeze a `dup`/`clone` copy so no duplication yields a re-pointable
        // Handle; see `bridges::handle_initialize_copy`.
        handle_class.define_method(
            mrb,
            c"initialize_copy",
            beni::method!(bridges::handle_initialize_copy, 1),
        )?;
        handle_class.define_singleton_method(
            mrb,
            c"new",
            beni::method!(bridges::handle_not_constructible, -1),
        )?;
        handle_class.define_singleton_method(
            mrb,
            c"allocate",
            beni::method!(bridges::handle_not_constructible, -1),
        )?;

        // `Kobako::ServiceError` / `Kobako::Transport::Error` /
        // `Kobako::UnsupportedError` / `Kobako::BytecodeError` — all
        // subclass `RuntimeError`.
        // ServiceError and BytecodeError stay at the Kobako top level
        // (public API); Error lives under Transport since it is a
        // transport-layer fault.
        let runtime_error_class = mrb.exception_runtime_error()?;
        let service_error_class =
            kobako_mod.define_error(mrb, c"ServiceError", runtime_error_class)?;
        // A Fault's category picks one of these, so guest code branches on
        // why a Service call failed with `rescue` instead of by reading the
        // message. Both stay under `ServiceError` so rescuing the base
        // still catches every Service failure.
        kobako_mod.define_error(mrb, c"NoServiceError", service_error_class)?;
        kobako_mod.define_error(mrb, c"ServiceArgumentError", service_error_class)?;
        transport_mod.define_error(mrb, c"Error", runtime_error_class)?;
        // A host that does not serve a call answered rather than failed,
        // so the script can rescue it and fall back.
        kobako_mod.define_error(mrb, c"UnsupportedError", runtime_error_class)?;
        // `Kobako::BytecodeError` is registered here so guest code can
        // raise it by name; like every handle this gem registers, call
        // sites re-resolve it lazily (`super::Kobako::from_mrb_unchecked`, the
        // snippet-replay bytecode structural-failure path).
        kobako_mod.define_error(mrb, c"BytecodeError", runtime_error_class)?;

        // A process ends with the status its `exit` gave, so a script
        // reads it as CRuby's `SystemExit` answers it. An archive built
        // without `mruby-exit` has no `exit` to read.
        if let Ok(system_exit) = mrb.exc_get(c"SystemExit") {
            system_exit.define_method(
                mrb,
                c"status",
                beni::method!(super::system_exit::system_exit_status, 0),
            )?;
            system_exit.define_method(
                mrb,
                c"success?",
                beni::method!(super::system_exit::system_exit_success_p, 0),
            )?;
            system_exit.define_singleton_method(
                mrb,
                c"new",
                beni::method!(super::system_exit::system_exit_new, -1),
            )?;
            let kernel = mrb.define_module(c"Kernel")?;
            kernel.define_private_method(
                mrb,
                c"exit",
                beni::method!(super::system_exit::kernel_exit, -1),
            )?;
            kernel.define_private_method(
                mrb,
                c"exit!",
                beni::method!(super::system_exit::kernel_exit_bang, -1),
            )?;
        }

        Ok(())
    }
}
