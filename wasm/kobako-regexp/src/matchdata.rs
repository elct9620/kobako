//! The guest `MatchData` class — a CDATA carrier over an owned snapshot
//! of one match.
//!
//! The snapshot keeps the subject string plus each group's byte range, so
//! every accessor answers from owned Rust data without borrowing the
//! engine's `Captures` (which borrows the subject). Offsets and slices are
//! byte-based, as fancy-regex reports them. The originating
//! `Regexp` is held as the `@regexp` ivar so the mruby GC keeps it alive.

use crate::errors::{index_error, no_method_error, undefined_group_name};
use crate::regexp;
use beni::prelude::*;
use beni::typed_data::Obj;
use beni::value::qnil;
use beni::{
    Error, Integer, IntoValue, Mrb, RArray, RHash, RString, Symbol, TryConvert, TypedData, Value,
};
use std::sync::Arc;

/// Owned snapshot of one successful match.
#[derive(Clone)]
#[beni::wrap(class = "MatchData", name = "Kobako::MatchData")]
pub(crate) struct MatchState {
    /// The string the pattern matched against, shared with every other match
    /// one method found in it.
    pub subject: Arc<String>,
    /// Byte `(start, end)` of each group; index 0 is the whole match,
    /// `None` for a group that did not participate.
    pub groups: Vec<Option<(usize, usize)>>,
    /// Each capture name with its group indexes, in declaration order.
    pub names: Vec<(String, Vec<usize>)>,
}

impl MatchState {
    fn group_of(&self, indexes: &[usize]) -> Option<usize> {
        regexp::group_of_name(indexes, |index| {
            self.groups.get(index).is_some_and(Option::is_some)
        })
    }
}

pub(crate) fn read_state(mrb: &Mrb, value: Value) -> Option<&MatchState> {
    <&MatchState>::try_convert(value, mrb).ok()
}

/// `regexp` is kept as the `@regexp` ivar so the GC keeps the originating
/// pattern reachable.
pub(crate) fn build(mrb: &Mrb, regexp: Value, state: MatchState) -> Value {
    let md = mrb.wrap(state);
    // Fresh MatchData, never frozen — storing `@regexp` cannot raise.
    let _ = md.ivar_set(mrb, c"@regexp", regexp);
    md.as_value()
}

pub(crate) fn init(mrb: &Mrb) -> Result<(), beni::Error> {
    let cls = mrb.define_class(c"MatchData", mrb.class_object())?;
    MatchState::register_classes(mrb)?;
    cls.define_singleton_method(mrb, c"new", beni::method!(md_new_forbidden, -1))?;
    cls.define_method(mrb, c"[]", beni::method!(md_aref, -1))?;
    cls.define_method(mrb, c"begin", beni::method!(md_begin, 1))?;
    cls.define_method(mrb, c"end", beni::method!(md_end, 1))?;
    cls.define_method(mrb, c"offset", beni::method!(md_offset, 1))?;
    cls.define_method(mrb, c"captures", beni::method!(md_captures, 0))?;
    cls.define_method(mrb, c"named_captures", beni::method!(md_named_captures, -1))?;
    cls.define_method(mrb, c"names", beni::method!(md_names, 0))?;
    cls.define_method(mrb, c"size", beni::method!(md_size, 0))?;
    cls.define_method(mrb, c"length", beni::method!(md_size, 0))?;
    cls.define_method(mrb, c"pre_match", beni::method!(md_pre_match, 0))?;
    cls.define_method(mrb, c"post_match", beni::method!(md_post_match, 0))?;
    cls.define_method(mrb, c"string", beni::method!(md_string, 0))?;
    cls.define_method(mrb, c"regexp", beni::method!(md_regexp, 0))?;
    cls.define_method(mrb, c"to_a", beni::method!(md_to_a, 0))?;
    cls.define_method(mrb, c"to_s", beni::method!(md_to_s, 0))?;
    // A copy carries a clone of the match snapshot; a carrier's payload
    // cannot be replaced after the fact, so the copy is made where it is
    // allocated. `dup` carries `@regexp` across itself, since a fresh
    // carrier starts with no instance variables.
    cls.define_method(mrb, c"dup", beni::method!(md_dup, 0))?;
    cls.define_method(
        mrb,
        c"clone",
        beni::method!(<MatchState as beni::typed_data::Dup>::clone, -1),
    )?;
    Ok(())
}

/// `@regexp` is copied so the duplicate still names its pattern. Unlike
/// `clone` it carries no frozen state, as mruby's own `dup` does not.
fn md_dup(mrb: &Mrb, rb_self: Obj<MatchState>) -> Result<Obj<MatchState>, Error> {
    let copy = mrb.obj_wrap((*rb_self).clone());
    copy.ivar_set(
        mrb,
        c"@regexp",
        rb_self.ivar_get::<_, Value>(mrb, c"@regexp")?,
    )?;
    Ok(copy)
}

/// A `MatchData` only ever arises from a match, so direct construction
/// raises `NoMethodError`.
fn md_new_forbidden(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    Err(no_method_error(mrb, "undefined method 'new' for MatchData"))
}

fn group_str(mrb: &Mrb, state: &MatchState, index: usize) -> Result<Value, Error> {
    Ok(match state.groups.get(index).copied().flatten() {
        Some((begin, end)) => mrb
            .str_new(&state.subject.as_bytes()[begin..end])?
            .as_value(),
        None => qnil().as_value(),
    })
}

/// The Integer index `arg` names: an Integer as itself, a capture name as
/// its group's number. An undefined capture name raises IndexError; an
/// argument that is neither index nor name (e.g. a Range) yields `None`, so
/// the caller delegates to `Array#[]` on the group list.
fn numeric_index(mrb: &Mrb, state: &MatchState, arg: Value) -> Result<Option<Value>, Error> {
    if Integer::from_value(arg).is_some_and(|n| n.to_i64(mrb).is_ok()) {
        return Ok(Some(arg));
    }
    if Symbol::from_value(arg).is_some() || RString::from_value(arg).is_some() {
        let name = regexp::string_or_symbol_text(mrb, arg)?;
        let index = state
            .names
            .iter()
            .find(|(n, _)| *n == name)
            .and_then(|(_, indexes)| state.group_of(indexes));
        let Some(index) = index else {
            return Err(undefined_group_name(mrb, &name));
        };
        return Ok(Some(index.into_value(mrb)));
    }
    Ok(None)
}

/// Slicing mirrors `Array#[]` over `#to_a`, but for a lone negative index:
/// that one counts back over the groups and never reaches the whole match, as
/// in MRI.
fn md_aref(mrb: &Mrb, state: &MatchState, args: &[Value]) -> Result<Value, Error> {
    let array = to_a(mrb, state)?.as_value();
    if let [arg] = args
        && let Some(index) = numeric_index(mrb, state, *arg)?
    {
        let from_end = usize::try_from(i64::try_convert(index, mrb)?.saturating_neg());
        if from_end.is_ok_and(|back| back > 0 && back >= state.groups.len()) {
            return Ok(qnil().as_value());
        }
        return array.funcall(mrb, c"[]", [index]);
    }
    array.funcall(mrb, c"[]", args)
}

/// An index past the group count, a negative index, or an undefined capture
/// name raises IndexError, as MRI's bounds check does; any
/// other value converts to an Integer as MRI converts it, or raises.
fn group_at(mrb: &Mrb, state: &MatchState, arg: Value) -> Result<Option<(usize, usize)>, Error> {
    let index = i64::try_convert(numeric_index(mrb, state, arg)?.unwrap_or(arg), mrb)?;
    usize::try_from(index)
        .ok()
        .and_then(|at| state.groups.get(at).copied())
        .ok_or_else(|| index_error(mrb, &format!("index {index} out of matches")))
}

fn md_begin(mrb: &Mrb, state: &MatchState, arg: Value) -> Result<Value, Error> {
    Ok(match group_at(mrb, state, arg)? {
        Some((begin, _)) => begin.into_value(mrb),
        None => qnil().as_value(),
    })
}

fn md_end(mrb: &Mrb, state: &MatchState, arg: Value) -> Result<Value, Error> {
    Ok(match group_at(mrb, state, arg)? {
        Some((_, end)) => end.into_value(mrb),
        None => qnil().as_value(),
    })
}

fn md_offset(mrb: &Mrb, state: &MatchState, arg: Value) -> Result<Value, Error> {
    let pair = mrb.ary_new();
    match group_at(mrb, state, arg)? {
        Some((begin, end)) => {
            pair.push(mrb, begin.into_value(mrb))?;
            pair.push(mrb, end.into_value(mrb))?;
        }
        None => {
            pair.push(mrb, qnil().as_value())?;
            pair.push(mrb, qnil().as_value())?;
        }
    }
    Ok(pair.as_value())
}

fn md_captures(mrb: &Mrb, state: &MatchState) -> Result<Value, Error> {
    let captures = mrb.ary_new();
    for index in 1..state.groups.len() {
        captures.push(mrb, group_str(mrb, state, index)?)?;
    }
    Ok(captures.as_value())
}

fn md_named_captures(mrb: &Mrb, state: &MatchState, args: &[Value]) -> Result<Value, Error> {
    let symbolize = symbolize_names_requested(mrb, args)?;
    let map = mrb.hash_new();
    for (name, indexes) in &state.names {
        let key = mrb.str_new(name.as_bytes())?.as_value();
        let key = if symbolize {
            key.funcall(mrb, c"to_sym", ())?
        } else {
            key
        };
        let value = match state.group_of(indexes) {
            Some(index) => group_str(mrb, state, index)?,
            None => qnil().as_value(),
        };
        map.aset(mrb, key, value)?;
    }
    Ok(map.as_value())
}

/// mruby passes the keyword as a trailing option Hash.
fn symbolize_names_requested(mrb: &Mrb, args: &[Value]) -> Result<bool, Error> {
    let Some(options) = args
        .last()
        .copied()
        .filter(|arg| RHash::from_value(*arg).is_some())
    else {
        return Ok(false);
    };
    let key = mrb
        .str_new_static(b"symbolize_names")
        .as_value()
        .funcall::<_, _, Value>(mrb, c"to_sym", ())?;
    options.funcall(mrb, c"[]", [key])
}

fn md_names(mrb: &Mrb, state: &MatchState) -> Result<Value, Error> {
    let names = mrb.ary_new();
    for (name, _) in &state.names {
        names.push(mrb, mrb.str_new(name.as_bytes())?.as_value())?;
    }
    Ok(names.as_value())
}

fn md_size(mrb: &Mrb, state: &MatchState) -> Value {
    state.groups.len().into_value(mrb)
}

fn md_pre_match(mrb: &Mrb, state: &MatchState) -> Result<Value, Error> {
    Ok(match state.groups.first().copied().flatten() {
        Some((begin, _)) => mrb.str_new(&state.subject.as_bytes()[..begin])?.as_value(),
        None => mrb.str_new_static(b"").as_value(),
    })
}

fn md_post_match(mrb: &Mrb, state: &MatchState) -> Result<Value, Error> {
    Ok(match state.groups.first().copied().flatten() {
        Some((_, end)) => mrb.str_new(&state.subject.as_bytes()[end..])?.as_value(),
        None => mrb.str_new_static(b"").as_value(),
    })
}

fn md_string(mrb: &Mrb, state: &MatchState) -> Result<Value, Error> {
    Ok(mrb.str_new(state.subject.as_bytes())?.as_value())
}

fn md_regexp(mrb: &Mrb, rb_self: Obj<MatchState>) -> Result<Value, Error> {
    rb_self.ivar_get(mrb, c"@regexp")
}

fn md_to_a(mrb: &Mrb, state: &MatchState) -> Result<Value, Error> {
    Ok(to_a(mrb, state)?.as_value())
}

fn to_a(mrb: &Mrb, state: &MatchState) -> Result<RArray, Error> {
    let all = mrb.ary_new();
    for index in 0..state.groups.len() {
        all.push(mrb, group_str(mrb, state, index)?)?;
    }
    Ok(all)
}

fn md_to_s(mrb: &Mrb, state: &MatchState) -> Result<Value, Error> {
    group_str(mrb, state, 0)
}
