//! String ⇄ Regexp integration — the `String` methods that
//! take a regexp pattern, routed through the engine.
//!
//! `=~` / `match` / `match?` / `gsub` / `sub` / `scan`, and the `!` forms of
//! the two that substitute, are defined outright
//! (a String pattern compiles through `Regexp`). `[]` / `[]=` / `slice` /
//! `slice!` / `index` / `split` keep their non-regexp behaviour by delegating
//! back to the preserved core methods whenever the argument is not a `Regexp`.

use crate::errors::{index_error, type_error};
use crate::matchdata;
use crate::regexp::{self, Subject};
use beni::prelude::*;
use beni::value::qnil;
use beni::{Error, Integer, IntoValue, Mrb, Proc, RArray, RHash, RString, TryConvert, Value};
use core::ffi::CStr;

pub(crate) fn init(mrb: &Mrb) -> Result<(), beni::Error> {
    let cls = mrb.class_get(c"String")?;
    // Preserve each core method under a private `__kobako_`-prefixed alias
    // before overriding it, so the non-Regexp dispatch path can delegate
    // back to the original while guest code cannot call the alias.
    const ALIASES: [(&CStr, &CStr); 4] = [
        (c"__kobako_aref", c"[]"),
        (c"__kobako_aset", c"[]="),
        (c"__kobako_index", c"index"),
        (c"__kobako_split", c"split"),
    ];
    let mut names = Vec::with_capacity(ALIASES.len());
    for (alias, original) in ALIASES {
        cls.define_alias(mrb, alias, original)?;
        names.push(mrb.intern_static(alias)?.into_value(mrb));
    }
    cls.as_value()
        .funcall::<_, _, Value>(mrb, c"private", names.as_slice())?;

    cls.define_method(mrb, c"=~", beni::method!(str_eqtilde, 1))?;
    cls.define_method(mrb, c"match", beni::method!(str_match, -1))?;
    cls.define_method(mrb, c"match?", beni::method!(str_match_p, -1))?;
    cls.define_method(mrb, c"scan", beni::method!(str_scan, 1))?;
    cls.define_method(mrb, c"gsub", beni::method!(str_gsub, -1))?;
    cls.define_method(mrb, c"sub", beni::method!(str_sub, -1))?;
    cls.define_method(mrb, c"gsub!", beni::method!(str_gsub_bang, -1))?;
    cls.define_method(mrb, c"sub!", beni::method!(str_sub_bang, -1))?;
    cls.define_method(mrb, c"split", beni::method!(str_split, -1))?;
    cls.define_method(mrb, c"index", beni::method!(str_index, -1))?;
    cls.define_method(mrb, c"[]", beni::method!(str_aref, -1))?;
    cls.define_method(mrb, c"slice", beni::method!(str_aref, -1))?;
    cls.define_method(mrb, c"[]=", beni::method!(str_aset, -1))?;
    cls.define_method(mrb, c"slice!", beni::method!(str_slice_bang, -1))?;
    Ok(())
}

/// `String#=~` (MRI semantics): a `String` operand is a type error (a literal
/// is not a pattern), and any other operand is asked to match through its own
/// `=~`, so a `Regexp` matches, `nil` answers `nil`, and a receiver with none
/// raises `NoMethodError`.
pub(crate) fn str_eqtilde(mrb: &Mrb, self_: Value, arg: Value) -> Result<Value, Error> {
    if RString::from_value(arg).is_some() {
        return Err(type_error(mrb, "type mismatch: String given"));
    }
    arg.funcall(mrb, c"=~", [self_])
}

pub(crate) fn str_match(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (pattern, pos) = crate::args::one_and_optional(mrb, args)?;
    let block = crate::args::block(mrb)?;
    let re = regexp::spelled_regexp(mrb, pattern)?;
    let md = re.funcall(mrb, c"match", to_args(self_, pos).as_slice())?;
    regexp::yield_match(mrb, md, block)
}

pub(crate) fn str_match_p(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (pattern, pos) = crate::args::one_and_optional(mrb, args)?;
    let re = regexp::spelled_regexp(mrb, pattern)?;
    re.funcall(mrb, c"match?", to_args(self_, pos).as_slice())
}

/// The subject, then the position only when the caller gave one, so the
/// pattern's own method sees the same argument count.
fn to_args(subject: Value, pos: Option<Value>) -> Vec<Value> {
    core::iter::once(subject).chain(pos).collect()
}

fn str_scan(mrb: &Mrb, self_: Value, pattern: Value) -> Result<Value, Error> {
    let block = crate::args::block(mrb)?;
    let result = mrb.ary_new();
    let re = regexp::literal_regexp(mrb, pattern)?;
    let subject = Subject::new(mrb, regexp::obj_as_string(mrb, self_)?)?;
    let mut last = None;
    for span in regexp::matches(mrb, re, &subject) {
        let span = span?;
        in_arena_scope(mrb, || {
            let item = scan_item(mrb, &subject, &span)?;
            let Some(b) = block else {
                return result.push(mrb, item);
            };
            regexp::set_span_globals(mrb, re, &subject, &span)?;
            b.call::<_, Value>(mrb, [item]).map(drop)
        })?;
        last = Some(span);
    }
    regexp::settle_span_globals(mrb, re, &subject, last.as_ref())?;
    if block.is_some() {
        Ok(self_)
    } else {
        Ok(result.as_value())
    }
}

/// Run one match's turn, letting go of what it made as it ends, so a method
/// that finds many holds what one takes. An exception leaves the scope
/// protected.
fn in_arena_scope<T>(mrb: &Mrb, turn: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    let scope = mrb.arena_scope();
    turn().map_err(|err| scope.escape(err))
}

fn scan_item(mrb: &Mrb, subject: &str, span: &regexp::MatchSpan) -> Result<Value, Error> {
    if span.groups.is_empty() {
        return Ok(mrb
            .str_new(&subject.as_bytes()[span.whole.0..span.whole.1])?
            .as_value());
    }
    let tuple = mrb.ary_new();
    for group in &span.groups {
        tuple.push(mrb, span_str(mrb, subject, *group)?)?;
    }
    Ok(tuple.as_value())
}

fn str_gsub(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (pattern, replacement) = crate::args::one_and_optional(mrb, args)?;
    let block = crate::args::block(mrb)?;
    // With neither a block nor a replacement, gsub yields an Enumerator over
    // the matches (as MRI does); the guest must provide Enumerator for it.
    if block.is_none() && replacement.is_none() {
        return enum_for(mrb, self_, c"gsub", pattern);
    }
    match substitute_all(mrb, self_, pattern, replacement, block)? {
        Some(text) => Ok(text),
        None => copy_of(mrb, self_),
    }
}

fn str_gsub_bang(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (pattern, replacement) = crate::args::one_and_optional(mrb, args)?;
    let block = crate::args::block(mrb)?;
    if block.is_none() && replacement.is_none() {
        return enum_for(mrb, self_, c"gsub!", pattern);
    }
    self_.check_frozen(mrb)?;
    let text = substitute_all(mrb, self_, pattern, replacement, block)?;
    replace_with(mrb, self_, text)
}

/// `self_` holding `text`, or `nil` with nothing changed for no match, as the
/// `!` methods answer.
fn replace_with(mrb: &Mrb, self_: Value, text: Option<Value>) -> Result<Value, Error> {
    match text {
        Some(text) => self_.funcall(mrb, c"replace", [text]),
        None => Ok(qnil().as_value()),
    }
}

/// A String of its own holding what `self_` does.
fn copy_of(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(regexp::obj_as_string(mrb, self_)?.dup(mrb).as_value())
}

/// `self_` with every match replaced, or `None` for no match.
///
/// The answer grows as a String, whose allocation collects garbage and tries
/// again where the memory limit refuses it, as a Rust one does not.
fn substitute_all(
    mrb: &Mrb,
    self_: Value,
    pattern: Value,
    replacement: Option<Value>,
    block: Option<Proc>,
) -> Result<Option<Value>, Error> {
    require_replacement(mrb, replacement)?;
    let re = regexp::literal_regexp(mrb, pattern)?;
    let subject = Subject::new(mrb, regexp::obj_as_string(mrb, self_)?)?;
    let mut out = StrBuf::new(mrb, subject.len())?;
    let mut last: Option<regexp::MatchSpan> = None;
    let end_of = |span: &Option<regexp::MatchSpan>| span.as_ref().map_or(0, |span| span.whole.1);
    for span in regexp::matches(mrb, re, &subject) {
        let span = span?;
        out.push(mrb, &subject[end_of(&last)..span.whole.0])?;
        let part = in_arena_scope(mrb, || {
            if block.is_some() {
                regexp::set_span_globals(mrb, re, &subject, &span)?;
            }
            replace_span(mrb, re, &subject, &span, block, replacement)
        })?;
        out.push(mrb, &part)?;
        last = Some(span);
    }
    regexp::settle_span_globals(mrb, re, &subject, last.as_ref())?;
    if last.is_none() {
        return Ok(None);
    }
    out.push(mrb, &subject[end_of(&last)..])?;
    Ok(Some(out.string.as_value()))
}

fn str_sub(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    match substitute_first(mrb, self_, args)? {
        Some(text) => Ok(text),
        None => copy_of(mrb, self_),
    }
}

fn str_sub_bang(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    self_.check_frozen(mrb)?;
    let text = substitute_first(mrb, self_, args)?;
    replace_with(mrb, self_, text)
}

/// `self_` with its first match replaced, or `None` for no match.
fn substitute_first(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Option<Value>, Error> {
    let (pattern, replacement) = crate::args::one_and_optional(mrb, args)?;
    let block = crate::args::block(mrb)?;
    // Unlike gsub, sub has no Enumerator form: a block or a replacement is
    // required.
    if block.is_none() {
        mrb.check_arity(args.len(), 2..=2)?;
    }
    require_replacement(mrb, replacement)?;
    let re = regexp::literal_regexp(mrb, pattern)?;
    let subject = Subject::new(mrb, regexp::obj_as_string(mrb, self_)?)?;
    let span = regexp::matches(mrb, re, &subject).next().transpose()?;
    // Set once, ahead of any block: unlike gsub, sub leaves `$~` as its block
    // left it, as in MRI.
    regexp::settle_span_globals(mrb, re, &subject, span.as_ref())?;
    let Some(span) = &span else {
        return Ok(None);
    };
    let (start, end) = span.whole;
    let part = replace_span(mrb, re, &subject, span, block, replacement)?;
    let pieces = [&subject[..start], &part, &subject[end..]];
    let mut out = StrBuf::new(mrb, pieces.iter().map(|piece| piece.len()).sum())?;
    for piece in pieces {
        out.push(mrb, piece)?;
    }
    Ok(Some(out.string.as_value()))
}

/// The largest buffer mruby gives a String, one less than
/// `MRB_STR_LENGTH_MAX`.
const MAX_STR_CAPACITY: usize = 1024 * 1024 - 1;

/// A String built piece by piece up to the longest mruby holds. mruby doubles
/// a buffer with no room left, and refuses one doubled past its bound though
/// the text would fit.
struct StrBuf {
    string: RString,
    capacity: usize,
}

impl StrBuf {
    /// Holds `len` bytes before it grows, and the one mruby keeps past them.
    fn new(mrb: &Mrb, len: usize) -> Result<Self, Error> {
        let capacity = len + 1;
        Ok(Self {
            string: mrb.str_buf_new(capacity)?,
            capacity,
        })
    }

    fn push(&mut self, mrb: &Mrb, text: &str) -> Result<(), Error> {
        let len = self.string.len() + text.len();
        if len >= self.capacity && len < MAX_STR_CAPACITY {
            self.capacity = (self.capacity * 2).clamp(len + 1, MAX_STR_CAPACITY);
            let string = mrb.str_buf_new(self.capacity)?;
            string.buf_append(mrb, self.string)?;
            self.string = string;
        }
        self.string.cat(mrb, text.as_bytes())
    }
}

/// A replacement is a Hash or a String; anything else is refused before
/// any match is sought, as in MRI.
fn require_replacement(mrb: &Mrb, replacement: Option<Value>) -> Result<(), Error> {
    if let Some(rep) = replacement
        && RHash::from_value(rep).is_none()
    {
        RString::try_convert(rep, mrb)?;
    }
    Ok(())
}

/// A replacement argument wins over a block, as in MRI.
fn replace_span(
    mrb: &Mrb,
    re: Value,
    subject: &str,
    span: &regexp::MatchSpan,
    block: Option<Proc>,
    replacement: Option<Value>,
) -> Result<String, Error> {
    let (start, end) = span.whole;
    if let Some(rep) = replacement {
        if RHash::from_value(rep).is_some() {
            let match_string = mrb.str_new(&subject.as_bytes()[start..end])?.as_value();
            let value = rep.funcall(mrb, c"[]", [match_string])?;
            return regexp::to_text(mrb, value);
        }
        return regexp::expand_replacement(mrb, re, subject, span, &regexp::to_text(mrb, rep)?);
    }
    if let Some(b) = block {
        let match_string = mrb.str_new(&subject.as_bytes()[start..end])?.as_value();
        return regexp::to_text(mrb, b.call(mrb, [match_string])?);
    }
    Ok(String::new())
}

/// Needs mruby-enumerator in the guest; without it the call raises
/// NoMethodError, as it would on any receiver.
fn enum_for(mrb: &Mrb, self_: Value, method: &CStr, pattern: Value) -> Result<Value, Error> {
    let symbol = mrb
        .str_new(method.to_bytes())?
        .as_value()
        .funcall(mrb, c"to_sym", ())?;
    self_.funcall(mrb, c"to_enum", [symbol, pattern])
}

/// `String#split` on a `Regexp`: the text between matches, with each match's
/// participating capture groups interleaved (a non-participating group is
/// omitted, unlike `scan`). A zero-width match at the current field start emits
/// no empty field. A positive `limit` caps the field count (the remainder
/// stays unsplit as the last field); an omitted or `0` limit drops trailing
/// empty fields; a negative limit keeps them. A non-`Regexp` argument delegates
/// to the core method, which handles its own limit. A block takes each field
/// as it is found, and the String is the answer.
fn str_split(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let block = crate::args::block(mrb)?;
    if !args.first().is_some_and(|a| regexp::is_regexp(mrb, *a)) {
        let fields: Value = self_.funcall(mrb, c"__kobako_split", args)?;
        let Some(b) = block else {
            return Ok(fields);
        };
        for field in RArray::try_convert(fields, mrb)?.iter(mrb) {
            in_arena_scope(mrb, || b.call::<_, Value>(mrb, [field]).map(drop))?;
        }
        return Ok(self_);
    }
    mrb.check_arity(args.len(), 0..=2)?;
    let subject = Subject::new(mrb, regexp::obj_as_string(mrb, self_)?)?;
    let limit = regexp::integer_arg(mrb, args.get(1).copied())?;
    let result = mrb.ary_new();
    each_field(mrb, args[0], &subject, limit, block.is_some(), |field| {
        in_arena_scope(mrb, || {
            let field = mrb.str_new(field.as_bytes())?.as_value();
            match block {
                Some(b) => b.call::<_, Value>(mrb, [field]).map(drop),
                None => result.push(mrb, field),
            }
        })
    })?;
    Ok(match block {
        Some(_) => self_,
        None => result.as_value(),
    })
}

/// Hand `take` each field `str_split` answers for `limit`. The search goes no
/// further than the last split the limit allows.
///
/// The match globals hold what the latest search found, so they end empty
/// unless the limit stopped the search. They are set for every match only when
/// `read_between` says a block reads them.
fn each_field(
    mrb: &Mrb,
    regexp: Value,
    subject: &Subject,
    limit: i64,
    read_between: bool,
    mut take: impl FnMut(&str) -> Result<(), Error>,
) -> Result<(), Error> {
    let searches = !regexp::splits_as_literal(mrb, regexp);
    // The empty fields a limit of zero may drop, held until a later one shows
    // they are not the last.
    let mut held_back = 0;
    let mut push = |(start, end): (usize, usize)| {
        if limit == 0 && start == end {
            held_back += 1;
            return Ok(());
        }
        for _ in 0..core::mem::take(&mut held_back) {
            take("")?;
        }
        take(&subject[start..end])
    };
    let mut matches = regexp::matches(mrb, regexp, subject);
    let mut last = 0;
    let mut splits = 1;
    while limit <= 0 || splits < limit {
        let Some(span) = matches.next().transpose()? else {
            if searches {
                regexp::clear_globals(mrb)?;
            }
            break;
        };
        // A zero-width match at the field start would yield an empty leading
        // field; MRI skips it.
        if span.whole.0 == span.whole.1 && span.whole.0 == last {
            continue;
        }
        if searches && (read_between || splits + 1 == limit) {
            regexp::set_span_globals(mrb, regexp, subject, &span)?;
        }
        push((last, span.whole.0))?;
        for group in span.groups.iter().flatten() {
            push(*group)?;
        }
        last = span.whole.1;
        matches.resume_at(last);
        splits += 1;
    }
    // An empty String has no field, whatever the limit.
    if subject.is_empty() {
        return Ok(());
    }
    push((last, subject.len()))
}

/// `String#index(re, pos)`: the byte index of the first match at or after
/// `pos` (a negative `pos` counts from the end, and a position inside a
/// multibyte character snaps down to its boundary, as in `Regexp#match`),
/// or `nil`. The whole String is matched from there, so an anchor or a
/// look-behind reads what stands before `pos`. A non-`Regexp` argument
/// delegates to the core method, which handles its own `pos`.
fn str_index(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    if !args.first().is_some_and(|a| regexp::is_regexp(mrb, *a)) {
        return self_.funcall(mrb, c"__kobako_index", args);
    }
    mrb.check_arity(args.len(), 1..=2)?;
    let subject = Subject::new(mrb, regexp::obj_as_string(mrb, self_)?)?;
    let pos = regexp::integer_arg(mrb, args.get(1).copied())?;
    let Some(start) = regexp::resolve_pos(&subject, pos) else {
        regexp::clear_globals(mrb)?;
        return Ok(qnil().as_value());
    };
    let md = regexp::do_match(mrb, args[0], &subject, start)?;
    if md.is_nil() {
        return Ok(qnil().as_value());
    }
    md.funcall(mrb, c"begin", [0i32.into_value(mrb)])
}

pub(crate) fn str_aref(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    if !args.first().is_some_and(|a| regexp::is_regexp(mrb, *a)) {
        return self_.funcall(mrb, c"__kobako_aref", args);
    }
    let md: Value = args[0].funcall(mrb, c"match", [self_])?;
    if md.is_nil() {
        return Ok(qnil().as_value());
    }
    let group = args.get(1).copied().unwrap_or_else(|| 0i32.into_value(mrb));
    md.funcall(mrb, c"[]", [group])
}

/// A non-matching pattern raises `IndexError`, as `str[regexp] = x` does in
/// MRI.
fn str_aset(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    if !args.first().is_some_and(|a| regexp::is_regexp(mrb, *a)) {
        return self_.funcall(mrb, c"__kobako_aset", args);
    }
    mrb.check_arity(args.len(), 2..=3)?;
    let (group, replacement) = match args {
        [_, replacement] => (0i32.into_value(mrb), *replacement),
        _ => (args[1], args[2]),
    };
    let md: Value = args[0].funcall(mrb, c"match", [self_])?;
    let Some((md, _)) = matchdata::read(mrb, md)? else {
        return Err(index_error(mrb, "regexp not matched"));
    };
    let (begin, end) = matchdata::span_to_replace(mrb, &md, group)?;
    let len = (end - begin).into_value(mrb);
    self_.funcall::<_, _, Value>(
        mrb,
        c"__kobako_aset",
        [begin.into_value(mrb), len, replacement],
    )?;
    Ok(replacement)
}

/// Every form lives here, since the core String has no `slice!`. The
/// `Regexp` form saves and restores `$~` around the inner delete so the
/// visible match stays the slice's own.
fn str_slice_bang(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 1..)?;
    let nth = args[0];
    let result: Value = self_.funcall(mrb, c"slice", args)?;
    let regexp_form = regexp::is_regexp(mrb, nth);
    let backref = regexp_form
        .then(|| mrb.gv_get::<_, Value>(c"$~"))
        .transpose()?;
    if !result.is_nil() && slice_bang_should_delete(mrb, self_, args, regexp_form)? {
        let empty = mrb.str_new_static(b"").as_value();
        match args.get(1) {
            Some(&len) => self_.funcall::<_, _, Value>(mrb, c"[]=", [nth, len, empty])?,
            None => self_.funcall::<_, _, Value>(mrb, c"[]=", [nth, empty])?,
        };
    }
    if let Some(backref) = backref {
        mrb.gv_set(c"$~", backref)?;
    }
    Ok(result)
}

/// Whether `slice!`'s in-place delete runs: always for the 1-arg or `Regexp`
/// forms; the non-`Regexp` 2-arg form skips a start index sitting at the end
/// of the string (the `nth != self.size` guard against an empty tail).
fn slice_bang_should_delete(
    mrb: &Mrb,
    self_: Value,
    args: &[Value],
    regexp_form: bool,
) -> Result<bool, Error> {
    if regexp_form || args.len() < 2 {
        return Ok(true);
    }
    let size = self_.funcall(mrb, c"size", ())?;
    Ok(i32_of(mrb, args[0]) != i32_of(mrb, size))
}

/// An Integer that fits an `i32`; any other value reads as none, never
/// converted.
fn i32_of(mrb: &Mrb, value: Value) -> Option<i32> {
    Integer::from_value(value).and_then(|int| int.to_i32(mrb).ok())
}

fn span_str(mrb: &Mrb, subject: &str, group: Option<(usize, usize)>) -> Result<Value, Error> {
    Ok(match group {
        Some((start, end)) => mrb.str_new(&subject.as_bytes()[start..end])?.as_value(),
        None => qnil().as_value(),
    })
}
