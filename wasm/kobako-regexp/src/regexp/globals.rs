//! The `$~` / `$&` / `` $` `` / `$'` / `$+` / `$1..$9` match globals,
//! refreshed on every successful match and cleared on a miss.

use crate::matchdata::{self, MatchState};
use beni::prelude::*;
use beni::value::qnil;
use beni::{Mrb, Value};
use core::ffi::CStr;

use super::replace::MatchSpan;
use super::{match_names, read_state};

/// `$1`..`$9` global names, indexed by capture group minus one.
const NUMBERED_GLOBALS: [&CStr; 9] = [
    c"$1", c"$2", c"$3", c"$4", c"$5", c"$6", c"$7", c"$8", c"$9",
];

pub(super) fn finalize(
    mrb: &Mrb,
    regexp: Value,
    subject: String,
    groups: Vec<Option<(usize, usize)>>,
    names: Vec<(String, Vec<usize>)>,
) -> Value {
    // Set the derived globals from borrows first, then hand the subject and
    // group spans to the `MatchData` by move — the match owns them outright, so
    // neither is cloned.
    set_derived(mrb, &subject, &groups);
    let md = matchdata::build(
        mrb,
        regexp,
        MatchState {
            subject,
            groups,
            names,
        },
    );
    let _ = mrb.gv_set(c"$~", md);
    md
}

/// The derived globals are views of `$~`, so every path that sets `$~`
/// refreshes them from this one routine.
fn set_derived(mrb: &Mrb, subject: &str, groups: &[Option<(usize, usize)>]) {
    // A slice of a subject the guest already holds stays within the string
    // length limit, so a slice that cannot be made never arises.
    let slice = |bytes: &[u8]| mrb.str_new(bytes).ok().map(|text| text.as_value());
    let subject = subject.as_bytes();
    let whole = groups.first().copied().flatten();
    set_global(mrb, c"$&", whole.and_then(|(s, e)| slice(&subject[s..e])));
    set_global(mrb, c"$`", whole.and_then(|(s, _)| slice(&subject[..s])));
    set_global(mrb, c"$'", whole.and_then(|(_, e)| slice(&subject[e..])));
    // $+ is the last capture group that participated (MRI semantics): the
    // highest-numbered non-nil group, nil when the pattern has no groups.
    let last_group = groups.iter().skip(1).rev().find_map(|group| *group);
    set_global(
        mrb,
        c"$+",
        last_group.and_then(|(s, e)| slice(&subject[s..e])),
    );
    for (i, name) in NUMBERED_GLOBALS.iter().enumerate() {
        let value = groups
            .get(i + 1)
            .copied()
            .flatten()
            .and_then(|(s, e)| slice(&subject[s..e]));
        set_global(mrb, name, value);
    }
}

/// A non-`MatchData` value leaves no captures to view, so the derived
/// globals clear.
pub(super) fn set_last_match(mrb: &Mrb, value: Value) {
    let _ = mrb.gv_set(c"$~", value);
    match matchdata::read_state(mrb, value) {
        Some(state) => set_derived(mrb, &state.subject, &state.groups),
        None => clear_derived(mrb),
    }
}

/// Run before each block call, so the block reads the match it was handed.
pub(crate) fn set_span_globals(mrb: &Mrb, regexp: Value, subject: &str, span: &MatchSpan) {
    let mut groups = Vec::with_capacity(span.groups.len() + 1);
    groups.push(Some(span.whole));
    groups.extend(span.groups.iter().copied());
    let names = read_state(mrb, regexp).map_or_else(Vec::new, match_names);
    // A gsub/scan block reuses one subject across iterations, so each match's
    // `MatchData` takes its own owned copy.
    finalize(mrb, regexp, subject.to_owned(), groups, names);
}

/// What a method that found every match at once leaves behind: the given
/// match, or nothing when it found none.
pub(crate) fn settle_span_globals(
    mrb: &Mrb,
    regexp: Value,
    subject: &str,
    span: Option<&MatchSpan>,
) {
    match span {
        Some(span) => set_span_globals(mrb, regexp, subject, span),
        None => clear_globals(mrb),
    }
}

pub(super) fn clear_globals(mrb: &Mrb) {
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
