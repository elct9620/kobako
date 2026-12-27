//! A character class read case-insensitively, worked out as the set of
//! characters it holds. MRI settles what a class holds first, its nested
//! classes and intersections included, and folds that; the engine folds each
//! part before it combines them, so a class with more than one is written as
//! what it finally holds.

use std::fmt::Write as _;
use std::ops::Range;

use regex_syntax::ParserBuilder;
use regex_syntax::hir::{Class, ClassUnicode, ClassUnicodeRange, HirKind};

/// A class holding nothing.
const EMPTY_CLASS: &str = "[a&&b]";

pub(super) struct FoldedSet {
    negated: bool,
    /// What the class holds of the characters it writes, before it is folded.
    written: ClassUnicode,
    folded: ClassUnicode,
}

impl FoldedSet {
    /// The set `class` holds, written as the engine reads it. `written` is the
    /// characters and ranges in it alone, and `ascii_folded` the stretches of
    /// it MRI folds within ASCII alone, so that `\w` takes in neither `ſ` nor
    /// the Kelvin sign.
    pub(super) fn read(
        class: &str,
        written: &str,
        ascii_folded: &[Range<usize>],
    ) -> Result<Self, String> {
        let negated = class.starts_with("[^");
        let body = if negated { 2 } else { 1 };
        // Opening with a class keeps a `^` after it from negating.
        let opening = format!("[{EMPTY_CLASS}");
        let named = read_class(&format!("{opening}{}", &class[body..]))?;
        let mut written = read_class(&format!("{opening}{written}]"))?;
        written.intersect(&named);

        let mut anywhere_folded = opening;
        let mut at = body;
        for stretch in ascii_folded {
            anywhere_folded.push_str(&class[at..stretch.start]);
            anywhere_folded.push_str(EMPTY_CLASS);
            at = stretch.end;
        }
        anywhere_folded.push_str(&class[at..]);
        let mut folded = read_class(&anywhere_folded)?;
        folded.intersect(&named);
        folded.case_fold_simple();

        let ascii = ClassUnicode::new([ClassUnicodeRange::new('\0', '\x7f')]);
        let mut beyond_ascii = ascii.clone();
        beyond_ascii.negate();
        for side in [ascii, beyond_ascii] {
            let mut within = named.clone();
            within.intersect(&side);
            within.case_fold_simple();
            within.intersect(&side);
            folded.union(&within);
        }
        Ok(Self {
            negated,
            written,
            folded,
        })
    }

    /// Whether the class matches `c` by writing it, before it is folded.
    pub(super) fn writes(&self, c: char) -> bool {
        !self.negated
            && self
                .written
                .iter()
                .any(|range| (range.start()..=range.end()).contains(&c))
    }

    /// The set as a class the engine must not fold again.
    pub(super) fn write(&self) -> String {
        if self.folded.ranges().is_empty() {
            return if self.negated { "(?s:.)" } else { "(?!)" }.to_string();
        }
        let mut out = String::from(if self.negated { "(?-i:[^" } else { "(?-i:[" });
        for range in self.folded.iter() {
            let (start, end) = (u32::from(range.start()), u32::from(range.end()));
            let _ = write!(out, r"\x{{{start:X}}}-\x{{{end:X}}}");
        }
        out.push_str("])");
        out
    }
}

/// The characters a class holds as the engine reads it.
fn read_class(class: &str) -> Result<ClassUnicode, String> {
    let read = ParserBuilder::new()
        .build()
        .parse(class)
        .map_err(|error| match error {
            regex_syntax::Error::Parse(error) => error.kind().to_string(),
            regex_syntax::Error::Translate(error) => error.kind().to_string(),
            error => error.to_string(),
        })?;
    // A class of one character reads as that character.
    Ok(match read.into_kind() {
        HirKind::Class(Class::Unicode(class)) => class,
        HirKind::Literal(literal) => ClassUnicode::new(
            String::from_utf8_lossy(&literal.0)
                .chars()
                .map(|c| ClassUnicodeRange::new(c, c)),
        ),
        _ => ClassUnicode::empty(),
    })
}

#[cfg(all(test, feature = "unicode"))]
mod tests {
    use super::*;

    #[test]
    fn folds_what_a_class_finally_holds() {
        let written = |class| {
            FoldedSet::read(class, "", &[])
                .expect("the class is well formed")
                .write()
        };
        assert_eq!(written("[a&&[^A]]"), r"(?-i:[\x{41}-\x{41}\x{61}-\x{61}])");
        assert_eq!(written("[^a]"), r"(?-i:[^\x{41}-\x{41}\x{61}-\x{61}])");
        assert_eq!(written("[a&&b]"), "(?!)");
        assert_eq!(written("[^a&&b]"), "(?s:.)");
        assert_eq!(written("[^^]"), r"(?-i:[^\x{5E}-\x{5E}])");
    }

    #[test]
    fn folds_a_shorthand_within_ascii_alone() {
        let written = |ascii_folded: &[Range<usize>]| {
            FoldedSet::read("[k]", "", ascii_folded)
                .expect("the class is well formed")
                .write()
        };
        assert_eq!(
            written(&[]),
            r"(?-i:[\x{4B}-\x{4B}\x{6B}-\x{6B}\x{212A}-\x{212A}])"
        );
        assert_eq!(
            written(&[Range { start: 1, end: 2 }]),
            r"(?-i:[\x{4B}-\x{4B}\x{6B}-\x{6B}])"
        );
    }

    #[test]
    fn writes_only_what_the_class_keeps() {
        let set = |class, written| {
            FoldedSet::read(class, written, &[]).expect("the class is well formed")
        };
        assert!(set("[\u{DE}-\u{E0}]", "\u{DE}-\u{E0}").writes('\u{DF}'));
        assert!(!set("[\u{DF}&&a]", "\u{DF}a").writes('\u{DF}'));
        assert!(!set("[^\u{DF}]", "\u{DF}").writes('\u{DF}'));
    }
}
