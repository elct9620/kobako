//! The names `Kobako::Proxy` keeps free for the host.
//!
//! A call on a Service or a Handle reaches the host through
//! `method_missing`, which mruby runs only for a name its lookup finds
//! nowhere. Kernel's private methods and a script's own top-level ones are
//! meant for calls without a receiver, yet every object has them, and mruby
//! refuses a private call on a receiver without asking `method_missing`, as
//! CRuby does. The Proxy answers each of them itself: a call an object makes
//! on itself runs the guest's own method, as CRuby lets a private one be
//! called, and any other goes to the host. So `Log.warn` reaches the Service
//! bound as `Log`, and `raise` still raises in a method defined on it.

use std::ffi::{c_int, c_void};

use beni::method::MethodCAry;
use beni::sys::{self, AsRawId, AsRawValue, FromRawId, FromRawValue};
use beni::{Id, IntoId, Mrb, Object, ReprValue, Symbol, Value};

use super::{Registrations, bridges};

/// Keep Kernel's private names free, and each a script defines at its top
/// level from here on. It runs once every gem is installed, so the names
/// they give Kernel are free too.
pub(super) fn keep_free(mrb: &Mrb, registrations: &Registrations) -> Result<(), beni::Error> {
    let kernel = class_ptr(mrb.module_kernel());
    for name in private_methods_of(mrb, kernel) {
        free(mrb, registrations, name, kernel)?;
    }
    for name in [c"send", c"__send__", c"public_send"] {
        define_on_proxy(mrb, registrations, name.into_id(mrb)?.as_raw(), proxy_send)?;
    }
    mrb.class_object().define_singleton_method(
        mrb,
        c"method_added",
        beni::method!(object_method_added, 1),
    )
}

/// `Object.method_added(name)` C bridge, which mruby calls for each `def`.
/// Every class inherits it, and a method a script opens Object to give
/// every object stays theirs, so only a top-level `def` frees its name.
fn object_method_added(mrb: &Mrb, self_: Value, name: Symbol) -> Result<(), beni::Error> {
    let object = class_ptr(mrb.class_object());
    // SAFETY: the top-level self is the live VM's.
    let top_self = unsafe { sys::mrb_top_self(mrb.as_ptr()) };
    if class_ptr(self_) != object || !is_called_by(mrb, top_self) {
        return Ok(());
    }
    // SAFETY: a script defines a method only once `Kobako::init` answered.
    let kobako = unsafe { super::Kobako::from_mrb_unchecked(mrb) };
    free(mrb, &kobako.registrations, Id::from(name).as_raw(), object)
}

/// The Proxy's own method under each name it keeps free. It holds nothing
/// that needs dropping, since the method it runs may raise past it.
unsafe extern "C" fn proxy_free_name(
    state: *mut sys::mrb_state,
    self_: sys::mrb_value,
) -> sys::mrb_value {
    // SAFETY: mruby calls this with its live state, in a frame of its own
    // that carries the name it was called by.
    unsafe {
        let mrb = Mrb::borrow_raw(&state);
        let name = sys::mrb_get_mid(state);
        if is_called_by(mrb, self_) {
            let mut found_at = class_ptr(mrb.class_object());
            if let Some(method) = method_found(mrb, &mut found_at, name) {
                return run_in_frame(state, self_, &method, found_at);
            }
        }
        let name = Symbol::from(Id::from_raw(name));
        let forward = |mrb: &Mrb, self_: Value, _: &[Value]| bridges::forward(mrb, self_, name);
        MethodCAry::call_handle_error(forward, mrb, Value::from_raw(self_)).as_raw()
    }
}

/// `Kobako::Proxy#send`, `#__send__`, and `#public_send`: mruby's own for a
/// name the receiver answers, and the host otherwise, since mruby's hands
/// `method_missing` neither the block nor the keywords. As in
/// `proxy_free_name`, nothing here needs dropping when mruby's runs.
unsafe extern "C" fn proxy_send(
    state: *mut sys::mrb_state,
    self_: sys::mrb_value,
) -> sys::mrb_value {
    // SAFETY: as `proxy_free_name`.
    unsafe {
        let mrb = Mrb::borrow_raw(&state);
        let receiver = Value::from_raw(self_);
        if !bridges::sent_name(mrb).is_ok_and(|name| !receiver.respond_to(mrb, name)) {
            // Above Object, so a script's own `send` answers for no Service.
            let mut found_at = (*class_ptr(mrb.class_object())).super_;
            if let Some(method) = method_found(mrb, &mut found_at, sys::mrb_get_mid(state)) {
                return run_in_frame(state, self_, &method, found_at);
            }
        }
        MethodCAry::call_handle_error(bridges::proxy_method_missing, mrb, receiver).as_raw()
    }
}

/// Run `method`, found at `class`, in the running bridge's own frame, as
/// mruby's `send` runs its target: it takes the arguments, the keywords, and
/// the block as the call wrote them, and finds its caller below it, where
/// `block_given?` looks.
///
/// # Safety
///
/// `state` is live and runs the bridge, which answers what this does at
/// once.
unsafe fn run_in_frame(
    state: *mut sys::mrb_state,
    self_: sys::mrb_value,
    method: &sys::mrb_method_t,
    class: *mut sys::RClass,
) -> sys::mrb_value {
    // SAFETY: the flag says which of the two the method holds.
    unsafe {
        if method.flags & sys::MRB_METHOD_FUNC_FL != 0 {
            return method.as_.func.as_ref()(state, self_);
        }
        (*(*(*state).c).ci).u.target_class = class;
        mrb_exec_irep(state, self_, *method.as_.proc_.as_ref())
    }
}

unsafe extern "C" {
    /// mruby's own way to run a proc in the frame of the C method that calls
    /// it, from `mruby/internal.h`, which the bindings leave out.
    fn mrb_exec_irep(
        mrb: *mut sys::mrb_state,
        self_: sys::mrb_value,
        proc_: *const sys::RProc,
    ) -> sys::mrb_value;
}

/// Whether the frame that called the running bridge runs on `object` as its
/// self.
fn is_called_by(mrb: &Mrb, object: sys::mrb_value) -> bool {
    // SAFETY: the bridge's own frame is on the live state's stack, above its
    // caller's, whose first register holds its self.
    unsafe {
        let caller = *(*(*(*mrb.as_ptr()).c).ci.sub(1)).stack;
        sys::mrb_obj_eq(mrb.as_ptr(), caller, object)
    }
}

/// The name of each private method `owner` defines itself.
fn private_methods_of(mrb: &Mrb, owner: *mut sys::RClass) -> Vec<sys::mrb_sym> {
    unsafe extern "C" fn collect(
        _: *mut sys::mrb_state,
        name: sys::mrb_sym,
        method: sys::mrb_method_t,
        names: *mut c_void,
    ) -> c_int {
        if method.flags & sys::MRB_METHOD_PRIVATE_FL != 0 {
            // SAFETY: `names` is the Vec the walk below was handed.
            unsafe { (*names.cast::<Vec<sys::mrb_sym>>()).push(name) };
        }
        0
    }
    let mut names = Vec::<sys::mrb_sym>::new();
    // SAFETY: `owner` is a class of this live VM, and `collect` changes no
    // method while mruby walks them.
    unsafe {
        sys::mrb_mt_foreach(
            mrb.as_ptr(),
            owner,
            Some(collect),
            (&raw mut names).cast::<c_void>(),
        );
    }
    names
}

/// Have the Proxy answer `name` where `owner`'s method is what both kinds of
/// proxy, a Handle and a Service's constant, find under it. One a nearer
/// class defines, as the Proxy's own `method_missing` or Module's `to_s`, is
/// the guest's to keep.
fn free(
    mrb: &Mrb,
    registrations: &Registrations,
    name: sys::mrb_sym,
    owner: *mut sys::RClass,
) -> Result<(), beni::Error> {
    let handle = class_ptr(mrb.get_inner(registrations.handle_class));
    let constant = class_ptr(mrb.class_object().class(mrb));
    let is_owners = |mut found_at| {
        method_found(mrb, &mut found_at, name).is_some()
            // SAFETY: the lookup answered a class of the live VM, or a
            // module's stand-in, whose `c` is the module.
            && (found_at == owner || unsafe { (*found_at).c } == owner)
    };
    if !(is_owners(handle) && is_owners(constant)) {
        return Ok(());
    }
    define_on_proxy(mrb, registrations, name, proxy_free_name)
}

fn define_on_proxy(
    mrb: &Mrb,
    registrations: &Registrations,
    name: sys::mrb_sym,
    method: sys::mrb_func_t,
) -> Result<(), beni::Error> {
    /// `MRB_ARGS_ANY()`, which the bindings leave out as a macro.
    const ARGS_ANY: sys::mrb_aspec = 1 << 12;
    let proxy = class_ptr(mrb.get_inner(registrations.proxy_module));
    sys::protect(mrb, |mrb| {
        // SAFETY: `proxy` and `name` are this live VM's.
        unsafe { sys::mrb_define_method_id(mrb.as_ptr(), proxy, name, method, ARGS_ANY) };
        beni::value::qnil().as_value()
    })
    .map(|_| ())
}

/// The method an instance of `class` finds under `name`, `class` left at
/// where it was found.
fn method_found(
    mrb: &Mrb,
    class: &mut *mut sys::RClass,
    name: sys::mrb_sym,
) -> Option<sys::mrb_method_t> {
    // SAFETY: `class` and `name` are the live VM's, and the lookup only reads
    // its method tables.
    let method = unsafe { sys::mrb_method_search_vm(mrb.as_ptr(), class, name) };
    (method.as_.bindgen_union_field != 0).then_some(method)
}

fn class_ptr(class: impl ReprValue) -> *mut sys::RClass {
    // SAFETY: every caller passes a class or a module.
    unsafe { sys::mrb_class_ptr_func(class.as_raw()) }
}
