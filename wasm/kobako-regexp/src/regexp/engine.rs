//! A pattern compiled for the engine, and every search made with it.

use std::sync::OnceLock;

use fancy_regex::{Captures, Error, Regex, RegexBuilder};

use crate::translate::{Exact, Translated};

/// Fancy-mode backtracking ceiling. A pattern that exceeds it fails with
/// `RegexpError` instead of burning the invocation's wall-clock budget;
/// non-fancy patterns delegate to the linear engine and never backtrack.
/// The Sandbox's timeout and memory limit still bound every pattern.
const BACKTRACK_LIMIT: usize = 1_000_000;

pub(crate) struct Engine {
    regex: Regex,
    /// The slower pattern that settles a match the first one may have right
    /// or wrong, compiled once such a match is found.
    exact: Option<(Exact, OnceLock<Regex>)>,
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
        let found = self.regex.captures_from_pos(subject, pos)?;
        let whole = found.as_ref().and_then(|captures| captures.get(0));
        match whole.map(|whole| (whole.start(), whole.end())) {
            Some((start, end)) => match self.exact_for(subject, end)? {
                Some(exact) => exact.captures_from_pos(subject, start),
                None => Ok(found),
            },
            None => Ok(None),
        }
    }

    /// Whether `subject` has a match from `pos`.
    pub(super) fn is_match(&self, subject: &str, pos: usize) -> Result<bool, Error> {
        let Some(found) = self.regex.find_from_pos(subject, pos)? else {
            return Ok(false);
        };
        match self.exact_for(subject, found.end())? {
            Some(exact) => Ok(exact.find_from_pos(subject, found.start())?.is_some()),
            None => Ok(true),
        }
    }

    /// The pattern to search with again, from where the match started, when a
    /// match ending at `end` may be one MRI does not find.
    fn exact_for(&self, subject: &str, end: usize) -> Result<Option<&Regex>, Error> {
        let Some((exact, compiled)) = &self.exact else {
            return Ok(None);
        };
        let ends_after_final_newline = end == subject.len() && subject.ends_with('\n');
        if !exact.anywhere && !ends_after_final_newline {
            return Ok(None);
        }
        if let Some(regex) = compiled.get() {
            return Ok(Some(regex));
        }
        let regex = compile(&exact.pattern)?;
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
