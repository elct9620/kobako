//! A pattern compiled for the engine, and every search made with it.

use std::ops::Range;
use std::sync::OnceLock;

use fancy_regex::{Captures, Error, Regex, RegexBuilder};

use crate::translate::Translated;

/// Fancy-mode backtracking ceiling. A pattern that exceeds it fails with
/// `RegexpError` instead of burning the invocation's wall-clock budget;
/// non-fancy patterns delegate to the linear engine and never backtrack.
/// The Sandbox's timeout and memory limit still bound every pattern.
const BACKTRACK_LIMIT: usize = 1_000_000;

/// The longest match the exact pattern settles, in bytes. Its backtracking
/// keeps a state for each character of the match, which past this many may
/// not fit the default `memory_limit`.
const MAX_EXACT_SPAN: usize = 8 * 1024;

pub(crate) struct Engine {
    regex: Regex,
    /// The slower pattern that settles a match the first one may have right
    /// or wrong, compiled once such a match is found. A match it cannot
    /// settle stands as the first one found it.
    exact: Option<(String, OnceLock<Regex>)>,
}

impl Engine {
    pub(super) fn compile(translated: Translated) -> Result<Self, Error> {
        Ok(Self {
            regex: compile(&translated.pattern)?,
            exact: translated.exact.map(|exact| (exact, OnceLock::new())),
        })
    }

    pub(super) fn regex(&self) -> &Regex {
        &self.regex
    }

    /// The first match in `subject` from `pos`, with its groups.
    pub(super) fn captures<'t>(
        &self,
        subject: &'t str,
        pos: usize,
    ) -> Result<Option<Captures<'t, str>>, Error> {
        let captures = self.regex.captures_from_pos(subject, pos)?;
        let whole = captures.as_ref().and_then(|captures| captures.get(0));
        let Some(span) = whole.map(|whole| whole.range()) else {
            return Ok(None);
        };
        match self.exact_for(subject, &span)? {
            Some(exact) => match exact.captures_from_pos(subject, span.start) {
                Err(Error::RuntimeError(_)) => Ok(captures),
                settled => settled,
            },
            None => Ok(captures),
        }
    }

    /// Whether `subject` has a match from `pos`.
    pub(super) fn is_match(&self, subject: &str, pos: usize) -> Result<bool, Error> {
        let Some(mat) = self.regex.find_from_pos(subject, pos)? else {
            return Ok(false);
        };
        match self.exact_for(subject, &mat.range())? {
            Some(exact) => match exact.find_from_pos(subject, mat.start()) {
                Err(Error::RuntimeError(_)) => Ok(true),
                settled => Ok(settled?.is_some()),
            },
            None => Ok(true),
        }
    }

    /// The pattern to search with again, from where the match started, when a
    /// match over `span` may rest on a `^` after the final newline, as only
    /// one reaching past that newline can.
    fn exact_for(&self, subject: &str, span: &Range<usize>) -> Result<Option<&Regex>, Error> {
        let Some((exact, compiled)) = &self.exact else {
            return Ok(None);
        };
        let ends_after_final_newline = span.end == subject.len() && subject.ends_with('\n');
        if !ends_after_final_newline || span.len() > MAX_EXACT_SPAN {
            return Ok(None);
        }
        if let Some(regex) = compiled.get() {
            return Ok(Some(regex));
        }
        let regex = compile(exact)?;
        Ok(Some(compiled.get_or_init(|| regex)))
    }
}

fn compile(pattern: &str) -> Result<Regex, Error> {
    RegexBuilder::new(pattern)
        .backtrack_limit(BACKTRACK_LIMIT)
        // fancy-regex's tree rewrites reorder a lazy unit's preference, as in
        // `a*b*?a*`, so the pattern compiles as written.
        .optimize(false)
        .build()
}
