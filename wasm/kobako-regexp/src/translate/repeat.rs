//! How MRI reads quantifiers stacked on one unit. Onigmo folds a quantifier
//! over another into one, or into a fixed pair, before matching; the engine
//! nests them as written, which can answer differently.

use std::fmt::Write as _;

use super::emptiness::Emptiness;

/// One quantifier: how often it repeats, and how. `upper` is `None` without a
/// bound.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Quantity {
    pub(super) lower: u64,
    pub(super) upper: Option<u64>,
    pub(super) greedy: bool,
    pub(super) possessive: bool,
}

impl Quantity {
    pub(super) const fn greedy(lower: u64, upper: Option<u64>) -> Self {
        Self {
            lower,
            upper,
            greedy: true,
            possessive: false,
        }
    }

    const fn lazy(lower: u64, upper: Option<u64>) -> Self {
        Self {
            greedy: false,
            ..Self::greedy(lower, upper)
        }
    }

    /// `?`, `*`, `+`, `??`, `*?` or `+?` as Onigmo numbers them; any other
    /// quantifier folds with nothing.
    fn popular(self) -> Option<usize> {
        let base = match (self.lower, self.upper) {
            (0, Some(1)) => 0,
            (0, None) => 1,
            (1, None) => 2,
            _ => return None,
        };
        Some(if self.greedy { base } else { base + 3 })
    }

    fn write(self, out: &mut String) {
        let _ = match (self.lower, self.upper) {
            (0, Some(1)) => out.write_char('?'),
            (0, None) => out.write_char('*'),
            (1, None) => out.write_char('+'),
            (lower, None) => write!(out, "{{{lower},}}"),
            (lower, Some(upper)) if lower == upper => write!(out, "{{{lower}}}"),
            (lower, Some(upper)) => write!(out, "{{{lower},{upper}}}"),
        };
        if !self.greedy {
            out.push('?');
        }
    }
}

#[derive(Clone, Copy)]
enum Fold {
    AsIs,
    /// The outer quantifier adds nothing.
    Inner,
    Star,
    LazyStar,
    LazyOptional,
    /// `(?:x+)??`
    LazyOptionalPlus,
}

/// CRuby's copy of Onigmo's table, by the inner quantifier's row and the
/// outer one's column.
const FOLDS: [[Fold; 6]; 6] = {
    use Fold::*;
    [
        [Inner, Star, Star, LazyOptional, LazyStar, AsIs],
        [
            Inner,
            Inner,
            Inner,
            LazyOptionalPlus,
            LazyOptionalPlus,
            Inner,
        ],
        [Star, Star, Inner, AsIs, LazyOptionalPlus, Inner],
        [Inner, LazyStar, LazyStar, Inner, LazyStar, LazyStar],
        [Inner, Inner, Inner, Inner, Inner, Inner],
        [AsIs, AsIs, AsIs, LazyStar, LazyStar, Inner],
    ]
};

/// The engine's text for `unit` repeated by each quantifier in turn.
///
/// A possessive quantifier is a quantifier MRI folds like any other, then
/// makes atomic, so the stack under it folds first and the atomic group is
/// a new unit.
///
/// `ends_early` says whether a repeat is to end at a pass that takes nothing
/// ahead of a later choice, which keeps it from the linear matcher.
pub(super) fn write(
    unit: &str,
    emptiness: Emptiness,
    quantities: &[Quantity],
    ends_early: bool,
) -> Repeated {
    let mut text = Repeated {
        text: unit.to_string(),
        emptiness,
        ends_early,
        may_end_early: false,
    };
    let mut current: Option<Quantity> = None;
    for &quantity in quantities {
        let outer = Quantity {
            possessive: false,
            ..quantity
        };
        current = Some(match current {
            None => outer,
            Some(inner) => fold(&mut text, inner, outer),
        });
        if quantity.possessive {
            if let Some(folded) = current.take() {
                text.repeat(folded);
            }
            text.wrap("(?>");
        }
    }
    if let Some(quantity) = current {
        text.repeat(quantity);
    }
    text
}

/// A unit's text as quantifiers are written after it.
pub(super) struct Repeated {
    pub(super) text: String,
    emptiness: Emptiness,
    ends_early: bool,
    /// Whether a repeat written is one an empty pass may end early.
    pub(super) may_end_early: bool,
}

impl Repeated {
    /// Writes `quantity` after the text. A repeat to end at an empty pass
    /// holds an empty look-ahead, which keeps it from the linear matcher.
    fn repeat(&mut self, quantity: Quantity) {
        if quantity.upper.is_none() && self.emptiness.comes_early() {
            self.may_end_early = true;
            if self.ends_early {
                self.wrap("(?:(?=)");
            }
        }
        quantity.write(&mut self.text);
        self.emptiness = self.emptiness.repeated(quantity);
    }

    fn wrap(&mut self, opener: &str) {
        self.text.insert_str(0, opener);
        self.text.push(')');
    }
}

/// Folds `outer` over `text` already repeated by `inner`, leaving in `text`
/// the unit the answer repeats.
fn fold(text: &mut Repeated, inner: Quantity, outer: Quantity) -> Quantity {
    let outer = bound_by_inner_star(inner, outer);
    let folded = match (inner.popular(), outer.popular()) {
        (Some(row), Some(column)) => FOLDS[row][column],
        _ => Fold::AsIs,
    };
    match folded {
        Fold::Inner => inner,
        Fold::Star => Quantity::greedy(0, None),
        Fold::LazyStar => Quantity::lazy(0, None),
        Fold::LazyOptional => Quantity::lazy(0, Some(1)),
        Fold::LazyOptionalPlus => {
            text.repeat(Quantity::greedy(1, None));
            text.wrap("(?:");
            Quantity::lazy(0, Some(1))
        }
        Fold::AsIs => {
            text.repeat(inner);
            text.wrap("(?:");
            outer
        }
    }
}

/// A greedy bounded interval over `*` or `+` repeats it no more than its
/// lower bound, or once, as Onigmo shortens it.
fn bound_by_inner_star(inner: Quantity, outer: Quantity) -> Quantity {
    let inner_star = matches!(inner.popular(), Some(1 | 2));
    match outer.upper {
        Some(upper) if inner_star && outer.greedy && upper > 1 => Quantity {
            upper: Some(outer.lower.max(1)),
            ..outer
        },
        _ => outer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAR: Quantity = Quantity::greedy(0, None);
    const OPTIONAL: Quantity = Quantity::greedy(0, Some(1));
    const LAZY_PLUS: Quantity = Quantity::lazy(1, None);

    /// `unit` as one that always takes text.
    fn write(unit: &str, quantities: &[Quantity]) -> String {
        super::write(unit, Emptiness::default(), quantities, true).text
    }

    #[test]
    fn keeps_a_repeat_to_end_early_from_the_linear_matcher() {
        let optional_first = Emptiness::PLAIN.or(Emptiness::default());
        for (unit, emptiness, quantity, ending, matching, may_end_early) in [
            (
                "(?:|a)",
                optional_first,
                STAR,
                "(?:(?=)(?:|a))*",
                "(?:|a)*",
                true,
            ),
            (
                "(?:|a)",
                optional_first,
                OPTIONAL,
                "(?:|a)?",
                "(?:|a)?",
                false,
            ),
            (r"\b", Emptiness::PLAIN, STAR, r"\b*", r"\b*", false),
        ] {
            for (ends_early, text) in [(true, ending), (false, matching)] {
                let written = super::write(unit, emptiness, &[quantity], ends_early);
                assert_eq!(
                    (written.text.as_str(), written.may_end_early),
                    (text, may_end_early)
                );
            }
        }
    }

    #[test]
    fn folds_a_quantifier_over_another_as_onigmo_does() {
        assert_eq!(write("a", &[STAR, STAR]), "a*");
        assert_eq!(write("a", &[LAZY_PLUS, OPTIONAL]), "(?:a+?)?");
        assert_eq!(write("a", &[LAZY_PLUS, OPTIONAL, STAR]), "(?:a+?)*");
        assert_eq!(write("a", &[LAZY_PLUS, STAR]), "(?:a+?)*");
        assert_eq!(write("a", &[STAR, Quantity::lazy(0, None)]), "(?:a+)??");
    }

    #[test]
    fn makes_a_possessive_quantifier_atomic_after_folding() {
        let possessive_plus = Quantity {
            possessive: true,
            ..Quantity::greedy(1, None)
        };
        assert_eq!(write("a", &[STAR, possessive_plus]), "(?>a*)");
        assert_eq!(write("a", &[possessive_plus, STAR]), "(?>a+)*");
    }

    #[test]
    fn shortens_a_bounded_interval_over_a_star() {
        assert_eq!(
            write("a", &[STAR, Quantity::greedy(2, Some(3))]),
            "(?:a*){2}"
        );
        assert_eq!(write("a", &[STAR, Quantity::greedy(0, Some(3))]), "a*");
    }
}
