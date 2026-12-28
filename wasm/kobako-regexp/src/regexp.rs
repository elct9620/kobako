//! The guest `Regexp` class — a CDATA carrier over a compiled
//! pattern plus the source and MRI option bits.
//!
//! `Regexp.compile` is the entry a `/.../ ` literal compiles to, so it and
//! `Regexp.new` are singleton methods that build the carrier directly —
//! through a bounded per-invocation cache that lets an identical
//! pattern reuse its compiled engine instead of rebuilding it every time the
//! literal is evaluated. Each successful match refreshes the `$~` / `$1..$9` /
//! `$&` / `` $` `` / `$'` globals, always, as MRI does.
//!
//! This file owns the class surface; the helpers fan out per responsibility:
//! `engine` (the compiled pattern and its searches), `globals` (match-global
//! refresh), `render` (inspect / to_s / escape text), `replace` (owned match
//! spans + replacement expansion).

mod engine;
mod globals;
mod render;
mod replace;

pub(crate) use globals::{Subject, clear_globals, set_span_globals, settle_span_globals};
pub(crate) use replace::{MatchSpan, expand_replacement, matches};

use engine::Engine;

use crate::errors::{argument_error, regexp_error, type_error};
use crate::translate;
use beni::prelude::*;
use beni::typed_data::Obj;
use beni::value::Lazy;
use beni::value::qnil;
use beni::{
    DataType, Error, Integer, IntoValue, Mrb, Proc, Qfalse, Qtrue, RClass, RHash, RString, Symbol,
    TryConvert, TypedData, Value,
};
use lru::LruCache;
use std::cell::RefCell;
use std::num::NonZeroUsize;
use std::sync::Arc;

/// Compiled pattern plus the metadata `#source` / `#options` / `#casefold?`
/// report without an engine getter.
#[derive(Clone)]
#[beni::wrap(class = "Regexp", name = "Kobako::Regexp")]
pub(crate) struct RegexpState {
    engine: Arc<Engine>,
    source: String,
    options: i64,
}

pub(crate) fn read_state(mrb: &Mrb, value: Value) -> Option<&RegexpState> {
    <&RegexpState>::try_convert(value, mrb).ok()
}

/// Per-invocation memoization of compiled patterns, keyed by
/// `(source, options)`. Bounded so it cannot grow without limit within
/// an invocation; held per interpreter, it is freed with the interpreter
/// when the invocation ends.
struct CompileCache {
    entries: RefCell<LruCache<(String, i64), Arc<Engine>>>,
}

static COMPILE_CACHE_TYPE: DataType<CompileCache> = DataType::new(c"Kobako::RegexpCompileCache");

// Written out rather than declared with `#[beni::wrap]`, unlike the pattern
// and the match: the macro prepares each class it names when a gem registers
// its classes, and this one wraps as `Object` — which mruby exempts from the
// data mark, and whose allocator every other object still needs. Its class is
// therefore never registered.
//
// SAFETY: as above, the exemption is what lets the wrap allocate a data
// object rather than raise.
unsafe impl TypedData for CompileCache {
    fn class(mrb: &Mrb) -> RClass {
        mrb.class_object()
    }

    fn data_type() -> &'static DataType<Self> {
        &COMPILE_CACHE_TYPE
    }
}

/// Each interpreter's compile cache, built on its first compile and kept
/// where no guest program can read or overwrite it.
static COMPILE_CACHE: Lazy<Obj<CompileCache>> = Lazy::new(|mrb| mrb.obj_wrap(CompileCache::new()));

impl CompileCache {
    fn new() -> Self {
        Self {
            entries: RefCell::new(LruCache::new(CACHE_CAPACITY)),
        }
    }
}

/// The most compiled patterns one invocation keeps.
const CACHE_CAPACITY: NonZeroUsize = NonZeroUsize::new(64).expect("64 is non-zero");

pub(crate) fn init(mrb: &Mrb) -> Result<(), beni::Error> {
    // RegexpError is the guest exception a bad pattern or a blown
    // backtracking limit raises; the gem owns it as a StandardError subclass.
    mrb.define_error(c"RegexpError", mrb.exception_standard_error())?;

    let cls = mrb.define_class(c"Regexp", mrb.class_object())?;
    RegexpState::register_classes(mrb)?;

    cls.const_set(mrb, c"IGNORECASE", translate::IGNORECASE)?;
    cls.const_set(mrb, c"EXTENDED", translate::EXTENDED)?;
    cls.const_set(mrb, c"MULTILINE", translate::MULTILINE)?;

    cls.define_singleton_method(mrb, c"new", beni::method!(rx_compile, -1))?;
    cls.define_singleton_method(mrb, c"compile", beni::method!(rx_compile, -1))?;
    cls.define_singleton_method(mrb, c"escape", beni::method!(rx_escape, 1))?;
    cls.define_singleton_method(mrb, c"quote", beni::method!(rx_escape, 1))?;
    cls.define_singleton_method(mrb, c"last_match", beni::method!(rx_last_match, -1))?;
    cls.define_singleton_method(mrb, c"last_match=", beni::method!(rx_set_last_match, 1))?;

    cls.define_method(mrb, c"match", beni::method!(rx_match, -1))?;
    cls.define_method(mrb, c"match?", beni::method!(rx_match_p, -1))?;
    cls.define_method(mrb, c"=~", beni::method!(rx_eqtilde, 1))?;
    cls.define_method(mrb, c"===", beni::method!(rx_eqq, 1))?;
    cls.define_method(mrb, c"source", beni::method!(rx_source, 0))?;
    cls.define_method(mrb, c"options", beni::method!(rx_options, 0))?;
    cls.define_method(mrb, c"casefold?", beni::method!(rx_casefold, 0))?;
    cls.define_method(mrb, c"named_captures", beni::method!(rx_named_captures, 0))?;
    cls.define_method(mrb, c"names", beni::method!(rx_names, 0))?;
    cls.define_method(mrb, c"inspect", beni::method!(rx_inspect, 0))?;
    cls.define_method(mrb, c"to_s", beni::method!(rx_to_s, 0))?;
    cls.define_method(mrb, c"==", beni::method!(rx_eq, 1))?;
    cls.define_method(mrb, c"eql?", beni::method!(rx_eq, 1))?;
    cls.define_method(mrb, c"hash", beni::method!(rx_hash, 0))?;
    // A copy carries a clone of the compiled pattern rather than
    // recompiling it; a carrier's payload cannot be replaced after the
    // fact, so the copy is made where it is allocated.
    cls.define_method(
        mrb,
        c"dup",
        beni::method!(<RegexpState as beni::typed_data::Dup>::dup, 0),
    )?;
    cls.define_method(
        mrb,
        c"clone",
        beni::method!(<RegexpState as beni::typed_data::Dup>::clone, -1),
    )?;
    Ok(())
}

fn rx_compile(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    refuse_keywords(mrb, args)?;
    let (pattern, options) = crate::args::one_and_optional(mrb, args)?;
    // A pattern keeps its own source and options; MRI ignores any given
    // alongside.
    if let Some(state) = read_state(mrb, pattern) {
        return compile(mrb, state.source.clone(), state.options);
    }
    let source = to_chars(mrb, RString::try_convert(pattern, mrb)?)?;
    let options = parse_options(mrb, options)?;
    compile(mrb, source, options)
}

/// Keywords reach a method of any arity as a Hash trailing its arguments, and
/// none is known here: a pattern keeps no `timeout:` of its own.
fn refuse_keywords(mrb: &Mrb, args: &[Value]) -> Result<(), Error> {
    let keywords = args.last().and_then(|last| RHash::from_value(*last));
    let Some(keywords) = keywords.filter(|keywords| !keywords.is_empty()) else {
        return Ok(());
    };
    let name: Value = keywords.keys(mrb)?.entry(mrb, 0)?;
    let name: RString = name.funcall(mrb, c"inspect", ())?;
    let name = name.to_string(mrb)?;
    Err(argument_error(mrb, &format!("unknown keyword: {name}")))
}

/// The one construction path, so every pattern goes through the
/// per-invocation compile cache and an identical one reuses its engine.
fn compile(mrb: &Mrb, source: String, options: i64) -> Result<Value, Error> {
    if let Some(engine) = cache_get(mrb, &source, options) {
        return Ok(wrap_regexp(mrb, engine, source, options));
    }
    let translated = translate::pattern(&source, options)
        .map_err(|reason| regexp_error(mrb, &source, &reason))?;
    match Engine::compile(translated) {
        Ok(engine) => {
            let engine = Arc::new(engine);
            cache_put(mrb, source.clone(), options, &engine);
            Ok(wrap_regexp(mrb, engine, source, options))
        }
        Err(error) => Err(regexp_error(mrb, &source, &error.to_string())),
    }
}

fn wrap_regexp(mrb: &Mrb, engine: Arc<Engine>, source: String, options: i64) -> Value {
    mrb.wrap(RegexpState {
        engine,
        source,
        options,
    })
    .as_value()
}

fn cache_get(mrb: &Mrb, source: &str, options: i64) -> Option<Arc<Engine>> {
    mrb.get_inner(&COMPILE_CACHE)
        .entries
        .borrow_mut()
        .get(&(source.to_string(), options))
        .cloned()
}

fn cache_put(mrb: &Mrb, source: String, options: i64, engine: &Arc<Engine>) {
    mrb.get_inner(&COMPILE_CACHE)
        .entries
        .borrow_mut()
        .put((source, options), Arc::clone(engine));
}

/// An Integer is the option bits and a String names them by letter; any
/// other value asks for case-insensitivity by its truth, as in MRI.
fn parse_options(mrb: &Mrb, flags: Option<Value>) -> Result<i64, Error> {
    let Some(value) = flags else {
        return Ok(0);
    };
    if let Some(mask) = Integer::from_value(value) {
        Ok(mask.to_i64(mrb)? & translate::OPTION_MASK)
    } else if RString::from_value(value).is_some() {
        let flags = to_text(mrb, value)?;
        translate::parse_flag_string(&flags)
            .ok_or_else(|| argument_error(mrb, &format!("unknown regexp option: {flags}")))
    } else if value.to_bool() {
        Ok(translate::IGNORECASE)
    } else {
        Ok(0)
    }
}

/// MRI-style: a negative `pos` counts back from the end, and one out of
/// range is no match. A valid offset snaps down to a char boundary so the
/// engine never receives a mid-codepoint offset.
pub(crate) fn resolve_pos(subject: &str, pos: i64) -> Option<usize> {
    let len = i64::try_from(subject.len()).ok()?;
    let pos = if pos < 0 { pos + len } else { pos };
    let mut p = usize::try_from(pos).ok().filter(|&p| p <= subject.len())?;
    while p > 0 && !subject.is_char_boundary(p) {
        p -= 1;
    }
    Some(p)
}

/// A position or limit reads as mruby reads an Integer argument: an Integer,
/// or a Float by its whole part. Anything else raises `TypeError`, and an
/// omitted one is zero.
pub(crate) fn integer_arg(mrb: &Mrb, arg: Option<Value>) -> Result<i64, Error> {
    arg.map_or(Ok(0), |value| i64::try_convert(value, mrb))
}

/// The position is read before the subject, so a nil subject still refuses
/// one that is no Integer, as in CRuby.
fn rx_match(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (arg, pos) = crate::args::one_and_optional(mrb, args)?;
    let block = crate::args::block(mrb)?;
    let pos = integer_arg(mrb, pos)?;
    if arg.is_nil() {
        clear_globals(mrb)?;
        return Ok(qnil().as_value());
    }
    let subject = Subject::new(mrb, string_or_symbol(mrb, arg)?)?;
    let Some(pos) = resolve_pos(&subject, pos) else {
        clear_globals(mrb)?;
        return Ok(qnil().as_value());
    };
    let md = do_match(mrb, self_, &subject, pos)?;
    yield_match(mrb, md, block)
}

/// Mirrors `Regexp#match`'s block form: the block is never called on a miss.
pub(crate) fn yield_match(mrb: &Mrb, md: Value, block: Option<Proc>) -> Result<Value, Error> {
    match block {
        Some(b) if !md.is_nil() => b.call(mrb, [md]),
        _ => Ok(md),
    }
}

fn rx_match_p(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<bool, Error> {
    let (arg, pos) = crate::args::one_and_optional(mrb, args)?;
    let pos = integer_arg(mrb, pos)?;
    if arg.is_nil() {
        return Ok(false);
    }
    let subject = Subject::new(mrb, string_or_symbol(mrb, arg)?)?;
    let Some(pos) = resolve_pos(&subject, pos) else {
        return Ok(false);
    };
    let Some(state) = read_state(mrb, self_) else {
        return Ok(false);
    };
    state
        .engine
        .is_match(&subject, pos)
        .map_err(|error| regexp_error(mrb, &state.source, &error.to_string()))
}

fn rx_eqtilde(mrb: &Mrb, self_: Value, arg: Value) -> Result<Value, Error> {
    if arg.is_nil() {
        clear_globals(mrb)?;
        return Ok(qnil().as_value());
    }
    let subject = Subject::new(mrb, string_or_symbol(mrb, arg)?)?;
    let md = do_match(mrb, self_, &subject, 0)?;
    if md.is_nil() {
        Ok(qnil().as_value())
    } else {
        md.funcall(mrb, c"begin", [0i32.into_value(mrb)])
    }
}

/// Only a String or Symbol is matched; any other subject is simply unequal,
/// while text whose bytes are not UTF-8 is refused as every match refuses it.
fn rx_eqq(mrb: &Mrb, self_: Value, arg: Value) -> Result<bool, Error> {
    if RString::from_value(arg).is_none() && Symbol::from_value(arg).is_none() {
        clear_globals(mrb)?;
        return Ok(false);
    }
    let subject = Subject::new(mrb, string_or_symbol(mrb, arg)?)?;
    Ok(!do_match(mrb, self_, &subject, 0)?.is_nil())
}

fn rx_source(mrb: &Mrb, state: &RegexpState) -> Result<Value, Error> {
    Ok(mrb.str_new(state.source.as_bytes())?.as_value())
}

fn rx_options(mrb: &Mrb, state: &RegexpState) -> Value {
    state.options.into_value(mrb)
}

fn rx_casefold(_mrb: &Mrb, state: &RegexpState) -> bool {
    state.options & translate::IGNORECASE != 0
}

fn rx_named_captures(mrb: &Mrb, state: &RegexpState) -> Result<Value, Error> {
    let map = mrb.hash_new();
    for (name, indexes) in named_groups(state) {
        let array = mrb.ary_new();
        for index in indexes {
            array.push(mrb, index.into_value(mrb))?;
        }
        map.aset(
            mrb,
            mrb.str_new(name.as_bytes())?.as_value(),
            array.as_value(),
        )?;
    }
    Ok(map.as_value())
}

fn rx_names(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let Some(state) = read_state(mrb, self_) else {
        return Ok(qnil().as_value());
    };
    let names = mrb.ary_new();
    for (name, _) in named_groups(state) {
        names.push(mrb, mrb.str_new(name.as_bytes())?.as_value())?;
    }
    Ok(names.as_value())
}

/// A name shared by several groups collects every index, as MRI's
/// `named_captures` does.
fn named_groups(state: &RegexpState) -> Vec<(&str, Vec<usize>)> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (index, name) in state.engine.regex().capture_names().enumerate() {
        let Some(name) = name else { continue };
        match groups.iter_mut().find(|(existing, _)| *existing == name) {
            Some((_, indexes)) => indexes.push(index),
            None => groups.push((name, vec![index])),
        }
    }
    groups
}

fn match_names(state: &RegexpState) -> Vec<(String, Vec<usize>)> {
    named_groups(state)
        .into_iter()
        .map(|(name, indexes)| (name.to_string(), indexes))
        .collect()
}

/// The group a name reads in one match: the last of its groups that took
/// part, or simply its last when none did, as in MRI.
pub(crate) fn group_of_name(indexes: &[usize], took_part: impl Fn(usize) -> bool) -> Option<usize> {
    indexes
        .iter()
        .rev()
        .find(|&&index| took_part(index))
        .or(indexes.last())
        .copied()
}

fn rx_inspect(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let Some(state) = read_state(mrb, self_) else {
        return Ok(qnil().as_value());
    };
    let text = format!(
        "/{}/{}",
        render::expr_str(&state.source),
        render::enabled_flags(state.options)
    );
    Ok(mrb.str_new(text.as_bytes())?.as_value())
}

fn rx_to_s(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let Some(state) = read_state(mrb, self_) else {
        return Ok(qnil().as_value());
    };
    let (options, body) = match render::lift_inline_group(&state.source) {
        Some((enabled, disabled, inner)) => ((state.options | enabled) & !disabled, inner),
        None => (state.options, state.source.as_str()),
    };
    let body = render::expr_str(body);
    let (on, off) = render::on_off_flags(options);
    let text = if off.is_empty() {
        format!("(?{on}:{body})")
    } else {
        format!("(?{on}-{off}:{body})")
    };
    Ok(mrb.str_new(text.as_bytes())?.as_value())
}

fn rx_eq(mrb: &Mrb, self_: Value, arg: Value) -> bool {
    let (Some(this), Some(other)) = (read_state(mrb, self_), read_state(mrb, arg)) else {
        return false;
    };
    this.source == other.source && this.options == other.options
}

/// Equal for two patterns `==` calls equal, so either finds the other's entry
/// in a Hash.
fn rx_hash(mrb: &Mrb, state: &RegexpState) -> Result<Value, Error> {
    let identity = mrb.ary_new();
    identity.push(mrb, mrb.str_new(state.source.as_bytes())?.as_value())?;
    identity.push(mrb, state.options.into_value(mrb))?;
    identity.as_value().funcall(mrb, c"hash", ())
}

/// Read straight from `$~`: MRI keeps the two in lock-step and every match
/// refreshes `$~`, so no separate state is needed. `last_match(group)` answers
/// that capture, as `$~[group]` does, or `nil` with no match.
fn rx_last_match(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 0..=1)?;
    let last_match: Value = mrb.gv_get(c"$~")?;
    match args.first() {
        Some(group) if !last_match.is_nil() => last_match.funcall(mrb, c"[]", [*group]),
        _ => Ok(last_match),
    }
}

/// Refreshes the derived globals too, which assigning `$~` directly cannot:
/// mruby stores it as a plain variable.
fn rx_set_last_match(mrb: &Mrb, _self: Value, value: Value) -> Result<Value, Error> {
    globals::set_last_match(mrb, value)?;
    Ok(value)
}

fn rx_escape(mrb: &Mrb, _self: Value, text: Value) -> Result<Value, Error> {
    Ok(mrb
        .str_new(render::escape_str(&string_or_symbol_text(mrb, text)?).as_bytes())?
        .as_value())
}

/// The `MatchData` of the first match of `regexp` in `subject` from `pos`, or
/// `nil`, either refreshing the match globals.
pub(crate) fn do_match(
    mrb: &Mrb,
    regexp: Value,
    subject: &Subject,
    pos: usize,
) -> Result<Value, Error> {
    let Some(state) = read_state(mrb, regexp) else {
        return Ok(qnil().as_value());
    };
    match state.engine.captures(subject, pos) {
        Ok(Some(captures)) => {
            let count = state.engine.regex().captures_len();
            let groups: Vec<Option<(usize, usize)>> = (0..count)
                .map(|i| captures.get(i).map(|m| (m.start(), m.end())))
                .collect();
            let names = match_names(state);
            globals::finalize(mrb, regexp, subject, groups, names)
        }
        Ok(None) => {
            globals::clear_globals(mrb)?;
            Ok(qnil().as_value())
        }
        Err(error) => Err(regexp_error(mrb, &state.source, &error.to_string())),
    }
}

pub(crate) fn is_regexp(mrb: &Mrb, value: Value) -> bool {
    read_state(mrb, value).is_some()
}

/// Whether CRuby's `literal_split_pattern` splits by `regexp` without
/// matching it: an empty pattern splits every character, and a lone space
/// splits as that String does.
pub(crate) fn splits_as_literal(mrb: &Mrb, regexp: Value) -> bool {
    read_state(mrb, regexp).is_some_and(|state| matches!(state.source.as_str(), "" | " "))
}

/// A `String` pattern compiles as its literal characters, as scanning and
/// substituting read it in MRI.
pub(crate) fn literal_regexp(mrb: &Mrb, arg: Value) -> Result<Value, Error> {
    string_pattern(mrb, arg, |text| render::escape_str(&text))
}

/// A `String` pattern compiles as the pattern it spells, as matching reads
/// it in MRI.
pub(crate) fn spelled_regexp(mrb: &Mrb, arg: Value) -> Result<Value, Error> {
    string_pattern(mrb, arg, |text| text)
}

/// A `Regexp` as it is, a `String` compiled from the source `read` makes of
/// it; anything else is refused.
fn string_pattern(
    mrb: &Mrb,
    arg: Value,
    read: impl FnOnce(String) -> String,
) -> Result<Value, Error> {
    if is_regexp(mrb, arg) {
        return Ok(arg);
    }
    let Some(source) = RString::from_value(arg) else {
        return Err(not_a_pattern(mrb, arg));
    };
    compile(mrb, read(to_chars(mrb, source)?), 0)
}

/// The `TypeError` for a pattern that is neither a `Regexp` nor a
/// `String`, naming `nil`, `true` and `false` by value as mruby's type
/// check does.
fn not_a_pattern(mrb: &Mrb, arg: Value) -> Error {
    let named =
        if arg.is_nil() || Qtrue::from_value(arg).is_some() || Qfalse::from_value(arg).is_some() {
            arg.inspect(mrb)
        } else {
            arg.classname(mrb)
        };
    type_error(
        mrb,
        &format!("wrong argument type {named} (expected Regexp)"),
    )
}

/// The characters of what `obj_as_string` answers.
pub(crate) fn to_text(mrb: &Mrb, val: Value) -> Result<String, Error> {
    to_chars(mrb, obj_as_string(mrb, val)?)
}

/// A String itself, or another value's `to_s`, as MRI renders a value it
/// needs as text; a `to_s` that answers no String gives way to the value's
/// default description, as `rb_obj_as_string` does.
pub(crate) fn obj_as_string(mrb: &Mrb, val: Value) -> Result<RString, Error> {
    if let Some(string) = RString::from_value(val) {
        return Ok(string);
    }
    let text = val.funcall(mrb, c"to_s", ())?;
    match RString::from_value(text) {
        Some(text) => Ok(text),
        None => val.any_to_s(mrb),
    }
}

/// Everything here works over `&str`, so non-UTF-8 bytes are refused rather
/// than read as an empty string, where an empty subject silently matches
/// nothing and an empty pattern silently matches everywhere.
fn to_chars(mrb: &Mrb, string: RString) -> Result<String, Error> {
    string.to_string(mrb).map_err(|_| not_text(mrb))
}

fn not_text(mrb: &Mrb) -> Error {
    argument_error(mrb, "invalid byte sequence in UTF-8")
}

/// The characters of what `string_or_symbol` answers.
pub(crate) fn string_or_symbol_text(mrb: &Mrb, arg: Value) -> Result<String, Error> {
    to_chars(mrb, string_or_symbol(mrb, arg)?)
}

/// A `String` itself or a `Symbol`'s name, as MRI reads a match subject or a
/// text to escape; anything else raises the `TypeError` mruby raises for a
/// value it cannot convert to a String.
fn string_or_symbol(mrb: &Mrb, arg: Value) -> Result<RString, Error> {
    match Symbol::from_value(arg) {
        Some(symbol) => symbol.to_r_string(mrb),
        None => RString::try_convert(arg, mrb),
    }
}
