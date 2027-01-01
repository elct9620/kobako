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
    members: ClassUnicode,
    folds: ClassUnicode,
}

impl FoldedSet {
    /// The set `class` holds, written as the engine reads it. `members` is the
    /// characters and ranges in it alone, and `ascii_fold_ranges` the
    /// stretches of it MRI folds within ASCII alone, so that `\w` takes in
    /// neither `ſ` nor the Kelvin sign.
    pub(super) fn read(
        class: &str,
        members: &str,
        ascii_fold_ranges: &[Range<usize>],
    ) -> Result<Self, String> {
        let negated = class.starts_with("[^");
        let body = if negated { 2 } else { 1 };
        // Opening with a class keeps a `^` after it from negating.
        let opening = format!("[{EMPTY_CLASS}");
        let class_set = read_class(&format!("{opening}{}", &class[body..]))?;
        let mut members = read_class(&format!("{opening}{members}]"))?;
        members.intersect(&class_set);

        let mut unicode_class = opening;
        let mut at = body;
        for stretch in ascii_fold_ranges {
            unicode_class.push_str(&class[at..stretch.start]);
            unicode_class.push_str(EMPTY_CLASS);
            at = stretch.end;
        }
        unicode_class.push_str(&class[at..]);
        let mut folds = read_class(&unicode_class)?;
        folds.intersect(&class_set);
        folds.case_fold_simple();

        let ascii = ClassUnicode::new([ClassUnicodeRange::new('\0', '\x7f')]);
        let mut beyond_ascii = ascii.clone();
        beyond_ascii.negate();
        for side in [ascii, beyond_ascii] {
            let mut within = class_set.clone();
            within.intersect(&side);
            within.case_fold_simple();
            within.intersect(&side);
            folds.union(&within);
        }
        Ok(Self {
            negated,
            members,
            folds,
        })
    }

    /// Whether the class matches `c` by writing it, before it is folded.
    pub(super) fn writes(&self, c: char) -> bool {
        !self.negated
            && self
                .members
                .iter()
                .any(|range| (range.start()..=range.end()).contains(&c))
    }

    /// The set as a class the engine must not fold again.
    pub(super) fn write(&self) -> String {
        if self.folds.ranges().is_empty() {
            return if self.negated { "(?s:.)" } else { "(?!)" }.to_string();
        }
        let mut out = String::from(if self.negated { "(?-i:[^" } else { "(?-i:[" });
        for range in self.folds.iter() {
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
        let write = |class| {
            FoldedSet::read(class, "", &[])
                .expect("the class is well formed")
                .write()
        };
        assert_eq!(write("[a&&[^A]]"), r"(?-i:[\x{41}-\x{41}\x{61}-\x{61}])");
        assert_eq!(write("[^a]"), r"(?-i:[^\x{41}-\x{41}\x{61}-\x{61}])");
        assert_eq!(write("[a&&b]"), "(?!)");
        assert_eq!(write("[^a&&b]"), "(?s:.)");
        assert_eq!(write("[^^]"), r"(?-i:[^\x{5E}-\x{5E}])");
    }

    #[test]
    fn folds_a_shorthand_within_ascii_alone() {
        let write = |ascii_fold_ranges: &[Range<usize>]| {
            FoldedSet::read("[k]", "", ascii_fold_ranges)
                .expect("the class is well formed")
                .write()
        };
        assert_eq!(
            write(&[]),
            r"(?-i:[\x{4B}-\x{4B}\x{6B}-\x{6B}\x{212A}-\x{212A}])"
        );
        assert_eq!(
            write(&[Range { start: 1, end: 2 }]),
            r"(?-i:[\x{4B}-\x{4B}\x{6B}-\x{6B}])"
        );
    }

    #[test]
    fn writes_only_what_the_class_keeps() {
        let set = |class, members| {
            FoldedSet::read(class, members, &[]).expect("the class is well formed")
        };
        assert!(set("[\u{DE}-\u{E0}]", "\u{DE}-\u{E0}").writes('\u{DF}'));
        assert!(!set("[\u{DF}&&a]", "\u{DF}a").writes('\u{DF}'));
        assert!(!set("[^\u{DF}]", "\u{DF}").writes('\u{DF}'));
    }
}
