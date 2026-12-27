//! Owned match spans and gsub/sub replacement expansion — the engine-borrow
//! bridge the String integration builds results from.

use crate::errors::{regexp_error, runtime_error, undefined_group_name};
use beni::{Error, Mrb, Value};

use super::{RegexpState, group_of_name, named_groups, read_state};

/// Byte spans of one match: the whole match plus each numbered group.
pub(crate) struct MatchSpan {
    pub whole: (usize, usize),
    pub groups: Vec<Option<(usize, usize)>>,
}

/// The matches of a pattern in `subject`, each found only once it is asked
/// for, so a method that needs one searches for one and holds no other. Each
/// is owned, so the String methods can build results after the engine borrow
/// is released. A zero-width match advances by one character.
pub(crate) struct Matches<'a> {
    mrb: &'a Mrb,
    state: Option<RegexpState>,
    subject: &'a str,
    pos: usize,
}

/// The matches of `regexp` in `subject`, none for what is no pattern. The
/// pattern is kept whatever a block between two of them does to it.
pub(crate) fn matches<'a>(mrb: &'a Mrb, regexp: Value, subject: &'a str) -> Matches<'a> {
    Matches {
        mrb,
        state: read_state(mrb, regexp).cloned(),
        subject,
        pos: 0,
    }
}

impl Matches<'_> {
    /// Search from `pos` next. A zero-width match past where its search began,
    /// as `\K` makes one, may be followed by another right at its end, which
    /// `split` takes and `scan` steps over.
    pub(crate) fn resume_at(&mut self, pos: usize) {
        self.pos = pos;
    }
}

impl Iterator for Matches<'_> {
    type Item = Result<MatchSpan, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        let state = self.state.as_ref()?;
        if self.pos > self.subject.len() {
            return None;
        }
        let captures = match state.engine.captures(self.subject, self.pos) {
            Ok(captures) => captures?,
            Err(error) => {
                return Some(Err(regexp_error(
                    self.mrb,
                    &state.source,
                    &error.to_string(),
                )));
            }
        };
        let whole = captures.get(0).map(|m| (m.start(), m.end()))?;
        let groups = (1..state.engine.regex().captures_len())
            .map(|i| captures.get(i).map(|m| (m.start(), m.end())))
            .collect();
        self.pos = if whole.1 > whole.0 {
            whole.1
        } else {
            let next = self.subject[whole.1..].chars().next();
            whole.1 + next.map_or(1, char::len_utf8)
        };
        Some(Ok(MatchSpan { whole, groups }))
    }
}

/// As MRI expands a replacement: `\0` and `\&` insert the match, `` \` `` and
/// `\'` what stands before and after it, and `\+` the last group that took
/// part. A group number inserts nothing out of range or beside a named group,
/// an undefined `\k<name>` raises `IndexError`, and an unknown `\x`, a `\k`
/// with no `<`, or a trailing backslash stays literal.
pub(crate) fn expand_replacement(
    mrb: &Mrb,
    regexp: Value,
    subject: &str,
    span: &MatchSpan,
    replacement: &str,
) -> Result<String, Error> {
    let state = read_state(mrb, regexp);
    let mut out = String::with_capacity(replacement.len());
    let mut chars = replacement.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            None => out.push('\\'),
            Some('\\') => out.push('\\'),
            Some('k') if chars.as_str().starts_with('<') => {
                chars.next();
                let (name, rest) = chars
                    .as_str()
                    .split_once('>')
                    .ok_or_else(|| runtime_error(mrb, "invalid group name reference format"))?;
                chars = rest.chars();
                let index = state
                    .and_then(|s| name_to_index(s, span, name))
                    .ok_or_else(|| undefined_group_name(mrb, name))?;
                push_group(&mut out, subject, span, index);
            }
            Some('0' | '&') => push_group(&mut out, subject, span, 0),
            Some(digit @ '1'..='9') => {
                if !state.is_some_and(names_groups) {
                    push_group(&mut out, subject, span, digit as usize - '0' as usize);
                }
            }
            Some('+') => {
                if let Some(index) = span.groups.iter().rposition(Option::is_some) {
                    push_group(&mut out, subject, span, index + 1);
                }
            }
            Some('`') => out.push_str(&subject[..span.whole.0]),
            Some('\'') => out.push_str(&subject[span.whole.1..]),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    Ok(out)
}

/// Whether the pattern names a group, so its groups go by name alone.
fn names_groups(state: &RegexpState) -> bool {
    state
        .engine
        .regex()
        .capture_names()
        .flatten()
        .next()
        .is_some()
}

fn push_group(out: &mut String, subject: &str, span: &MatchSpan, index: usize) {
    let range = if index == 0 {
        Some(span.whole)
    } else {
        span.groups.get(index - 1).copied().flatten()
    };
    if let Some((start, end)) = range {
        out.push_str(&subject[start..end]);
    }
}

fn name_to_index(state: &RegexpState, span: &MatchSpan, name: &str) -> Option<usize> {
    let groups = named_groups(state);
    let (_, indexes) = groups.iter().find(|(existing, _)| *existing == name)?;
    group_of_name(indexes, |index| {
        span.groups.get(index - 1).is_some_and(Option::is_some)
    })
}
