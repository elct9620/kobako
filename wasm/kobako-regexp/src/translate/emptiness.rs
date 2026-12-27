//! Whether a part of a pattern may match no text, and whether it may do so
//! while a later choice would take some. MRI leaves an unbounded repeat at the
//! first pass that takes nothing; the engine's linear matcher tries the later
//! choice instead, and only its backtracking one leaves as MRI does.

use super::pieces::Piece;
use super::repeat::Quantity;

/// Read loosely where a pattern leaves it open: a part wrongly called
/// `preferred` costs speed and never the answer.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct Emptiness {
    pub(super) possible: bool,
    /// Taking nothing may come before a choice that takes text.
    pub(super) preferred: bool,
}

impl Emptiness {
    /// A part that always takes text.
    const NEVER: Self = Self {
        possible: false,
        preferred: false,
    };
    /// A part with no later choice than taking nothing.
    pub(super) const PLAIN: Self = Self {
        possible: true,
        preferred: false,
    };
    const PREFERRED: Self = Self {
        possible: true,
        preferred: true,
    };

    /// What a piece that is a unit of its own may take.
    pub(super) fn of(piece: &Piece) -> Self {
        match piece {
            Piece::Text("^" | "$") | Piece::NumberedReference(_) => Self::PLAIN,
            Piece::Escape {
                letter: 'A' | 'b' | 'B' | 'z' | 'Z' | 'G' | 'K',
                in_class: false,
                ..
            } => Self::PLAIN,
            // A called group is read elsewhere, so it may hold anything.
            Piece::NamedReference { kind: 'g', .. } => Self::PREFERRED,
            Piece::NamedReference { .. } => Self::PLAIN,
            _ => Self::NEVER,
        }
    }

    /// Whether a repeat over the part may meet an empty pass too early.
    pub(super) fn comes_early(self) -> bool {
        self.possible && self.preferred
    }

    /// This part, then `next`.
    pub(super) fn then(self, next: Self) -> Self {
        Self {
            possible: self.possible && next.possible,
            preferred: self.preferred || next.preferred,
        }
    }

    /// This part, or else `later`.
    pub(super) fn or(self, later: Self) -> Self {
        Self {
            possible: self.possible || later.possible,
            preferred: self.possible || later.comes_early(),
        }
    }

    pub(super) fn repeated(self, quantity: Quantity) -> Self {
        let possible = self.possible || quantity.lower == 0;
        Self {
            possible,
            preferred: self.comes_early() || (possible && !quantity.greedy),
        }
    }
}
