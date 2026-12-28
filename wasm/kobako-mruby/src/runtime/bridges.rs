//! Method bodies the Kobako surface registers with mruby, and the helpers
//! they share. Each `beni::method!` body reports failure as `Err` for the
//! macro to raise, so nothing long-jumps over a Rust frame and
//! `from_mrb_unchecked` is the one `unsafe` left here.
//!
//! The proxy reaches the host as `crate::dispatch` does, the seam a
//! capability gem uses, and beside its answer takes only the exit its own
//! block took.

use beni::prelude::*;
use beni::{Mrb, Proc, RArray, RHash, Symbol, Value};

use crate::codec::CodecError;
use crate::refusal::PROXY_DISPATCH_FAILED_MESSAGE;
use crate::runtime::codec_slot;

/// Ambient reflection / eval method names the guest proxy refuses to
/// forward. This is a best-effort opacity mirror,
/// not a security boundary: the host's owner-based guard re-checks every
/// dispatch and stays the complete authority, so this hand-maintained name
/// list may lag it (a name only the host rejects is still caught) without
/// weakening the sandbox. The callable allowlist (`call` / `[]` / `yield` /
/// `arity` / `lambda?`) is absent so a bound lambda stays invocable.
const REFLECTION_DENYLIST: &[&str] = &[
    "send",
    "__send__",
    "public_send",
    "eval",
    "instance_eval",
    "instance_exec",
    "class_eval",
    "module_eval",
    "binding",
    "method",
    "public_method",
    "instance_method",
    "define_method",
    "define_singleton_method",
    "const_get",
    "const_set",
    "instance_variable_get",
    "instance_variable_set",
    "singleton_class",
    "curry",
    "to_proc",
    "receiver",
    "unbind",
];

/// `NoMethodError` for a reflection method the guest proxy refuses to
/// forward, naming the method without leaking host detail.
fn blocked_reflection_error(mrb: &Mrb, method_name: &str) -> beni::Error {
    exception(
        mrb,
        mrb.exception_no_method_error(),
        &format!("{method_name} is not a Kobako Service method"),
    )
}

/// A failed class lookup surfaces mruby's own lookup error rather than
/// degrading the raise to a different class.
fn exception(
    mrb: &Mrb,
    class: Result<beni::ExceptionClass, beni::Error>,
    message: &str,
) -> beni::Error {
    match class {
        Ok(class) => beni::Error::new(mrb, class, message),
        Err(err) => err,
    }
}

/// What a call hands the host: the method, then what it is called with.
struct HostCall {
    method: Symbol,
    args: Vec<Value>,
    kwargs: RHash,
    block: Option<Proc>,
}

/// The payload codec is this side's to run: the transport beneath routes
/// the Call without reading a byte of it.
fn forward_to_dispatch(
    kobako: &super::Kobako,
    target: kobako_transport::envelope::Target<'_>,
    call: HostCall,
) -> Result<Value, beni::Error> {
    use crate::refusal::Position;

    use crate::call::{CallMessage, DispatchError, dispatch_with_exit};
    use kobako_transport::envelope::FaultKind;

    let HostCall {
        method: method_sym,
        args: rest,
        kwargs: kwargs_hash,
        block,
    } = call;

    let Ok(method_name) = method_sym.name(kobako.mrb()) else {
        return Err(kobako.transport_error("proxy method symbol name is null"));
    };

    // Guest-side mirror of the host's reflection rejection:
    // refuse to forward an ambient reflection / eval name. Non-authoritative
    // — the host re-checks on the resolved method owner.
    if REFLECTION_DENYLIST.contains(&method_name.as_str()) {
        return Err(blocked_reflection_error(kobako.mrb(), &method_name));
    }

    // An argument (or kwargs value) with no representation in this guest's
    // schema is rejected at the dispatch call site rather than coerced to
    // an Object#to_s string, uniform with the return / yield rejection.
    let routed = CallMessage::new(target, &method_name)
        .expect("a length in a 32-bit memory fits the u32 that prefixes it");
    let message = match routed.write(|message| {
        codec_slot::get().encode_call_arguments(kobako, &rest, kwargs_hash, message)
    }) {
        Ok(message) => message,
        Err(err) => return Err(refusal(kobako, Position::CallArguments, err)),
    };

    // The block parks for the call's duration inside `dispatch`, so every
    // raise above this line — an unreadable symbol, a denied name, an
    // argument this schema cannot carry — long-jumps past no guard.
    let (answer, block_exit) = dispatch_with_exit(message, block);
    match answer {
        // A dispatch return value the guest's codec cannot read raises in
        // the calling guest code.
        Ok(body) => match codec_slot::get().decode_reply_value(kobako, &body) {
            Ok(value) => Ok(value),
            Err(err) => Err(refusal(kobako, Position::ReplyValue, err)),
        },
        // The fault arm is the normal path for a Service raising. The
        // envelope typed it, so there is nothing left to decode and no
        // codec to consult.
        Err(DispatchError::Fault(fault)) => {
            // The Service let go what a block it ran raised, so the
            // exception continues from where it was raised — the same
            // thing it would do with no host in between. It continues as
            // itself rather than as a reconstruction. A `block` fault with
            // nothing held under its yield has no exception to continue,
            // as a refused block value, and takes the ordinary path.
            let raised = (fault.kind == FaultKind::Block)
                .then(|| super::block_exit::BLOCK_RAISES.take(fault.seq))
                .flatten();
            Err(raised.map_or_else(|| kobako.service_error(&fault), beni::Error::Exception))
        }
        // A block's `break` or `return` unwound the Service, so the exit
        // continues from this call as it would through a plain method. A
        // break with nothing held is a peer reporting an exit this guest
        // did not take.
        Err(DispatchError::Break) => match block_exit {
            Some(exit) => Err(beni::Error::Exception(exit)),
            None => Err(kobako.transport_error(PROXY_DISPATCH_FAILED_MESSAGE)),
        },
        Err(DispatchError::Unsupported(refusal)) => Err(kobako.unsupported_error(&refusal.message)),
        // Anything that is not the Service's own fault means the exchange
        // did not complete, which reaches the guest as a wire fault.
        Err(_) => Err(kobako.transport_error(PROXY_DISPATCH_FAILED_MESSAGE)),
    }
}

/// The attribution itself is `crate::refusal`'s; this only delivers it
/// into a running script.
///
/// `Kobako::Transport::Error` is kobako's own namespaced constant, which
/// no name lookup reaches, so it comes from the class `Kobako` already
/// holds; every other class the table names is an mruby core class and is
/// fetched by name. A lookup that fails there means the interpreter is
/// missing a core class, which is not a condition to raise something else
/// about.
fn refusal(
    kobako: &super::Kobako,
    position: crate::refusal::Position,
    err: CodecError,
) -> beni::Error {
    let refusal = match crate::refusal::at(position, err) {
        Ok(refusal) => refusal,
        Err(raised) => return raised,
    };
    if refusal.class == crate::refusal::TRANSPORT_ERROR {
        return kobako.transport_error(&refusal.message);
    }
    let name = std::ffi::CString::new(refusal.class).expect("a class name carries no interior NUL");
    let mrb = kobako.mrb();
    exception(mrb, mrb.exc_get(&*name), &refusal.message)
}

/// `Kobako::Proxy#method_missing`: the host's method the first argument
/// names, called with the rest.
pub(crate) fn proxy_method_missing(
    mrb: &Mrb,
    self_: Value,
    _args: &[Value],
) -> Result<Value, beni::Error> {
    let scanned = beni::scan_args::scan_args::<(Value,), (), RArray, (), RHash, Option<Proc>>(mrb)?;
    let (method,) = scanned.required;
    let call = HostCall {
        method: method.to_sym(mrb)?,
        args: scanned.splat.iter(mrb).collect(),
        kwargs: scanned.keywords,
        block: scanned.block,
    };
    forward_to_target(mrb, self_, call)
}

/// The host's `method`, called with all the running bridge was.
pub(super) fn forward(mrb: &Mrb, self_: Value, method: Symbol) -> Result<Value, beni::Error> {
    let scanned = beni::scan_args::scan_args::<(), (), RArray, (), RHash, Option<Proc>>(mrb)?;
    let call = HostCall {
        method,
        args: scanned.splat.iter(mrb).collect(),
        kwargs: scanned.keywords,
        block: scanned.block,
    };
    forward_to_target(mrb, self_, call)
}

/// The method the running `send` names first.
pub(super) fn sent_name(mrb: &Mrb) -> Result<Symbol, beni::Error> {
    let scanned = beni::scan_args::scan_args::<(Value,), (), RArray, (), RHash, Option<Proc>>(mrb)?;
    scanned.required.0.to_sym(mrb)
}

/// The Call `Target` follows the receiver's identity: an exact
/// `Kobako::Handle` yields its id, a class its constant name. Any other
/// receiver — a subclass of `Kobako::Handle`, or a foreign object that
/// mixed in the module — has no target and is refused in-guest, so a guest
/// cannot drive a Handle-targeted dispatch off arbitrary instance state by
/// fabricating a proxy holder.
fn forward_to_target(mrb: &Mrb, self_: Value, call: HostCall) -> Result<Value, beni::Error> {
    use kobako_transport::envelope::Target;

    // SAFETY: `mrb` is live for this bridge frame and install has run
    // (the module was registered by it).
    let kobako = unsafe { super::Kobako::from_mrb_unchecked(mrb) };

    // A path target borrows the name for the Call it rides in, so the
    // name outlives the target rather than the branch that read it.
    let class_name;
    let target = if kobako.is_handle(self_) {
        // An exact `Kobako::Handle` instance carrying its id ivar. Exact,
        // not `is_kind_of`: the decoder mints only `Kobako::Handle`, so a
        // guest subclass of it is a fabrication and derives no target.
        Target::Handle(kobako.handle_id_of(self_))
    } else if let Some(class) = beni::RClass::from_value(self_) {
        // A bound-Service constant, reached through `Kobako::Proxy`
        // extended onto its singleton class.
        class_name = class.name(kobako.mrb());
        Target::Path(&class_name)
    } else {
        return Err(no_target(mrb, self_));
    };

    forward_to_dispatch(&kobako, target, call)
}

fn no_target(mrb: &Mrb, self_: Value) -> beni::Error {
    exception(
        mrb,
        mrb.exception_no_method_error(),
        &format!("{} is not a Kobako dispatch target", self_.classname(mrb)),
    )
}

/// `Kobako::Handle.new` / `.allocate` both raise, so an exact
/// `Kobako::Handle` arises only from `Kobako::mint_handle`; with
/// guest construction closed, a `Kobako::Handle` receiver in
/// `proxy_method_missing` is always host-issued.
pub(crate) fn handle_not_constructible(
    mrb: &Mrb,
    _self: Value,
    _args: &[Value],
) -> Result<Value, beni::Error> {
    Err(exception(
        mrb,
        mrb.exception_no_method_error(),
        "Kobako::Handle is a host-issued capability reference, not a constructible class",
    ))
}

/// `Kobako::Handle#initialize_copy(orig)` C bridge. mruby copies the id ivar
/// into the fresh copy before invoking this hook, so it only freezes the
/// copy — making a `dup` (which otherwise yields an unfrozen copy) immutable
/// like the decoder-minted original, so the guest cannot mint a re-pointable
/// Handle by duplicating one. A `clone` already inherits the frozen flag.
pub(crate) fn handle_initialize_copy(mrb: &Mrb, self_: Value, _orig: Value) -> Value {
    self_.freeze(mrb);
    self_
}

/// Always `true`: every call dispatches through `method_missing` to the
/// host, so probing via `respond_to?` must succeed.
pub(crate) fn proxy_respond_to_missing(_mrb: &Mrb, _self_: Value, _args: &[Value]) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::REFLECTION_DENYLIST;

    // The escape vectors that motivated the reflection denylist must stay
    // refused guest-side:
    // the `send` family pivots into the private `Kernel#eval` / `#system`
    // surface, the `eval` family runs guest-authored strings, and the gadget
    // reflectors (`binding` reaches `Binding#eval`) hand back host internals.
    // @behavior T-182
    #[test]
    fn denylist_covers_the_reflection_escape_vectors() {
        for name in [
            "send",
            "__send__",
            "public_send",
            "eval",
            "instance_eval",
            "instance_exec",
            "class_eval",
            "module_eval",
            "binding",
            "method",
            "public_method",
            "instance_method",
            "define_method",
            "define_singleton_method",
            "instance_variable_get",
            "instance_variable_set",
        ] {
            assert!(
                REFLECTION_DENYLIST.contains(&name),
                "{name} is a reflection escape vector and must stay on the guest denylist"
            );
        }
    }

    // The callable allowlist is expressed by absence from the denylist: a
    // bound lambda / Method stays invocable. Denying any of these would make
    // Service callables unreachable end to end.
    // @behavior T-183
    #[test]
    fn denylist_keeps_the_callable_allowlist_forwardable() {
        for name in ["call", "[]", "yield", "arity", "lambda?"] {
            assert!(
                !REFLECTION_DENYLIST.contains(&name),
                "{name} is the callable allowlist and must stay forwardable, not denied"
            );
        }
    }
}
