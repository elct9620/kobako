//! The `$~` / `$&` / `` $` `` / `$'` / `$+` / `$1..$9` match globals,
//! refreshed on every successful match and cleared on a miss.

use crate::matchdata::{self, MatchState};
use beni::prelude::*;
use beni::value::qnil;
use beni::{Error, Mrb, RString, Value};
use core::ffi::CStr;
use core::ops::Deref;

use super::replace::MatchSpan;
use super::{match_names, not_text, read_state};

/// `$1`..`$9` global names, indexed by capture group minus one.
const NUMBERED_GLOBALS: [&CStr; 9] = [
    c"$1", c"$2", c"$3", c"$4", c"$5", c"$6", c"$7", c"$8", c"$9",
];

/// What a method matches against, copied nowhere however long it is: a String
/// over the bytes the caller's own holds, which every `MatchData`, `` $` ``
/// and `$'` the method leaves is cut from, and those bytes as characters.
pub(crate) struct Subject<'a> {
    chars: &'a str,
    text: RString,
}

impl<'a> Subject<'a> {
    /// Changing `string` later leaves the subject as it was, since mruby
    /// parts a String from the bytes it shares before writing.
    pub(crate) fn new(mrb: &'a Mrb, string: RString) -> Result<Self, Error> {
        let text = string.dup(mrb);
        // SAFETY: a method builds a `Subject` outside any arena scope and
        // drops it as it returns, so the arena keeps `text` alive throughout.
        // No script holds `text`, so nothing writes it or moves its buffer.
        let bytes = unsafe { text.as_slice(mrb) };
        let chars = core::str::from_utf8(bytes).map_err(|_| not_text(mrb))?;
        Ok(Self { chars, text })
    }

    /// The bytes from `start` to `end`, as a String of its own.
    fn slice(&self, mrb: &Mrb, (start, end): (usize, usize)) -> Option<Value> {
        // A slice of a String the guest holds stays within the length limit,
        // so one that cannot be made never arises.
        let bytes = &self.chars.as_bytes()[start..end];
        mrb.str_new(bytes).ok().map(|slice| slice.as_value())
    }

    /// As `slice`, sharing the String's bytes. mruby counts a character as
    /// one byte here, built without `MRB_UTF8_STRING`.
    fn shared_slice(&self, mrb: &Mrb, (start, end): (usize, usize)) -> Option<Value> {
        self.text
            .substr(mrb, isize::try_from(start).ok()?, end - start)
            .map(|slice| slice.as_value())
    }
}

impl Deref for Subject<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        self.chars
    }
}

pub(super) fn finalize(
    mrb: &Mrb,
    regexp: Value,
    subject: &Subject,
    groups: Vec<Option<(usize, usize)>>,
    names: Vec<(String, Vec<usize>)>,
) -> Value {
    set_derived(mrb, subject, &groups);
    let md = matchdata::build(mrb, regexp, subject.text, MatchState { groups, names });
    let _ = mrb.gv_set(c"$~", md);
    md
}

/// The derived globals are views of `$~`, so every path that sets `$~`
/// refreshes them from this one routine.
fn set_derived(mrb: &Mrb, subject: &Subject, groups: &[Option<(usize, usize)>]) {
    let slice = |span| subject.slice(mrb, span);
    let whole = groups.first().copied().flatten();
    set_global(mrb, c"$&", whole.and_then(slice));
    let before = whole.and_then(|(start, _)| subject.shared_slice(mrb, (0, start)));
    set_global(mrb, c"$`", before);
    let after = whole.and_then(|(_, end)| subject.shared_slice(mrb, (end, subject.len())));
    set_global(mrb, c"$'", after);
    // $+ is the last capture group that participated (MRI semantics): the
    // highest-numbered non-nil group, nil when the pattern has no groups.
    let last_group = groups.iter().skip(1).rev().find_map(|group| *group);
    set_global(mrb, c"$+", last_group.and_then(slice));
    for (i, name) in NUMBERED_GLOBALS.iter().enumerate() {
        let value = groups.get(i + 1).copied().flatten().and_then(slice);
        set_global(mrb, name, value);
    }
}

/// A non-`MatchData` value leaves no captures to view, so the derived
/// globals clear.
pub(super) fn set_last_match(mrb: &Mrb, value: Value) -> Result<(), Error> {
    let _ = mrb.gv_set(c"$~", value);
    match matchdata::read(mrb, value)? {
        Some((state, subject)) => {
            let subject = Subject::new(mrb, subject)?;
            set_derived(mrb, &subject, &state.groups);
        }
        None => clear_derived(mrb),
    }
    Ok(())
}

/// Run before each block call, so the block reads the match it was handed.
pub(crate) fn set_span_globals(mrb: &Mrb, regexp: Value, subject: &Subject, span: &MatchSpan) {
    let mut groups = Vec::with_capacity(span.groups.len() + 1);
    groups.push(Some(span.whole));
    groups.extend(span.groups.iter().copied());
    let names = read_state(mrb, regexp).map_or_else(Vec::new, match_names);
    finalize(mrb, regexp, subject, groups, names);
}

/// What a method that went through its matches leaves behind: the given
/// match, or nothing when it found none.
pub(crate) fn settle_span_globals(
    mrb: &Mrb,
    regexp: Value,
    subject: &Subject,
    span: Option<&MatchSpan>,
) {
    match span {
        Some(span) => set_span_globals(mrb, regexp, subject, span),
        None => clear_globals(mrb),
    }
}

/// What a method that finds nothing leaves, whether it searched or its subject
/// or position left nothing to search.
pub(crate) fn clear_globals(mrb: &Mrb) {
    let _ = mrb.gv_set(c"$~", qnil().as_value());
    clear_derived(mrb);
}

fn clear_derived(mrb: &Mrb) {
    for name in [c"$&", c"$`", c"$'", c"$+"]
        .iter()
        .chain(NUMBERED_GLOBALS.iter())
    {
        set_global(mrb, name, None);
    }
}

fn set_global(mrb: &Mrb, name: &CStr, value: Option<Value>) {
    let _ = mrb.gv_set(name, value.unwrap_or_else(|| qnil().as_value()));
}
