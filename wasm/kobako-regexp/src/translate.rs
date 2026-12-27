//! Pattern and flag translation from Ruby regexp syntax to the
//! `fancy-regex` (regex-crate) dialect.
//!
//! These are pure string transforms with no mruby dependency, so they are
//! unit-tested directly on the host. They carry what MRI reads differently
//! from the engine: per-line anchors, `/m` as DOTALL, the classes each
//! character set option reaches, escapes, stacked quantifiers, folds to
//! several characters, and how named groups capture and are referred to.
//! What the engine cannot answer as MRI would is refused here rather than
//! answered differently.

mod calls;
mod classes;
mod emptiness;
mod fold;
mod pieces;
mod repeat;
mod set;

use std::fmt::Write as _;
use std::ops::Range;

use emptiness::Emptiness;
use pieces::{Charset, Piece, Pieces};
use repeat::Quantity;
use set::FoldedSet;

/// MRI `Regexp` option bits. The Rust gem exposes these rather than
/// the engine's internal mask, so `Regexp#options` reads back as MRI does.
pub(crate) const IGNORECASE: i64 = 1;
pub(crate) const EXTENDED: i64 = 2;
pub(crate) const MULTILINE: i64 = 4;

/// The bits MRI keeps of the options it is given: the three above, then
/// `FIXEDENCODING` and `NOENCODING`, which change no match here.
pub(crate) const OPTION_MASK: i64 = IGNORECASE | EXTENDED | MULTILINE | 16 | 32;

/// Each option bit beside its letter, in the `m`, `i`, `x` order MRI's
/// `Regexp#inspect` appends them.
pub(crate) const FLAG_LETTERS: [(i64, char); 3] =
    [(MULTILINE, 'm'), (IGNORECASE, 'i'), (EXTENDED, 'x')];

/// The option bit `letter` names, or `None` when MRI names no option by it.
pub(crate) fn flag_by_letter(letter: char) -> Option<i64> {
    FLAG_LETTERS
        .iter()
        .find(|&&(_, named)| named == letter)
        .map(|&(bit, _)| bit)
}

/// The option bits a flag string names, or `None` when it carries a letter
/// MRI does not name.
pub(crate) fn parse_flag_string(flags: &str) -> Option<i64> {
    flags.chars().try_fold(0, |options, letter| {
        flag_by_letter(letter).map(|bit| options | bit)
    })
}

/// A source as the engine's pattern.
pub(crate) struct Translated {
    /// Matches wherever MRI does. With an `exact` beside it, it may match
    /// where MRI does not, and never starts later.
    pub(crate) pattern: String,
    /// `None` when `pattern` answers as MRI does.
    pub(crate) exact: Option<Exact>,
}

/// The pattern that answers as MRI does and gives up the engine's linear
/// matching for it: its `^` never matches after a final newline, and its
/// repeats end at a pass that takes nothing.
pub(crate) struct Exact {
    pub(crate) pattern: String,
    /// Whether any match may differ. Otherwise only one reaching the end of a
    /// text that ends in a newline may, by a `^` there.
    pub(crate) anywhere: bool,
}

/// The engine's pattern, or MRI's reason for refusing the source.
///
/// Where the source keeps the linear matching, that searches first: what it
/// does not find, MRI does not either. Where the source gives it up itself,
/// the exact pattern is the only one.
pub(crate) fn pattern(source: &str, options: i64) -> Result<Translated, String> {
    let linear = write_pattern(source, options, None)?;
    if !linear.may_end_early && !linear.bare_line_starts.contains(&true) {
        return Ok(Translated {
            pattern: linear.text,
            exact: None,
        });
    }
    let exact = write_pattern(source, options, Some(&linear.bare_line_starts))?.text;
    Ok(
        if gives_up_linear_matching(source, options & EXTENDED != 0) {
            Translated {
                pattern: exact,
                exact: None,
            }
        } else {
            Translated {
                pattern: linear.text,
                exact: Some(Exact {
                    pattern: exact,
                    anywhere: linear.may_end_early,
                }),
            }
        },
    )
}

/// Whether the source holds what the linear matcher has none of: a
/// look-around, `\Z` among them, an atomic or possessive part, a condition, a
/// reference, `\G` or `\K`. Each but the reference also lets text outside a
/// match decide it, so no first search could be trusted to find MRI's.
fn gives_up_linear_matching(source: &str, extended: bool) -> bool {
    let mut after_repeat = false;
    Pieces::new(source, extended, 0).any(|piece| {
        let possessive = after_repeat && matches!(piece, Piece::Quantifier("+"));
        after_repeat = matches!(piece, Piece::Quantifier(_) | Piece::Interval { .. });
        possessive
            || match piece {
                Piece::Open(text) => text != "(?:",
                Piece::NumberedCondition(_)
                | Piece::NamedCondition { .. }
                | Piece::NumberedReference(_)
                | Piece::NamedReference { .. } => true,
                Piece::Escape {
                    letter,
                    in_class: false,
                    ..
                } => matches!(letter, 'G' | 'K' | 'Z'),
                _ => false,
            }
    })
}

/// A source written once, and where it may differ from MRI.
struct Written {
    text: String,
    /// Whether an empty pass may end a repeat ahead of a later choice.
    may_end_early: bool,
    /// For each `^` in turn, whether it may match with no text after it, as
    /// one after a final newline would.
    bare_line_starts: Vec<bool>,
}

/// The engine's multiline flag is always set so `^` / `$` match per line as
/// in Ruby; Ruby's `/m` maps to the engine's `s` (DOTALL) flag. With
/// `bare_line_starts` the text is exact, each `^` that says so and each
/// repeat matching as MRI's.
fn write_pattern(
    source: &str,
    options: i64,
    bare_line_starts: Option<&[bool]>,
) -> Result<Written, String> {
    let mut out = String::with_capacity(source.len() + 8);
    out.push_str("(?m");
    if options & IGNORECASE != 0 {
        out.push('i');
    }
    if options & EXTENDED != 0 {
        out.push('x');
    }
    if options & MULTILINE != 0 {
        out.push('s');
    }
    out.push(')');
    let extended = options & EXTENDED != 0;
    let names = collect_names(source, extended);
    let captures = if names.is_empty() {
        Pieces::new(source, extended, 0)
            .filter(|piece| matches!(piece, Piece::PlainGroup { .. }))
            .count()
    } else {
        names.iter().map(|(_, numbers)| numbers.len()).sum()
    };
    let has_calls = Pieces::new(source, extended, captures)
        .any(|piece| matches!(piece, Piece::NamedReference { kind: 'g', .. }));
    if has_calls && calls::calls_itself(Pieces::new(source, extended, captures), &names) {
        return Err("a group that calls itself is not supported here".to_string());
    }
    let mut rewriter = Rewriter::new(&names, has_calls, bare_line_starts, out);
    let mut pieces =
        Pieces::new(source, extended, captures).ignoring_case(options & IGNORECASE != 0);
    while let Some(piece) = pieces.next() {
        let folding = cfg!(feature = "unicode") && pieces.ignores_case();
        rewriter.rewrite(piece, folding)?;
    }
    rewriter.finish()
}

/// Each capture name with its group numbers. A named group makes every plain
/// group non-capturing, so only named groups count.
fn collect_names(source: &str, extended: bool) -> Vec<(&str, Vec<usize>)> {
    let mut names: Vec<(&str, Vec<usize>)> = Vec::new();
    let mut number = 0;
    for piece in Pieces::new(source, extended, 0) {
        let Piece::NamedGroup { name, .. } = piece else {
            continue;
        };
        number += 1;
        match names.iter_mut().find(|(existing, _)| *existing == name) {
            Some((_, numbers)) => numbers.push(number),
            None => names.push((name, vec![number])),
        }
    }
    names
}

#[derive(Clone, Copy, PartialEq)]
enum GroupKind {
    Plain,
    LookAround,
    /// `(?(n)a|b)`, whose choices are at most two.
    Condition,
}

/// An open group: where it and what it holds start, and the `)` its isolated
/// options each owe when it closes.
struct OpenGroup {
    start: usize,
    body_start: usize,
    owed_closes: usize,
    kind: GroupKind,
    /// What its alternatives before the one being read may take, and what the
    /// units of that one may.
    earlier: Option<Emptiness>,
    current: Emptiness,
    /// Each `^` with no text after it yet, by its turn: those of the
    /// alternatives before, and those of the one being read.
    earlier_line_starts: Vec<usize>,
    line_starts: Vec<usize>,
}

impl OpenGroup {
    fn new(start: usize, body_start: usize, kind: GroupKind) -> Self {
        Self {
            start,
            body_start,
            owed_closes: 0,
            kind,
            earlier: None,
            current: Emptiness::PLAIN,
            earlier_line_starts: Vec::new(),
            line_starts: Vec::new(),
        }
    }

    fn emptiness(&self) -> Emptiness {
        match (self.kind, self.earlier) {
            (GroupKind::LookAround, _) => Emptiness::PLAIN,
            // A condition with one choice takes nothing where it fails.
            (GroupKind::Condition, None) => self.current.or(Emptiness::PLAIN),
            (_, None) => self.current,
            (_, Some(earlier)) => earlier.or(self.current),
        }
    }

    /// Each `^` in the group that text after the group may still follow.
    /// None in a look-around is, as that text stands elsewhere.
    fn into_line_starts(mut self) -> Vec<usize> {
        if self.kind == GroupKind::LookAround {
            return Vec::new();
        }
        self.earlier_line_starts.append(&mut self.line_starts);
        self.earlier_line_starts
    }

    /// An isolated option holds every alternative after it as a group of its
    /// own, so a condition that has one takes no more here.
    fn begin_alternative(&mut self) -> Result<(), String> {
        if self.kind == GroupKind::Condition && self.earlier.is_some() && self.owed_closes == 0 {
            return Err(pieces::INVALID_CONDITION.to_string());
        }
        self.earlier = Some(self.emptiness());
        self.current = Emptiness::PLAIN;
        Ok(())
    }
}

/// What a written piece means to the repeatable unit a later quantifier reaches
/// back for.
enum Role {
    /// Comments and a class's inside leave the unit in place.
    Inert,
    /// A quantifier keeps the unit, and the state it leaves for the next one.
    Repeat,
    /// An alternation or an isolated option leaves nothing to repeat.
    Boundary,
    Unit,
    /// An anchor the engine repeats no more than a look-around.
    LookAround,
    Opening(GroupKind),
    Closing,
}

impl Role {
    /// Text is a unit of its own outside a class, and part of the class
    /// inside one.
    fn of_text(in_class: bool) -> Self {
        if in_class { Self::Inert } else { Self::Unit }
    }
}

/// How far the quantifiers after the last unit have gone. MRI reads a
/// quantifier that cannot modify them as repeating the quantified unit whole,
/// where the engine refuses it.
#[derive(Clone, Copy, PartialEq)]
enum Repeat {
    None,
    /// `?`, `*` or `+`, which a following `?` or `+` modifies.
    Greedy,
    /// An interval, which a following `?` makes lazy unless it is exact.
    Interval {
        exact: bool,
    },
    Settled,
}

/// Writes the engine's pattern, keeping what a later piece reaches back for.
struct Rewriter<'n, 's> {
    names: &'n [(&'s str, Vec<usize>)],
    /// Whether the source calls a subexpression, so a group may be read at more
    /// than one level.
    has_calls: bool,
    /// For exact text, whether each `^` may match with no text after it.
    exact: Option<&'n [bool]>,
    /// What the text turned out to be, as `Written` tells it.
    may_end_early: bool,
    bare_line_starts: Vec<bool>,
    out: String,
    /// The source itself comes first, so this is never empty.
    groups: Vec<OpenGroup>,
    /// Where the last repeatable unit starts in `out`.
    unit_start: Option<usize>,
    /// What that unit may take, before any quantifier on it.
    unit_emptiness: Emptiness,
    /// Each `^` in that unit with no text after it yet.
    unit_line_starts: Vec<usize>,
    /// The engine refuses to repeat a look-around itself.
    unit_is_look_around: bool,
    /// The look-around a skippable quantifier turned into an alternative,
    /// which a following `?` or `+` rewrites.
    optional_look_around: Option<String>,
    /// The last unit as written, and the quantifiers stacked on it so far.
    quantified_unit: String,
    quantities: Vec<Quantity>,
    repeat: Repeat,
    /// The case-insensitive literal characters read in a row, where they
    /// start in `out`, and where the last of them starts.
    literal_run: String,
    literal_run_start: usize,
    literal_run_last: usize,
    folded_class: Option<FoldedClass>,
    /// Whether the piece being written reads case-insensitively.
    folding: bool,
}

/// The one quantified unit a group holds, as it stood before the group closed.
struct GroupedRepeat {
    unit: String,
    emptiness: Emptiness,
    quantities: Vec<Quantity>,
}

/// A case-insensitive class being read.
#[derive(Default)]
struct FoldedClass {
    /// Where it starts in `out`.
    start: usize,
    /// The characters and ranges written inside it, nested classes' included.
    written: String,
    /// Where in it, from its start, each part was written that MRI folds
    /// within ASCII alone.
    ascii_folded: Vec<Range<usize>>,
}

impl<'n, 's> Rewriter<'n, 's> {
    fn new(
        names: &'n [(&'s str, Vec<usize>)],
        has_calls: bool,
        exact: Option<&'n [bool]>,
        out: String,
    ) -> Self {
        Self {
            names,
            has_calls,
            exact,
            may_end_early: false,
            bare_line_starts: Vec::new(),
            out,
            groups: vec![OpenGroup::new(0, 0, GroupKind::Plain)],
            unit_start: None,
            unit_emptiness: Emptiness::PLAIN,
            unit_line_starts: Vec::new(),
            unit_is_look_around: false,
            optional_look_around: None,
            quantified_unit: String::new(),
            quantities: Vec::new(),
            repeat: Repeat::None,
            literal_run: String::new(),
            literal_run_start: 0,
            literal_run_last: 0,
            folded_class: None,
            folding: false,
        }
    }

    fn finish(mut self) -> Result<Written, String> {
        self.close_literal_run(false)?;
        self.settle_unit();
        let owed = self.groups.iter().map(|group| group.owed_closes).sum();
        self.out.push_str(&")".repeat(owed));
        // A called group is read where other text follows it, or none.
        if self.has_calls {
            self.bare_line_starts.fill(true);
        }
        Ok(Written {
            text: self.out,
            may_end_early: self.may_end_early,
            bare_line_starts: self.bare_line_starts,
        })
    }

    /// `folding` says whether the piece reads case-insensitively, where a
    /// run of literal characters or a class may reach a multi-character fold.
    fn rewrite(&mut self, piece: Piece, folding: bool) -> Result<(), String> {
        match piece {
            Piece::Text(text) if folding && is_literal_char(text) => {
                if self.literal_run.is_empty() {
                    self.literal_run_start = self.out.len();
                }
                self.literal_run_last = self.out.len();
                self.literal_run.push_str(text);
            }
            Piece::Quantifier(_) | Piece::Interval { .. } => self.close_literal_run(true)?,
            _ => self.close_literal_run(false)?,
        }
        self.folding = folding;
        let start = self.out.len();
        if folding && matches!(piece, Piece::ClassOpen(_)) {
            self.folded_class = Some(FoldedClass {
                start,
                ..FoldedClass::default()
            });
        }
        let closes_class = matches!(piece, Piece::ClassClose);
        let writes_in_class = piece.writes_in_class();
        let begins_alternative = matches!(piece, Piece::Text("|"));
        let starts_line = matches!(piece, Piece::Text("^"));
        let emptiness = Emptiness::of(&piece);
        let role = self.push_piece(piece)?;
        if let Some(class) = self.folded_class.as_mut().filter(|_| writes_in_class) {
            class.written.push_str(&self.out[start..]);
        }
        if closes_class {
            self.close_folded_class()?;
        }
        let holds_one_look_around = self.holds_one_look_around();
        let grouped_repeat = match role {
            Role::Closing => self.take_grouped_repeat(),
            _ => None,
        };
        if !matches!(role, Role::Inert | Role::Repeat) {
            self.settle_unit();
            self.repeat = Repeat::None;
            self.unit_is_look_around = false;
            self.optional_look_around = None;
            self.quantities.clear();
        }
        if starts_line {
            self.unit_line_starts.push(self.bare_line_starts.len());
            self.bare_line_starts.push(true);
        }
        match role {
            Role::Inert | Role::Repeat => {}
            Role::Boundary => {
                self.unit_start = None;
                if let Some(group) = self.groups.last_mut() {
                    // What follows an isolated option may be a choice too.
                    group.earlier_line_starts.append(&mut group.line_starts);
                    if begins_alternative {
                        group.begin_alternative()?;
                    }
                }
            }
            Role::Unit => {
                self.unit_start = Some(start);
                self.unit_emptiness = emptiness;
            }
            Role::LookAround => {
                self.unit_start = Some(start);
                self.unit_is_look_around = true;
            }
            Role::Opening(kind) => {
                self.groups
                    .push(OpenGroup::new(start, self.out.len(), kind));
                self.unit_start = None;
            }
            Role::Closing => {
                let group = if self.groups.len() > 1 {
                    self.groups.pop()
                } else {
                    None
                };
                let owed = group.as_ref().map_or(0, |group| group.owed_closes);
                self.unit_is_look_around = group.as_ref().is_some_and(|group| {
                    group.kind == GroupKind::LookAround || holds_one_look_around
                });
                // The engine repeats a choice of nothing, but not nothing.
                if group.as_ref().is_some_and(|group| {
                    group.kind == GroupKind::Plain && group.body_start == self.out.len()
                }) {
                    self.out.push('|');
                }
                self.out.push_str(&")".repeat(owed + 1));
                if let Some(group) = &group {
                    self.unit_emptiness = group.emptiness();
                }
                self.unit_start = group.as_ref().map(|group| group.start);
                self.unit_line_starts = group.map_or_else(Vec::new, OpenGroup::into_line_starts);
                if let Some(repeat) = grouped_repeat {
                    self.quantified_unit = repeat.unit;
                    self.unit_emptiness = repeat.emptiness;
                    self.quantities = repeat.quantities;
                    self.repeat = Repeat::Settled;
                }
            }
        }
        Ok(())
    }

    /// Adds the last unit, repeated as it finally is, to the alternative it
    /// stands in, and leaves none. One that always takes text follows each
    /// `^` before it, and none within it.
    fn settle_unit(&mut self) {
        let emptiness = self
            .quantities
            .iter()
            .fold(self.unit_emptiness, |emptiness, quantity| {
                emptiness.repeated(*quantity)
            });
        if let Some(group) = self.groups.last_mut() {
            group.current = group.current.then(emptiness);
            if !emptiness.possible {
                for line_start in group.line_starts.drain(..) {
                    self.bare_line_starts[line_start] = false;
                }
            }
            group.line_starts.append(&mut self.unit_line_starts);
        }
        self.unit_emptiness = Emptiness::PLAIN;
    }

    /// Whether the innermost group captures nothing and holds a look-around
    /// alone, which the engine repeats no more than the look-around itself.
    fn holds_one_look_around(&self) -> bool {
        self.unit_is_look_around
            && self.groups.last().is_some_and(|group| {
                group.earlier.is_none()
                    && self.unit_start == Some(group.body_start)
                    && self.out[group.start..group.body_start].ends_with(':')
            })
    }

    /// A non-capturing group that holds nothing but one quantified unit is
    /// that quantified unit to MRI, so a quantifier after the group folds
    /// with the ones inside it. Called as the group closes, before its
    /// quantifiers are forgotten.
    fn take_grouped_repeat(&mut self) -> Option<GroupedRepeat> {
        let group = self.groups.last().filter(|_| self.groups.len() > 1)?;
        let opener = "(?:";
        let holds_one_unit = group.owed_closes == 0
            && self.out[group.start..].starts_with(opener)
            && self.unit_start == Some(group.start + opener.len());
        if !holds_one_unit || self.quantities.is_empty() {
            return None;
        }
        Some(GroupedRepeat {
            unit: std::mem::take(&mut self.quantified_unit),
            emptiness: self.unit_emptiness,
            quantities: std::mem::take(&mut self.quantities),
        })
    }

    fn push_piece(&mut self, piece: Piece) -> Result<Role, String> {
        let named = !self.names.is_empty();
        Ok(match piece {
            Piece::Comment(text) => {
                self.out.push_str(text);
                if text.starts_with('#') && !text.ends_with('\n') {
                    self.out.push('\n');
                }
                // A `?` or `+` modifies only the quantifier it touches. MRI
                // drops the comments before it reads, so a blank alone parts them.
                if self.repeat != Repeat::None
                    && text.starts_with(|c: char| c.is_ascii_whitespace())
                {
                    self.repeat = Repeat::Settled;
                }
                Role::Inert
            }
            Piece::ClassText(text) => {
                self.out.push_str(text);
                Role::Inert
            }
            Piece::ClassClose => {
                self.out.push(']');
                Role::Inert
            }
            Piece::Escape {
                letter,
                in_class: true,
                charset,
            } => {
                self.push_escape(letter, true, charset)?;
                Role::Inert
            }
            Piece::Char { value, in_class } => {
                self.push_code_point(value);
                Role::of_text(in_class)
            }
            Piece::CodePoints { body, in_class } => {
                for hex in body.split_whitespace() {
                    let value = u32::from_str_radix(hex, 16)
                        .map_err(|_| "invalid Unicode escape".to_string())?;
                    self.push_code_point(value);
                }
                Role::of_text(in_class)
            }
            Piece::Property {
                name,
                negated,
                in_class,
            } => {
                if let Some(class) = classes::property(name, negated) {
                    self.out.push_str(&class);
                } else {
                    let letter = if negated { 'P' } else { 'p' };
                    let _ = write!(self.out, r"\{letter}{{{name}}}");
                }
                Role::of_text(in_class)
            }
            Piece::PosixBracket {
                name,
                negated,
                charset,
            } => {
                let start = self.out.len();
                self.out
                    .push_str(&classes::posix_bracket(name, negated, charset)?);
                if classes::is_ascii_posix_bracket(name, charset) {
                    self.fold_within_ascii(start, true);
                }
                Role::Inert
            }
            Piece::Quantifier(text) => {
                let modifies = matches!(
                    (self.repeat, text),
                    (Repeat::Greedy, "?" | "+") | (Repeat::Interval { exact: false }, "?")
                );
                if modifies {
                    self.modify_repeat(text);
                } else {
                    self.repeat_unit(match text {
                        "?" => Quantity::greedy(0, Some(1)),
                        "*" => Quantity::greedy(0, None),
                        _ => Quantity::greedy(1, None),
                    });
                    self.repeat = Repeat::Greedy;
                }
                Role::Repeat
            }
            Piece::Interval { lower, upper } => {
                let quantity = read_interval(lower, upper)?;
                self.repeat_unit(quantity);
                self.repeat = Repeat::Interval {
                    exact: upper.is_none(),
                };
                Role::Repeat
            }
            Piece::Text("|") => {
                self.out.push('|');
                Role::Boundary
            }
            Piece::Text("^")
                if self
                    .exact
                    .is_some_and(|bare| bare[self.bare_line_starts.len()]) =>
            {
                self.out.push_str(r"^(?:(?!\z)|\A)");
                Role::LookAround
            }
            Piece::Close => Role::Closing,
            Piece::Options {
                letters,
                scoped: false,
            } => {
                push_options(letters, &mut self.out);
                if let Some(group) = self.groups.last_mut() {
                    group.owed_closes += 1;
                }
                Role::Boundary
            }
            Piece::Options {
                letters,
                scoped: true,
            } => {
                push_options(letters, &mut self.out);
                Role::Opening(GroupKind::Plain)
            }
            Piece::Open(text) => {
                self.out.push_str(text);
                let looks_around = ["(?=", "(?!", "(?<=", "(?<!"]
                    .iter()
                    .any(|opener| text.starts_with(opener));
                Role::Opening(if looks_around {
                    GroupKind::LookAround
                } else {
                    GroupKind::Plain
                })
            }
            Piece::NamedGroup { text, .. } => {
                self.out.push_str(text);
                Role::Opening(GroupKind::Plain)
            }
            // Beside a named group it captures nothing, so a negative look-behind
            // may hold it.
            Piece::PlainGroup {
                in_negative_look_behind,
            } => {
                if in_negative_look_behind && !named {
                    return Err(pieces::LOOK_BEHIND_REFUSAL.to_string());
                }
                self.out.push_str(if named { "(?:" } else { "(" });
                Role::Opening(GroupKind::Plain)
            }
            Piece::NumberedCondition(text) => {
                if named {
                    return Err(NUMBERED_REFERENCE.to_string());
                }
                self.out.push_str(text);
                Role::Opening(GroupKind::Condition)
            }
            // The engine has no condition by name, and MRI asks a shared name's
            // first group alone.
            Piece::NamedCondition { text, name } => {
                match self.names.iter().find(|(existing, _)| *existing == name) {
                    Some((_, numbers)) => {
                        self.out.push_str("(?(");
                        self.out.push_str(&numbers[0].to_string());
                        self.out.push(')');
                    }
                    None => self.out.push_str(text),
                }
                Role::Opening(GroupKind::Condition)
            }
            Piece::Text(text) | Piece::ClassOpen(text) => {
                self.out.push_str(text);
                Role::Unit
            }
            Piece::LiteralBrace => {
                self.out.push_str(r"\{");
                Role::Unit
            }
            Piece::Escape {
                letter: letter @ ('b' | 'B'),
                in_class: false,
                charset,
            } => {
                let start = self.out.len();
                self.out.push_str(&classes::word_boundary(letter, charset)?);
                if charset == Charset::Ascii {
                    self.fold_within_ascii(start, false);
                }
                Role::Unit
            }
            // The engine's own reaches back over every final newline, where
            // MRI's passes over one.
            Piece::Escape {
                letter: 'Z',
                in_class: false,
                ..
            } => {
                self.out.push_str(r"(?=\n?\z)");
                Role::LookAround
            }
            Piece::Escape {
                letter,
                in_class: false,
                charset,
            } => {
                self.push_escape(letter, false, charset)?;
                match letter {
                    'G' | 'K' => Role::LookAround,
                    _ => Role::Unit,
                }
            }
            Piece::NumberedReference(text) => {
                if named {
                    return Err(NUMBERED_REFERENCE.to_string());
                }
                self.out.push_str(text);
                Role::Unit
            }
            Piece::NamedReference {
                kind: 'k',
                name: leveled,
                ..
            } if split_level(leveled).is_some() => {
                let (name, level) = split_level(leveled).expect("the guard split it");
                self.push_leveled_reference(name, level)?;
                Role::Unit
            }
            Piece::NamedReference { text, kind, name } => {
                if named && is_group_number(name) {
                    return Err(NUMBERED_REFERENCE.to_string());
                }
                match (kind, find_shared_numbers(self.names, name)) {
                    ('g', Some(_)) => {
                        return Err(format!("multiplex definition name <{name}> call"));
                    }
                    (_, Some(numbers)) => push_each_group(numbers, &mut self.out),
                    _ => self.out.push_str(text),
                }
                Role::Unit
            }
            Piece::Refused(reason) => return Err(reason.to_string()),
        })
    }

    /// `\k<name+level>` names the group at a recursion level relative to the
    /// reference. With no subexpression call there is one level, so level zero
    /// is the group itself and any other level matches nothing. The engine
    /// has no levels, so a pattern with a call, or a name several groups share,
    /// is refused.
    fn push_leveled_reference(&mut self, name: &str, level: i64) -> Result<(), String> {
        if self.has_calls || find_shared_numbers(self.names, name).is_some() {
            return Err("a backreference with a level is not supported here".to_string());
        }
        if !self.names.is_empty() && is_group_number(name) {
            return Err(NUMBERED_REFERENCE.to_string());
        }
        if level == 0 {
            let _ = write!(self.out, r"\k<{name}>");
        } else {
            self.out.push_str("(?!)");
        }
        Ok(())
    }

    fn push_escape(
        &mut self,
        letter: char,
        in_class: bool,
        charset: Charset,
    ) -> Result<(), String> {
        let start = self.out.len();
        match (classes::shorthand(letter, in_class, charset)?, letter) {
            (Some(replacement), _) => self.out.push_str(&replacement),
            // A word's edge to the engine, and themselves to MRI.
            (None, '<' | '>') => self.out.push(letter),
            (None, 'e') if in_class => self.push_code_point(0x1b),
            (None, 'b') if in_class => self.push_code_point(0x08),
            (None, _) => {
                self.out.push('\\');
                self.out.push(letter);
            }
        }
        if classes::is_ascii_word(letter, charset) {
            self.fold_within_ascii(start, in_class);
        }
        Ok(())
    }

    /// Keeps an ASCII class just written from reaching beyond ASCII, where the
    /// engine adds `ſ` to `s` and `K` (Kelvin) to `k`. Outside a class it is
    /// shielded from case-insensitivity, as each holds both cases already;
    /// inside one the class works out what it holds as it closes.
    fn fold_within_ascii(&mut self, start: usize, in_class: bool) {
        if !self.folding {
            return;
        }
        if !in_class {
            self.out.insert_str(start, "(?-i:");
            self.out.push(')');
        } else if let Some(class) = self.folded_class.as_mut() {
            class
                .ascii_folded
                .push(start - class.start..self.out.len() - class.start);
        }
    }

    fn push_code_point(&mut self, value: u32) {
        let _ = write!(self.out, r"\x{{{value:X}}}");
    }

    /// Writes a quantifier that repeats the unit before it, folded with the
    /// quantifiers already on it. The engine repeats no look-around, and
    /// repeating one changes nothing but whether it is tried, so one tried at
    /// least once stands alone and one that may be skipped becomes an
    /// alternative with nothing. That alternative is what `{0}` repeats, so
    /// it is never tried and its groups still count.
    fn repeat_unit(&mut self, quantity: Quantity) {
        self.optional_look_around = None;
        let Some(start) = self.unit_start else {
            self.out
                .push_str(&repeat::write("", Emptiness::PLAIN, &[quantity], true).text);
            return;
        };
        if self.unit_is_look_around {
            if quantity.lower == 0 {
                let look_around = self.out.split_off(start);
                let _ = write!(self.out, "(?:{look_around}|)");
                self.optional_look_around = Some(look_around);
                self.unit_is_look_around = false;
            }
            if quantity.upper != Some(0) {
                return;
            }
            self.optional_look_around = None;
        }
        if self.quantities.is_empty() {
            self.quantified_unit = self.out[start..].to_string();
        }
        self.quantities.push(quantity);
        self.write_quantified_unit(start);
    }

    /// A `?` or `+` that makes the quantifier before it lazy or possessive.
    fn modify_repeat(&mut self, modifier: &str) {
        self.repeat = Repeat::Settled;
        if self.unit_is_look_around {
            return;
        }
        let Some(start) = self.unit_start else {
            self.out.push_str(modifier);
            return;
        };
        if let Some(look_around) = self.optional_look_around.take() {
            self.out.truncate(start);
            let form = if modifier == "?" {
                "(?:|{})"
            } else {
                "(?>{}|)"
            };
            self.out.push_str(&form.replace("{}", &look_around));
            return;
        }
        if let Some(last) = self.quantities.last_mut() {
            if modifier == "?" {
                last.greedy = false;
            } else {
                last.possessive = true;
            }
            self.write_quantified_unit(start);
        }
    }

    /// Rewrites the run of literal characters just written so it also
    /// matches every spelling its folds join to. MRI splits the last
    /// character off a run a quantifier follows, so that one is spelled
    /// alone and stays the unit the quantifier repeats.
    fn close_literal_run(&mut self, split_last: bool) -> Result<(), String> {
        if self.literal_run.is_empty() {
            return Ok(());
        }
        let run = std::mem::take(&mut self.literal_run);
        let last_len = run.chars().next_back().map_or(0, char::len_utf8);
        let (head, last) = if split_last {
            run.split_at(run.len() - last_len)
        } else {
            (run.as_str(), "")
        };
        let head_spelling = fold::expand_run(head)?;
        let last_spelling = fold::expand_run(last)?;
        if head_spelling.is_none() && last_spelling.is_none() {
            return Ok(());
        }
        self.out.truncate(self.literal_run_start);
        self.out.push_str(head_spelling.as_deref().unwrap_or(head));
        let last_start = self.out.len();
        self.out.push_str(last_spelling.as_deref().unwrap_or(last));
        self.unit_start = Some(if split_last {
            last_start
        } else {
            self.literal_run_start
        });
        Ok(())
    }

    /// Writes a class as what it holds once folded, with the fold of each
    /// character it writes that folds to several as an alternative. A negated
    /// class adds none, and neither does a set it names, such as `\W`, whose
    /// folds MRI adds for some texts and not for others.
    fn close_folded_class(&mut self) -> Result<(), String> {
        let Some(class) = self.folded_class.take() else {
            return Ok(());
        };
        let text = self.out.split_off(class.start);
        let set = FoldedSet::read(&text, &class.written, &class.ascii_folded)?;
        self.out.push_str(&set.write());
        let folds = fold::class_folds(|c| set.writes(c));
        if !folds.is_empty() {
            self.out.insert_str(class.start, "(?:");
            let _ = write!(self.out, "|{})", folds.join("|"));
        }
        Ok(())
    }

    fn write_quantified_unit(&mut self, start: usize) {
        self.out.truncate(start);
        let repeated = repeat::write(
            &self.quantified_unit,
            self.unit_emptiness,
            &self.quantities,
            self.exact.is_some(),
        );
        self.out.push_str(&repeated.text);
        self.may_end_early |= repeated.may_end_early;
    }
}

/// A single character MRI reads as itself, and so as part of a string.
fn is_literal_char(text: &str) -> bool {
    let mut chars = text.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if !matches!(c, '|' | '.' | '^' | '$'))
}

/// MRI's ceiling on an interval bound, under Onigmo's name.
const ONIG_MAX_REPEAT_NUM: u64 = 100_000;

/// An interval's bounds as MRI reads them: no lower bound is zero, `{n}` is
/// exact and `{n,}` has no upper bound.
fn read_interval(lower: &str, upper: Option<&str>) -> Result<Quantity, String> {
    let bound = |text: &str| -> Result<u64, String> {
        match text.parse::<u64>() {
            Ok(number) if number <= ONIG_MAX_REPEAT_NUM => Ok(number),
            _ => Err("too big number for repeat range".to_string()),
        }
    };
    let lower_bound = if lower.is_empty() { 0 } else { bound(lower)? };
    let upper_bound = match upper {
        None => Some(lower_bound),
        Some("") => None,
        Some(upper) => Some(bound(upper)?),
    };
    if upper_bound.is_some_and(|upper| upper < lower_bound) {
        return Err("upper is smaller than lower in repeat range".to_string());
    }
    Ok(Quantity::greedy(lower_bound, upper_bound))
}

const NUMBERED_REFERENCE: &str = "numbered backref/call is not allowed. (use name)";

/// Always as `(?on-off:`, since MRI holds an option through the alternatives
/// that follow it, where the engine ends it at the next `|`. Ruby's `m` is the
/// engine's `s`; the character set letters are read while rewriting classes.
fn push_options(letters: &str, out: &mut String) {
    let (on, off) = letters.split_once('-').unwrap_or((letters, ""));
    let engine_letters = |letters: &str| -> String {
        letters
            .chars()
            .filter(|letter| !"-dau".contains(*letter))
            .map(|letter| if letter == 'm' { 's' } else { letter })
            .collect()
    };
    out.push_str("(?");
    out.push_str(&engine_letters(on));
    let off = engine_letters(off);
    if !off.is_empty() {
        out.push('-');
        out.push_str(&off);
    }
    out.push(':');
}

fn find_shared_numbers<'n>(names: &'n [(&str, Vec<usize>)], name: &str) -> Option<&'n [usize]> {
    names
        .iter()
        .find(|(existing, numbers)| *existing == name && numbers.len() > 1)
        .map(|(_, numbers)| numbers.as_slice())
}

/// MRI tries a shared name's groups from the last, settling on the first that
/// matches: an atomic alternation, since it never returns to try another.
fn push_each_group(numbers: &[usize], out: &mut String) {
    out.push_str("(?>");
    for (position, number) in numbers.iter().rev().enumerate() {
        if position > 0 {
            out.push('|');
        }
        out.push('\\');
        out.push_str(&number.to_string());
    }
    out.push(')');
}

/// `name+level` or `name-level` split apart, for a name that is not empty.
fn split_level(reference: &str) -> Option<(&str, i64)> {
    let first = reference.chars().next()?.len_utf8();
    let sign = reference[first..].rfind(['+', '-'])? + first;
    let (name, level) = reference.split_at(sign);
    let digits = &level[1..];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let magnitude = digits.parse::<i64>().ok()?;
    Some((
        name,
        if level.starts_with('-') {
            -magnitude
        } else {
            magnitude
        },
    ))
}

fn is_group_number(name: &str) -> bool {
    let digits = name.strip_prefix('-').unwrap_or(name);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    // @behavior RX-168
    #[test]
    fn pattern_always_enables_multiline_for_ruby_anchors() {
        assert_eq!(translate("abc", 0), "(?m)abc");
    }

    #[test]
    fn a_line_start_text_always_follows_needs_no_exact_pattern() {
        let bare = |source: &str| {
            write_pattern(source, 0, None)
                .expect("the pattern is not refused")
                .bare_line_starts
        };
        for source in [
            "^a",
            "(^)a",
            "(?:^> .*\n)+",
            r"^\s*a",
            "(?:^|^b)+a",
            "^(?:a|b)",
            "^$\n[a]",
            "^a{2}",
        ] {
            assert!(!bare(source).contains(&true), "{source}");
        }
        for source in [
            "^",
            "a^",
            "^a?",
            "^a*",
            "(?:a^)",
            "(?:a^)+",
            "^|a",
            "a|^",
            "^(?:a|)",
            "^(?i)a|",
            "^a{0}",
            "(?=^)a",
            "(?<=^)a",
            "(a)?^(?(1)a)",
            r"(a)^\1",
            r"(?<n>^)a\g<n>",
            "^(?=a)",
            r"^\z",
        ] {
            assert!(bare(source).contains(&true), "{source}");
        }
    }

    #[test]
    fn an_exact_pattern_stands_beside_one_the_linear_matcher_takes() {
        let exact = |source: &str| {
            let translated = pattern(source, 0).expect("the pattern is not refused");
            let exact = translated
                .exact
                .map(|exact| (exact.pattern, exact.anywhere));
            (translated.pattern, exact)
        };
        let line_start = r"^(?:(?!\z)|\A)";
        assert_eq!(
            exact("(?:a?|b)+"),
            (
                "(?m)(?:a?|b)+".to_string(),
                Some(("(?m)(?:(?=)(?:a?|b))+".to_string(), true)),
            )
        );
        assert_eq!(
            exact("a^"),
            (
                "(?m)a^".to_string(),
                Some((format!("(?m)a{line_start}"), false))
            )
        );
        assert_eq!(exact("(?=a)a^"), (format!("(?m)(?=a)a{line_start}"), None));
        assert_eq!(
            exact(r"(?:a?|b)+\Z"),
            (r"(?m)(?:(?=)(?:a?|b))+(?=\n?\z)".to_string(), None)
        );
    }

    // @behavior RX-169
    #[test]
    fn pattern_maps_options_to_inline_flags() {
        assert_eq!(translate("abc", IGNORECASE), "(?mi)abc");
        assert_eq!(translate("abc", EXTENDED), "(?mx)abc");
        // Ruby /m is DOTALL, which the regex crate spells `s`.
        assert_eq!(translate("abc", MULTILINE), "(?ms)abc");
        assert_eq!(
            translate("abc", IGNORECASE | EXTENDED | MULTILINE),
            "(?mixs)abc"
        );
    }

    // @behavior RX-170
    #[test]
    fn rewrites_shorthand_classes_outside_a_class() {
        assert_eq!(translate(r"\d+", 0), r"(?m)[0-9]+");
        assert_eq!(translate(r"\w", 0), r"(?m)[0-9A-Za-z_]");
        assert_eq!(translate(r"\D", 0), r"(?m)[^0-9]");
        assert_eq!(translate(r"\s", 0), r"(?m)[\x20\t\n\x0b\x0c\r]");
    }

    // @behavior RX-171
    #[test]
    fn rewrites_shorthand_inside_a_character_class() {
        assert_eq!(translate(r"[\d]", 0), r"(?m)[0-9]");
        assert_eq!(translate(r"[a\dz]", 0), r"(?m)[a0-9z]");
        assert_eq!(translate(r"[^\d]", 0), r"(?m)[^0-9]");
    }

    // @behavior RX-172
    #[test]
    fn nests_a_negated_shorthand_inside_a_class() {
        assert_eq!(translate(r"[\D]", 0), r"(?m)[[^0-9]]");
        assert_eq!(translate(r"[a\W]", 0), r"(?m)[a[^0-9A-Za-z_]]");
        assert_eq!(translate(r"[\S]", 0), r"(?m)[[^\x20\t\n\x0b\x0c\r]]");
    }

    #[test]
    fn reads_a_character_set_option_until_its_group_closes() {
        assert_eq!(
            translate(r"(?a:\w)\w", 0),
            r"(?m)(?:[0-9A-Za-z_])[0-9A-Za-z_]"
        );
        assert_eq!(translate(r"(?ia)a", 0), r"(?m)(?i:a)");
        assert_eq!(translate(r"[[:^ascii:]x]", 0), r"(?m)[[[:^ascii:]]x]");
        assert_eq!(translate(r"(?a)[[:alpha:]]", 0), r"(?m)(?:[[[:alpha:]]])");
        assert_eq!(translate(r"[:alpha:]", 0), r"(?m)[:alpha:]");
        assert!(pattern("[[:Alpha:]]", 0).is_err());
    }

    #[test]
    fn spells_an_ascii_word_boundary_with_look_arounds() {
        let word = "[0-9A-Za-z_]";
        assert_eq!(
            translate(r"(?a)\b", 0),
            format!("(?m)(?:(?:(?<={word})(?!{word})|(?<!{word})(?={word})))")
        );
    }

    #[cfg(feature = "unicode")]
    #[test]
    fn reads_unicode_classes_under_the_unicode_option() {
        assert_eq!(translate(r"(?u)\d", 0), r"(?m)(?:[\p{Nd}])");
        assert_eq!(translate(r"(?u)[\d]", 0), r"(?m)(?:[\p{Nd}])");
        assert_eq!(translate(r"[[:^alpha:]]", 0), r"(?m)[[^\p{Alphabetic}]]");
        assert_eq!(
            translate(r"[[:graph:]]", 0),
            r"(?m)[[^\p{Zs}\p{Zl}\p{Zp}\p{Cc}\p{Cn}\p{Cs}]]"
        );
    }

    #[test]
    fn writes_an_ascii_property_as_a_class() {
        assert_eq!(translate(r"\p{XDigit}", 0), r"(?m)[0-9A-Fa-f]");
        assert_eq!(translate(r"[x\P{x_digit}]", 0), r"(?m)[x[^0-9A-Fa-f]]");
        assert_eq!(translate(r"\p{^ASCII}", 0), r"(?m)[^\x00-\x7F]");
    }

    #[cfg(feature = "unicode")]
    #[test]
    fn writes_a_property_the_engine_reads_differently_as_onigmo_does() {
        assert_eq!(translate(r"\p{Unknown}", 0), r"(?m)[\p{Cn}\p{Co}]");
        assert_eq!(translate(r"\P{Alpha}", 0), r"(?m)\P{Alpha}");
    }

    #[cfg(not(feature = "unicode"))]
    #[test]
    fn refuses_a_class_that_reads_unicode_without_the_unicode_build() {
        assert!(pattern(r"(?u)\w", 0).is_err());
        assert!(pattern(r"[[:alpha:]]", 0).is_err());
        assert!(pattern(r"(?u)a", 0).is_ok());
    }

    // @behavior RX-173
    #[test]
    fn leaves_an_escaped_backslash_as_a_literal() {
        // `\\d` is a literal backslash then `d`, not a shorthand class.
        assert_eq!(translate(r"\\d", 0), r"(?m)\\d");
    }

    // @behavior RX-174
    #[test]
    fn leaves_non_shorthand_escapes_untouched() {
        assert_eq!(translate(r"\Aword\z", 0), r"(?m)\Aword\z");
        assert_eq!(translate(r"a\.b", 0), r"(?m)a\.b");
        assert_eq!(translate(r"[\n]", 0), r"(?m)[\n]");
    }

    // @behavior RX-273
    #[test]
    fn counts_only_what_really_opens_a_group() {
        let names = |source, options| {
            collect_names(source, options & EXTENDED != 0)
                .into_iter()
                .map(|(name, numbers)| (name.to_string(), numbers))
                .collect::<Vec<_>>()
        };
        let n_only = vec![("n".to_string(), vec![1])];

        assert_eq!(names(r"(?<n>a)(?#(?<m>b))", 0), n_only);
        assert_eq!(names(r"(?<n>a)[(?<m>b)]", 0), n_only);
        assert_eq!(names(r"(?<n>a)\(?<m>b", 0), n_only);
        assert_eq!(names("(?<n>a) # (?<m>b)\n", EXTENDED), n_only);
        assert_eq!(names(r"(?<=a)(?<!b)(?<n>a)", 0), n_only);
        assert_eq!(names("(?x)(?<n>a) # (?<m>b)\n", 0), n_only);
        assert_eq!(names("(?x:(?<n>a) # (?<m>b)\n)", 0), n_only);
        assert_eq!(names("(?<n>a)(?x:#\n)#(?<n>b)", 0).len(), 1);
        assert_eq!(
            names("(?x)(?<n>a)(?-x)#(?<m>b)", 0),
            vec![("n".to_string(), vec![1]), ("m".to_string(), vec![2])]
        );
    }

    // @behavior RX-274
    #[test]
    fn rewrites_a_backreference_by_a_shared_name_from_its_last_group() {
        assert_eq!(
            translate(r"(?<n>a)(b)(?<m>c)(?<n>d)\k<n>\k'n'\k<m>", 0),
            r"(?m)(?<n>a)(?:b)(?<m>c)(?<n>d)(?>\3|\1)(?>\3|\1)\k<m>"
        );
    }

    #[test]
    fn folds_the_quantifier_after_a_group_holding_one_quantified_unit() {
        assert_eq!(translate("(?:(?:a+?)?)*", 0), "(?m)(?:a+?)*");
        assert_eq!(translate("(?:a*)*", 0), "(?m)a*");
        assert_eq!(translate("(?:ab*)*", 0), "(?m)(?:ab*)*");
    }

    #[test]
    fn repeats_what_takes_nothing_as_the_engine_can() {
        assert_eq!(translate("(?:)+", 0), "(?m)(?:|)+");
        assert_eq!(translate(r"\G+a", 0), r"(?m)\Ga");
        assert_eq!(translate("(?=(a)){0}a", 0), "(?m)(?:(?=(a))|){0}a");
    }

    #[test]
    fn refuses_a_condition_the_engine_reads_wider_than_onigmo() {
        assert!(pattern("(a)(?(1)b|c|d)", 0).is_err());
        assert!(pattern("(?(a)b)", 0).is_err());
        assert!(pattern("(a)(?(1)b(?i)c|d|e)", 0).is_ok());
    }

    #[test]
    fn reads_a_backreference_level_without_recursion() {
        assert_eq!(translate(r"(?<n>a)\k<n+0>", 0), r"(?m)(?<n>a)\k<n>");
        assert_eq!(translate(r"(a)\k<-1+0>\k<1-1>", 0), r"(?m)(a)\k<-1>(?!)");
        assert!(pattern(r"(?<n>a)\k<n+0>\g<n>", 0).is_err());
        assert!(pattern(r"(?<n>a)(?<n>b)\k<n+0>", 0).is_err());
        assert_eq!(split_level("-1"), None);
        assert_eq!(split_level("n+"), None);
    }

    fn translate(source: &str, options: i64) -> String {
        pattern(source, options)
            .expect("the pattern is not refused")
            .pattern
    }
}
