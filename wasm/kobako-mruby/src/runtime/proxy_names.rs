//! The names `Kobako::Proxy` keeps free for the host.
//!
//! A call on a Service or a Handle reaches the host through
//! `method_missing`, which mruby runs only for a name its lookup finds
//! nowhere. Two kinds of name every object has would hide a Service's:
//!
//! - Kernel's private methods, meant for calls without a receiver. CRuby asks
//!   `method_missing` for a private call on a receiver, where mruby refuses
//!   it at once.
//! - The methods a script gives every object, at its top level, in Object or
//!   Kernel, or through a module, as Builder's `BlankSlate` hides them.
//!
//! The Proxy answers each of them itself: a call an object makes on itself
//! runs the guest's own method, as CRuby lets a private one be called, and
//! any other goes to the host. So `Log.warn` reaches the Service bound as
//! `Log`, and `raise` still raises in a method defined on it. The public
//! names every object had before a script, as `hash`, stay the guest's.

use std::ffi::{CStr, c_int, c_void};
use std::sync::OnceLock;

use beni::method::MethodCAry;
use beni::sys::{self, AsRawId, AsRawValue, FromRawId, FromRawValue};
use beni::{FromValue, Id, IntoId, Module, Mrb, ReprValue, Symbol, Value};

use super::{Registrations, bridges};

/// What the guest had before any script ran.
struct Boot {
    /// Every name a Handle or a Service's constant answers, sorted.
    names: Vec<sys::mrb_sym>,
    /// Module's own method for each of `GIVERS`, in its order.
    natives: Vec<sys::mrb_func_t>,
}

static BOOT: OnceLock<Boot> = OnceLock::new();

/// Module's methods that give a class others without `method_added`, each
/// beside the bridge that takes its place.
const GIVERS: [(&CStr, sys::mrb_func_t); 5] = [
    (c"include", module_give::<0>),
    (c"prepend", module_give::<1>),
    (c"attr_reader", module_give::<2>),
    (c"attr_writer", module_give::<3>),
    (c"attr_accessor", module_give::<4>),
];

/// Keep Kernel's private names free, and each a script gives every object
/// from here on. It runs once every gem is installed, so the names they give
/// are the guest's own.
pub(super) fn keep_free(mrb: &Mrb, registrations: &Registrations) -> Result<(), beni::Error> {
    let kernel = class_ptr(mrb.module_kernel());
    for (name, flags) in methods_of(mrb, kernel) {
        if flags & sys::MRB_METHOD_PRIVATE_FL != 0 {
            free_kernels(mrb, registrations, name, kernel)?;
        }
    }
    for name in [c"send", c"__send__", c"public_send"] {
        let name = name.into_id(mrb)?.as_raw();
        define_native(mrb, proxy_of(mrb, registrations), name, proxy_send)?;
    }
    let handle = class_ptr(mrb.get_inner(registrations.handle_class));
    let mut names = names_from(mrb, handle);
    names.extend(names_from(mrb, constants_class(mrb)));
    names.sort_unstable();
    names.dedup();
    let module = class_ptr(mrb.class_module());
    let mut natives = Vec::with_capacity(GIVERS.len());
    for (name, bridge) in GIVERS {
        let name = name.into_id(mrb)?.as_raw();
        natives.push(native_of(mrb, module, name));
        define_native(mrb, module, name, bridge)?;
    }
    BOOT.get_or_init(|| Boot { names, natives });
    mrb.class_module()
        .define_method(mrb, c"method_added", beni::method!(module_method_added, 1))
}

/// `Module#method_added(name)` C bridge, which mruby calls for each `def`.
fn module_method_added(mrb: &Mrb, self_: Value, name: Symbol) -> Result<(), beni::Error> {
    if !reaches_constants(mrb, class_ptr(self_)) {
        return Ok(());
    }
    free_given(mrb, Id::from(name).as_raw())
}

/// The Module method at `INDEX` of `GIVERS`: mruby's own, and then every name
/// it gave all objects freed. As in `proxy_free_name`, nothing here needs
/// dropping when mruby's raises.
unsafe extern "C" fn module_give<const INDEX: usize>(
    state: *mut sys::mrb_state,
    self_: sys::mrb_value,
) -> sys::mrb_value {
    let boot = BOOT.get().expect("a script runs once `keep_free` answered");
    // SAFETY: mruby calls this with its live state, and its own method reads
    // the arguments from this same frame.
    unsafe {
        let answer = boot.natives[INDEX](state, self_);
        let mrb = Mrb::borrow_raw(&state);
        let free_all = |mrb: &Mrb, self_: Value, _: &[Value]| {
            if reaches_constants(mrb, class_ptr(self_)) {
                for name in names_from(mrb, constants_class(mrb)) {
                    free_given(mrb, name)?;
                }
            }
            Ok::<_, beni::Error>(Value::from_raw(answer))
        };
        MethodCAry::call_handle_error(free_all, mrb, Value::from_raw(self_)).as_raw()
    }
}

/// Free `name`, which a script gave every object, unless one had it before.
fn free_given(mrb: &Mrb, name: sys::mrb_sym) -> Result<(), beni::Error> {
    let boot = BOOT.get().expect("a script runs once `keep_free` answered");
    if boot.names.binary_search(&name).is_ok() {
        return Ok(());
    }
    // SAFETY: a script defines a method only once `Kobako::init` answered.
    let kobako = unsafe { super::Kobako::from_mrb_unchecked(mrb) };
    let proxy = proxy_of(mrb, &kobako.registrations);
    define_native(mrb, proxy, name, proxy_free_name)
}

/// The class of a Service's constant, whose ancestors hold all that every
/// object has.
fn constants_class(mrb: &Mrb) -> *mut sys::RClass {
    class_ptr(mrb.class_object().class(mrb))
}

/// Whether a Service's constant finds the methods of `owner`, a class or a
/// module.
fn reaches_constants(mrb: &Mrb, owner: *mut sys::RClass) -> bool {
    ancestors_of(constants_class(mrb)).any(|class| {
        // SAFETY: a live class; a module stands among the ancestors as a
        // stand-in whose `c` is the module.
        class == owner || unsafe { (*class).tt() == sys::MRB_TT_ICLASS && (*class).c == owner }
    })
}

/// `class` and each it inherits from, the modules' stand-ins included.
fn ancestors_of(class: *mut sys::RClass) -> impl Iterator<Item = *mut sys::RClass> {
    // SAFETY: a live class links to its superclass, or to none.
    std::iter::successors(Some(class), |class| {
        Some(unsafe { (**class).super_ }).filter(|class| !class.is_null())
    })
}

/// Every name an instance of `class` answers.
fn names_from(mrb: &Mrb, class: *mut sys::RClass) -> Vec<sys::mrb_sym> {
    ancestors_of(class)
        .flat_map(|class| methods_of(mrb, class))
        .map(|(name, _)| name)
        .collect()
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
            // Past the Proxy, where each kind of receiver inherits from.
            let mut found_at = match beni::RClass::from_value(Value::from_raw(self_)) {
                Some(_) => constants_class(mrb),
                None => class_ptr(mrb.class_object()),
            };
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

/// The name and flags of each method `owner` defines itself.
fn methods_of(mrb: &Mrb, owner: *mut sys::RClass) -> Vec<(sys::mrb_sym, u32)> {
    unsafe extern "C" fn collect(
        _: *mut sys::mrb_state,
        name: sys::mrb_sym,
        method: sys::mrb_method_t,
        methods: *mut c_void,
    ) -> c_int {
        // SAFETY: `methods` is the Vec `mrb_mt_foreach` below was handed.
        unsafe { (*methods.cast::<Vec<(sys::mrb_sym, u32)>>()).push((name, method.flags)) };
        0
    }
    let mut methods = Vec::<(sys::mrb_sym, u32)>::new();
    // SAFETY: `owner` is a class of this live VM, and `collect` changes no
    // method while mruby goes through them.
    unsafe {
        sys::mrb_mt_foreach(
            mrb.as_ptr(),
            owner,
            Some(collect),
            (&raw mut methods).cast::<c_void>(),
        );
    }
    methods
}

/// Free `name`, one Kernel keeps private, where Kernel's method is what both
/// kinds of proxy, a Handle and a Service's constant, find under it. One a
/// nearer class defines, as the Proxy's own `method_missing`, is the guest's
/// to keep.
fn free_kernels(
    mrb: &Mrb,
    registrations: &Registrations,
    name: sys::mrb_sym,
    kernel: *mut sys::RClass,
) -> Result<(), beni::Error> {
    let handle = class_ptr(mrb.get_inner(registrations.handle_class));
    let is_kernels = |mut found_at| {
        method_found(mrb, &mut found_at, name).is_some()
            // SAFETY: the lookup answered a class of the live VM, or a
            // module's stand-in, whose `c` is the module.
            && unsafe { (*found_at).c } == kernel
    };
    if !(is_kernels(handle) && is_kernels(constants_class(mrb))) {
        return Ok(());
    }
    define_native(mrb, proxy_of(mrb, registrations), name, proxy_free_name)
}

fn define_native(
    mrb: &Mrb,
    owner: *mut sys::RClass,
    name: sys::mrb_sym,
    method: sys::mrb_func_t,
) -> Result<(), beni::Error> {
    /// `MRB_ARGS_ANY()`, which the bindings leave out as a macro.
    const ARGS_ANY: sys::mrb_aspec = 1 << 12;
    sys::protect(mrb, |mrb| {
        // SAFETY: `owner` and `name` are this live VM's.
        unsafe { sys::mrb_define_method_id(mrb.as_ptr(), owner, name, method, ARGS_ANY) };
        beni::value::qnil().as_value()
    })
    .map(|_| ())
}

/// The C function `owner` runs for `name`.
fn native_of(mrb: &Mrb, owner: *mut sys::RClass, name: sys::mrb_sym) -> sys::mrb_func_t {
    let method = method_found(mrb, &mut { owner }, name)
        .filter(|method| method.flags & sys::MRB_METHOD_FUNC_FL != 0)
        .expect("mruby writes Module's own methods in C");
    // SAFETY: the flag says the method holds a function.
    unsafe { *method.as_.func.as_ref() }
}

fn proxy_of(mrb: &Mrb, registrations: &Registrations) -> *mut sys::RClass {
    class_ptr(mrb.get_inner(registrations.proxy_module))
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
