//! The Ruby gem's native half. Each Context's module registers the Ruby
//! constants it answers for; the helpers every module shares sit beside
//! them.

use magnus::rb_sys::AsRawValue;
use magnus::{
    Error, RClass, RModule, RString, Ruby, Symbol, TryConvert, TypedData, Value, prelude::*,
};

mod caller;
mod codec;
mod current;
mod egress;
mod errors;
mod filesystem;
mod fork;
mod gvl;
mod handoff;
mod network;
mod park;
mod pinned_value;
mod run;
mod runtime;
mod spin;
#[cfg(test)]
mod testing;
mod waiting;
mod wire;

// Native memory a Ruby object owns, as a Tmpfs's files, goes only when Ruby
// collects that object, so Ruby's GC must count it to know when to collect.
// Every allocation reports its size, from any thread; what a run or the
// process frees on its own nets out.
rb_sys::set_global_tracking_allocator!();

#[magnus::init]
fn init(ruby: &Ruby) -> Result<(), Error> {
    let kobako = ruby.define_module("Kobako")?;
    // This extension is the only frontend in its process, so the first
    // registration is the one that stands.
    let _ = kobako_runtime::sched::register_parker(Box::new(park::RubyThreads));
    park::register();
    caller::register(kobako)?;
    fork::register(kobako)?;
    runtime::register(ruby, kobako)?;
    filesystem::register(ruby, kobako)?;
    egress::register(ruby, kobako)?;
    network::register(kobako)?;
    wire::register(kobako)?;
    codec::register(kobako)?;
    Ok(())
}

/// The one place the boundary borrows an RString's bytes: the borrow lasts
/// only while `read` runs, and each caller only copies or reads the bytes,
/// never calling into Ruby, so nothing can move or change the RString
/// meanwhile.
fn with_bytes<T>(s: RString, read: impl FnOnce(&[u8]) -> T) -> T {
    // SAFETY: see item doc.
    read(unsafe { s.as_slice() })
}

/// An RString's bytes, copied out.
fn to_bytes(s: RString) -> Vec<u8> {
    with_bytes(s, <[u8]>::to_vec)
}

/// An RString's bytes, copied once into what holds them next.
fn copy_into<T: for<'a> From<&'a [u8]>>(s: RString) -> T {
    with_bytes(s, |bytes| T::from(bytes))
}

/// An RString's bytes, copied once after what `message` already holds.
fn append_to(s: RString, message: &mut Vec<u8>) {
    with_bytes(s, |bytes| message.extend_from_slice(bytes));
}

/// Defines the class `name` beneath `under` that the wrapped type `T`
/// names, and looks `T`'s class up now. magnus otherwise looks it up the
/// first time an object of it is wrapped, through a Ruby call it unwraps,
/// so an interrupt still pending at that moment would panic; every wrapped
/// class is defined here so no first wrap is left to look one up.
fn define_wrapped<T: TypedData>(ruby: &Ruby, under: RModule, name: &str) -> Result<RClass, Error> {
    define_wrapped_subclass::<T>(ruby, under, name, ruby.class_object())
}

/// Defines the class `name` beneath `under`, a subclass of `superclass`,
/// that the wrapped type `T` names, as `define_wrapped` does.
fn define_wrapped_subclass<T: TypedData>(
    ruby: &Ruby,
    under: impl magnus::Module,
    name: &str,
    superclass: RClass,
) -> Result<RClass, Error> {
    let class = under.define_class(name, superclass)?;
    if T::class(ruby).as_raw() != class.as_raw() {
        return Err(Error::new(
            ruby.exception_runtime_error(),
            format!("{name} is not the class its wrapped type names"),
        ));
    }
    Ok(class)
}

/// The constant `path` names beneath `Kobako`. `lib/kobako` defines each
/// one the ext reads before the ext reads it, so a missing one is a wiring
/// bug and the `unwrap` fails fast.
fn constant_by_path<T: TryConvert>(ruby: &Ruby, path: &[&str]) -> T {
    let kobako: RModule = ruby.class_object().const_get("Kobako").unwrap();
    let (name, modules) = path.split_last().expect("a path names a constant");
    let owner = modules
        .iter()
        .fold(kobako, |owner, module| owner.const_get(*module).unwrap());
    owner.const_get(*name).unwrap()
}

/// The name of `value` when it is a Symbol, so each choice an option or a
/// field names is read the same way.
fn symbol_name_of(value: Value) -> Result<Option<String>, Error> {
    Symbol::from_value(value)
        .map(|symbol| symbol.name().map(|name| name.into_owned()))
        .transpose()
}

/// The value `table` names `name`.
fn value_by_name<T: Copy>(table: &[(T, &str)], name: &str) -> Option<T> {
    table
        .iter()
        .find(|(_, spelling)| *spelling == name)
        .map(|(value, _)| *value)
}

/// The name `table` gives `value`.
fn name_of<T: PartialEq>(table: &[(T, &'static str)], value: &T) -> Option<&'static str> {
    table
        .iter()
        .find(|(entry, _)| entry == value)
        .map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use rb_sys_test_helpers::ruby_test;

    use super::*;

    #[magnus::wrap(class = "Kobako::Probe")]
    struct Probe;

    /// Whether a `Probe` wraps on a `Thread` back in Ruby with an interrupt
    /// pending, which is run afterwards so it ends with the `Thread`.
    fn wraps_with_an_interrupt_pending(ruby: &Ruby) -> bool {
        testing::leave_the_gvl();
        let wrapped = catch_unwind(AssertUnwindSafe(|| {
            ruby.obj_wrap(Probe);
        }));
        let _ = ruby.thread_check_ints();
        wrapped.is_ok()
    }

    #[ruby_test]
    fn a_wrapped_object_is_made_with_an_interrupt_pending() {
        let ruby = Ruby::get().unwrap();
        define_wrapped::<Probe>(&ruby, testing::kobako(&ruby), "Probe").unwrap();
        let wrapped = testing::interrupted_at(
            &ruby,
            &testing::OUTSIDE_THE_GVL,
            wraps_with_an_interrupt_pending,
        )
        .and_then(bool::try_convert);
        assert_eq!(
            wrapped.ok(),
            Some(true),
            "the first object of a class defined through define_wrapped must wrap on a Thread \
             holding a pending Thread#raise, with no Ruby call left to raise it"
        );
    }
}
