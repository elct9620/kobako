//! The guest `MatchData` class — a CDATA carrier over an owned snapshot
//! of one match.
//!
//! The snapshot keeps each group's byte range, so no accessor borrows the
//! engine's `Captures` (which borrows the subject). Offsets and slices are
//! byte-based, as fancy-regex reports them. The subject and the originating
//! `Regexp` are held as ivars so the mruby GC keeps them alive; the subject's
//! bytes are the ones the matched String holds, not a copy.

use crate::errors::{index_error, no_method_error, undefined_group_name};
use crate::regexp;
use beni::prelude::*;
use beni::typed_data::Obj;
use beni::value::qnil;
use beni::{
    Error, Integer, IntoValue, Mrb, RArray, RHash, RString, Symbol, TryConvert, TypedData, Value,
};
use core::ffi::CStr;

/// The String matched against. A name with no `@` is one no script reads,
/// so none can change it under the group ranges.
const SUBJECT: &CStr = c"__subject__";

/// Owned snapshot of one successful match.
#[derive(Clone)]
#[beni::wrap(class = "MatchData", name = "Kobako::MatchData")]
pub(crate) struct MatchState {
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

/// The snapshot and the subject of `value`, or `None` for one that is no
/// `MatchData`.
pub(crate) fn read(mrb: &Mrb, value: Value) -> Result<Option<(Obj<MatchState>, RString)>, Error> {
    match Obj::<MatchState>::try_convert(value, mrb) {
        Ok(md) => Ok(Some((md, subject_of(mrb, md)?))),
        Err(_) => Ok(None),
    }
}

/// `subject` must be a String no script holds, so nothing changes it under
/// the ranges in `state`.
pub(crate) fn build(
    mrb: &Mrb,
    regexp: Value,
    subject: RString,
    state: MatchState,
) -> Result<Value, Error> {
    let md = mrb.wrap(state);
    md.ivar_set(mrb, c"@regexp", regexp)?;
    md.ivar_set(mrb, SUBJECT, subject.as_value())?;
    Ok(md.as_value())
}

fn subject_of(mrb: &Mrb, md: Obj<MatchState>) -> Result<RString, Error> {
    md.ivar_get(mrb, SUBJECT)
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
    cls.define_method(mrb, c"inspect", beni::method!(md_inspect, 0))?;
    cls.define_method(mrb, c"==", beni::method!(md_eq, 1))?;
    cls.define_method(mrb, c"eql?", beni::method!(md_eq, 1))?;
    cls.define_method(mrb, c"hash", beni::method!(md_hash, 0))?;
    // A copy carries a clone of the match snapshot; a carrier's payload
    // cannot be replaced after the fact, so the copy is made where it is
    // allocated. `dup` carries the ivars across itself, since a fresh
    // carrier starts with none.
    cls.define_method(mrb, c"dup", beni::method!(md_dup, 0))?;
    cls.define_method(
        mrb,
        c"clone",
        beni::method!(<MatchState as beni::typed_data::Dup>::clone, -1),
    )?;
    Ok(())
}

/// The ivars are copied so the duplicate still names its pattern and reads
/// its subject. Unlike `clone` it carries no frozen state, as mruby's own
/// `dup` does not.
fn md_dup(mrb: &Mrb, rb_self: Obj<MatchState>) -> Result<Obj<MatchState>, Error> {
    let copy = mrb.obj_wrap((*rb_self).clone());
    for name in [c"@regexp", SUBJECT] {
        copy.ivar_set(mrb, name, rb_self.ivar_get::<_, Value>(mrb, name)?)?;
    }
    Ok(copy)
}

/// A `MatchData` only ever arises from a match, so direct construction
/// raises `NoMethodError`.
fn md_new_forbidden(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    Err(no_method_error(mrb, "undefined method 'new' for MatchData"))
}

/// A group's text, as a String of its own, so one kept past its match does
/// not keep the whole subject.
fn group_str(mrb: &Mrb, md: Obj<MatchState>, index: usize) -> Result<Value, Error> {
    let Some((begin, end)) = md.groups.get(index).copied().flatten() else {
        return Ok(qnil().as_value());
    };
    let subject = subject_of(mrb, md)?;
    // SAFETY: `md` keeps the subject alive and no script holds it, so its
    // buffer stays put while `str_new` copies the group out.
    let bytes = unsafe { subject.as_slice(mrb) };
    Ok(mrb
        .str_new(bytes.get(begin..end).unwrap_or_default())?
        .as_value())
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
fn md_aref(mrb: &Mrb, md: Obj<MatchState>, args: &[Value]) -> Result<Value, Error> {
    let array = to_a(mrb, md)?.as_value();
    if let [arg] = args
        && let Some(index) = numeric_index(mrb, &md, *arg)?
    {
        let from_end = usize::try_from(i64::try_convert(index, mrb)?.saturating_neg());
        if from_end.is_ok_and(|back| back > 0 && back >= md.groups.len()) {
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

/// The byte range `str[regexp, group] = x` replaces. A negative index counts
/// back over the groups and never reaches the whole match, as in MRI's
/// `rb_str_subpat_set`.
pub(crate) fn span_to_replace(
    mrb: &Mrb,
    state: &MatchState,
    group: Value,
) -> Result<(usize, usize), Error> {
    let index = i64::try_convert(numeric_index(mrb, state, group)?.unwrap_or(group), mrb)?;
    let count = i64::try_from(state.groups.len()).unwrap_or(i64::MAX);
    let from_start = if index < 0 && index + count > 0 {
        index + count
    } else {
        index
    };
    let span = usize::try_from(from_start)
        .ok()
        .and_then(|at| state.groups.get(at))
        .ok_or_else(|| index_error(mrb, &format!("index {index} out of regexp")))?;
    span.ok_or_else(|| index_error(mrb, &format!("regexp group {from_start} not matched")))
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

fn md_captures(mrb: &Mrb, md: Obj<MatchState>) -> Result<Value, Error> {
    let captures = mrb.ary_new();
    for index in 1..md.groups.len() {
        captures.push(mrb, group_str(mrb, md, index)?)?;
    }
    Ok(captures.as_value())
}

fn md_named_captures(mrb: &Mrb, md: Obj<MatchState>, args: &[Value]) -> Result<Value, Error> {
    let symbolize = symbolize_names_requested(mrb, args)?;
    let map = mrb.hash_new();
    for (name, indexes) in &md.names {
        let key = mrb.str_new(name.as_bytes())?.as_value();
        let key = if symbolize {
            key.funcall(mrb, c"to_sym", ())?
        } else {
            key
        };
        let value = match md.group_of(indexes) {
            Some(index) => group_str(mrb, md, index)?,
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

fn md_pre_match(mrb: &Mrb, md: Obj<MatchState>) -> Result<Option<RString>, Error> {
    let whole = md.groups.first().copied().flatten();
    cut(mrb, md, 0, whole.map_or(0, |(begin, _)| begin))
}

fn md_post_match(mrb: &Mrb, md: Obj<MatchState>) -> Result<Option<RString>, Error> {
    let whole = md.groups.first().copied().flatten();
    cut(mrb, md, whole.map_or(0, |(_, end)| end), usize::MAX)
}

fn md_string(mrb: &Mrb, md: Obj<MatchState>) -> Result<Option<RString>, Error> {
    cut(mrb, md, 0, usize::MAX)
}

/// The subject's bytes from `start`, `len` of them or as many as there are,
/// in a String that shares them rather than copying.
fn cut(mrb: &Mrb, md: Obj<MatchState>, start: usize, len: usize) -> Result<Option<RString>, Error> {
    let start = isize::try_from(start).unwrap_or(isize::MAX);
    Ok(subject_of(mrb, md)?.substr(mrb, start, len))
}

fn md_regexp(mrb: &Mrb, rb_self: Obj<MatchState>) -> Result<Value, Error> {
    rb_self.ivar_get(mrb, c"@regexp")
}

fn md_to_a(mrb: &Mrb, md: Obj<MatchState>) -> Result<Value, Error> {
    Ok(to_a(mrb, md)?.as_value())
}

fn to_a(mrb: &Mrb, md: Obj<MatchState>) -> Result<RArray, Error> {
    let all = mrb.ary_new();
    for index in 0..md.groups.len() {
        all.push(mrb, group_str(mrb, md, index)?)?;
    }
    Ok(all)
}

fn md_to_s(mrb: &Mrb, md: Obj<MatchState>) -> Result<Value, Error> {
    group_str(mrb, md, 0)
}

/// Each group beside the name it was captured by, or its number, as MRI's
/// `match_inspect` writes them.
fn md_inspect(mrb: &Mrb, md: Obj<MatchState>) -> Result<Value, Error> {
    let mut text = String::from("#<MatchData");
    for index in 0..md.groups.len() {
        let name = md
            .names
            .iter()
            .find(|(_, indexes)| indexes.contains(&index))
            .map(|(name, _)| name.as_str());
        text.push(' ');
        match (index, name) {
            (0, _) => {}
            (_, Some(name)) => text.extend([name, ":"]),
            (_, None) => text.extend([index.to_string().as_str(), ":"]),
        }
        let group: RString = group_str(mrb, md, index)?.funcall(mrb, c"inspect", ())?;
        text.push_str(&group.to_string(mrb)?);
    }
    text.push('>');
    Ok(mrb.str_new(text.as_bytes())?.as_value())
}

/// Equal for the same groups of equal text by equal patterns, as MRI's
/// `match_equal` compares two.
fn md_eq(mrb: &Mrb, md: Obj<MatchState>, other: Value) -> Result<bool, Error> {
    let Some((other, subject)) = read(mrb, other)? else {
        return Ok(false);
    };
    if md.groups != other.groups {
        return Ok(false);
    }
    let same_text = subject_of(mrb, md)?.funcall(mrb, c"==", (subject,))?;
    Ok(same_text && md_regexp(mrb, md)?.funcall(mrb, c"==", (md_regexp(mrb, other)?,))?)
}

/// Equal for two matches `==` calls equal, so either finds the other's entry
/// in a Hash.
fn md_hash(mrb: &Mrb, md: Obj<MatchState>) -> Result<Value, Error> {
    let identity = mrb.ary_new();
    identity.push(mrb, subject_of(mrb, md)?.as_value())?;
    identity.push(mrb, md_regexp(mrb, md)?)?;
    for group in &md.groups {
        let (begin, end) = group.map_or((-1, -1), |(begin, end)| {
            (begin.cast_signed(), end.cast_signed())
        });
        identity.push(mrb, begin.into_value(mrb))?;
        identity.push(mrb, end.into_value(mrb))?;
    }
    identity.as_value().funcall(mrb, c"hash", ())
}
