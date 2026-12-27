//! Which groups a pattern's subexpression calls reach.

use super::pieces::Piece;

/// The number the whole pattern goes by.
const WHOLE: usize = 0;

/// Whether some group calls itself, directly or through another. A group
/// reaches what it holds and what it calls, so one does exactly when what
/// they reach comes back around.
///
/// The engine keeps one capture per group whatever the depth and bounds the
/// depth itself, so past a call or two it answers differently from MRI.
pub(super) fn calls_itself<'a>(
    pieces: impl Iterator<Item = Piece<'a>>,
    names: &[(&str, Vec<usize>)],
) -> bool {
    // Each reach, from the capturing group it stands in.
    let mut reaches: Vec<(usize, usize)> = Vec::new();
    let mut open = vec![WHOLE];
    let mut captures = 0;
    for piece in pieces {
        let within = open.last().copied().unwrap_or(WHOLE);
        match piece {
            Piece::NamedReference {
                kind: 'g', name, ..
            } => reaches.extend(called_group(name, captures, names).map(|called| (within, called))),
            Piece::PlainGroup { .. } if !names.is_empty() => open.push(within),
            Piece::PlainGroup { .. } | Piece::NamedGroup { .. } => {
                captures += 1;
                reaches.push((within, captures));
                open.push(captures);
            }
            Piece::Open(_)
            | Piece::Options { scoped: true, .. }
            | Piece::NumberedCondition(_)
            | Piece::NamedCondition { .. } => open.push(within),
            Piece::Close => {
                open.pop();
            }
            _ => {}
        }
    }
    // The engine refuses a call to a group the pattern lacks.
    reaches.retain(|&(_, called)| called <= captures);
    comes_back_around(&reaches, captures + 1)
}

/// The group a call names, by name, number, or distance from the call.
fn called_group(name: &str, captures: usize, names: &[(&str, Vec<usize>)]) -> Option<usize> {
    if let Some((_, numbers)) = names.iter().find(|(existing, _)| *existing == name) {
        return numbers.first().copied();
    }
    if let Some(back) = name.strip_prefix('-') {
        (captures + 1).checked_sub(back.parse().ok()?)
    } else if let Some(ahead) = name.strip_prefix('+') {
        captures.checked_add(ahead.parse().ok()?)
    } else {
        name.parse().ok()
    }
}

/// Whether following what each group reaches leads back to it: taking away the
/// groups nothing reaches, over and over, then leaves some behind.
fn comes_back_around(reaches: &[(usize, usize)], groups: usize) -> bool {
    let mut reached_from = vec![Vec::new(); groups];
    let mut reached_by = vec![0_usize; groups];
    for &(from, to) in reaches {
        reached_from[from].push(to);
        reached_by[to] += 1;
    }
    let mut unreached: Vec<usize> = (0..groups)
        .filter(|&group| reached_by[group] == 0)
        .collect();
    let mut left = groups;
    while let Some(group) = unreached.pop() {
        left -= 1;
        for &to in &reached_from[group] {
            reached_by[to] -= 1;
            if reached_by[to] == 0 {
                unreached.push(to);
            }
        }
    }
    left > 0
}
