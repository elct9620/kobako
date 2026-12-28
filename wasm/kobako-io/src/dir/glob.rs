//! The paths a `Dir.glob` pattern names, matched as CRuby's `dir.c` matches
//! them on Linux: each segment between separators is literal, a wildcard,
//! braces, or `**/`, the walk visits a directory's entries in order, descending
//! into each before the next, and braces expand where it meets them.

use std::ffi::{CStr, OsStr};
use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;

/// The `File::Constants` matching flags, with CRuby's values on Linux. A glob
/// reads only `FNM_NOESCAPE` and `FNM_DOTMATCH`; Linux matches case
/// sensitively and a glob always matches by path and expands braces, so the
/// others change nothing.
pub(super) const FNM: [(&CStr, i64); 7] = [
    (c"FNM_NOESCAPE", FNM_NOESCAPE),
    (c"FNM_PATHNAME", 2),
    (c"FNM_DOTMATCH", FNM_DOTMATCH),
    (c"FNM_CASEFOLD", 8),
    (c"FNM_EXTGLOB", 16),
    (c"FNM_SYSCASE", 0),
    (c"FNM_SHORTNAME", 0),
];

const FNM_NOESCAPE: i64 = 1;
const FNM_DOTMATCH: i64 = 4;

/// How a glob matches and lists.
#[derive(Clone, Copy)]
pub(super) struct Options {
    escape: bool,
    dotmatch: bool,
    sort: bool,
}

impl Options {
    pub(super) fn new(flags: i64, sort: bool) -> Self {
        Options {
            escape: flags & FNM_NOESCAPE == 0,
            dotmatch: flags & FNM_DOTMATCH != 0,
            sort,
        }
    }
}

/// The paths `pattern` names, read from `base` when the pattern is
/// relative and `base` is given, as `Dir.glob` answers them; or why a
/// directory it walked to could not be listed, with that directory, which
/// ends the walk as `glob_helper` ends at an error `rb_glob_error` raises.
pub(super) fn glob(
    pattern: &[u8],
    base: Option<&[u8]>,
    options: Options,
) -> Result<Vec<Vec<u8>>, (io::Error, Vec<u8>)> {
    // A brace opening the pattern may spell where each walk is rooted, so it
    // expands before any starts; one further in expands where a walk meets it.
    let spellings = match pattern.first() {
        Some(b'{') => brace_expand(pattern, options.escape),
        _ => vec![pattern.to_vec()],
    };
    let mut paths = Vec::new();
    for spelling in spellings {
        let (root, rest) = match spelling.strip_prefix(b"/") {
            Some(rest) => (&b"/"[..], rest),
            None => (&b""[..], &spelling[..]),
        };
        let mut walk = Walk {
            nodes: compile(rest, options.escape),
            base: base.filter(|base| root.is_empty() && !base.is_empty()),
            options,
            paths: &mut paths,
            error: None,
        };
        let start = Place {
            path: root,
            joined: walk.base.is_some(),
            known: false,
            listed: false,
        };
        walk.visit(start, &[0]);
        if let Some(error) = walk.error {
            return Err(error);
        }
    }
    Ok(paths)
}

/// Each pattern `pattern`'s braces spell, in order, as `ruby_brace_expand`
/// spells them; a pattern whose brace never closes spells none.
fn brace_expand(pattern: &[u8], escape: bool) -> Vec<Vec<u8>> {
    let (mut lbrace, mut rbrace, mut nest, mut i) = (None, None, 0usize, 0);
    while i < pattern.len() {
        match pattern[i] {
            b'{' => {
                if nest == 0 && lbrace.is_none() {
                    lbrace = Some(i);
                }
                nest += 1;
            }
            b'}' if lbrace.is_some() => {
                nest -= 1;
                if nest == 0 {
                    rbrace = Some(i);
                    break;
                }
            }
            b'\\' if escape => i += 1,
            _ => {}
        }
        i += 1;
    }
    let (Some(lbrace), Some(rbrace)) = (lbrace, rbrace) else {
        return match lbrace {
            Some(_) => Vec::new(),
            None => vec![pattern.to_vec()],
        };
    };
    let (prefix, suffix) = (&pattern[..lbrace], &pattern[rbrace + 1..]);
    let mut spellings = Vec::new();
    let mut start = lbrace + 1;
    let (mut nest, mut i) = (0usize, start);
    while i <= rbrace {
        match pattern[i] {
            b',' | b'}' if nest == 0 => {
                let alternative = [prefix, &pattern[start..i], suffix].concat();
                spellings.extend(brace_expand(&alternative, escape));
                start = i + 1;
            }
            b'{' => nest += 1,
            b'}' => nest -= 1,
            b'\\' if escape => i += 1,
            _ => {}
        }
        i += 1;
    }
    spellings
}

/// One step of a compiled pattern, as `glob_make_pattern` classifies it.
enum Node {
    /// A segment without wildcards, its escapes kept.
    Plain(Vec<u8>),
    /// A segment with `*`, `?`, or `[`.
    Magic(Vec<u8>),
    /// A segment with `{`, whose alternatives may hold separators, beside
    /// what its braces spell.
    Brace(Vec<u8>, Vec<Vec<u8>>),
    /// `**/`: no directory or any number of them, links not followed.
    Recursive,
    /// The pattern ends here and names what the path names.
    End,
    /// The pattern ends in a separator and names only a directory.
    DirEnd,
}

/// The nodes of `pattern`, whose root is taken off, as `glob_make_pattern`
/// cuts them.
fn compile(pattern: &[u8], escape: bool) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut rest = pattern;
    let mut separated = false;
    while !rest.is_empty() {
        if rest.starts_with(b"**/") {
            while let Some(after) = rest.strip_prefix(b"**/") {
                let separators = after.iter().take_while(|&&byte| byte == b'/').count();
                rest = &after[separators..];
            }
            nodes.push(Node::Recursive);
            separated = true;
            continue;
        }
        let (segment, after) = rest.split_at(find_dirsep(rest, escape));
        nodes.push(classify(segment, escape));
        separated = !after.is_empty();
        rest = after.get(1..).unwrap_or_default();
    }
    nodes.push(if separated { Node::DirEnd } else { Node::End });
    nodes
}

/// Where the first segment of `pattern` ends, as `find_dirsep` finds it: a
/// separator inside a bracket or a brace, or an escaped one, ends none.
fn find_dirsep(pattern: &[u8], escape: bool) -> usize {
    let mut open = false;
    let mut i = 0;
    while i < pattern.len() {
        match pattern[i] {
            b'[' | b'{' => open = true,
            b']' | b'}' => open = false,
            b'/' if !open => return i,
            b'\\' if escape => i += 1,
            _ => {}
        }
        i += 1;
    }
    pattern.len()
}

fn classify(segment: &[u8], escape: bool) -> Node {
    let mut magic = false;
    let mut i = 0;
    while i < segment.len() {
        match segment[i] {
            b'{' => return Node::Brace(segment.to_vec(), brace_expand(segment, escape)),
            b'*' | b'?' | b'[' => magic = true,
            b'\\' if escape => i += 1,
            _ => {}
        }
        i += 1;
    }
    if magic {
        Node::Magic(segment.to_vec())
    } else {
        Node::Plain(segment.to_vec())
    }
}

/// `segment` without its escaping backslashes, as `remove_backslashes`
/// drops each, a trailing one included.
fn unescape(segment: &[u8], escape: bool) -> Vec<u8> {
    if !escape {
        return segment.to_vec();
    }
    let mut plain = Vec::with_capacity(segment.len());
    let mut bytes = segment.iter();
    while let Some(&byte) = bytes.next() {
        match byte {
            b'\\' => plain.extend(bytes.next()),
            _ => plain.push(byte),
        }
    }
    plain
}

/// Whether `name` matches the segment `pattern`, as `fnmatch_helper` matches
/// one path component: a leading `.` only by a leading `.` without
/// `FNM_DOTMATCH`.
fn fnmatch(pattern: &[u8], name: &[u8], options: Options) -> bool {
    let first = match pattern {
        [b'\\', escaped, ..] if options.escape => Some(*escaped),
        _ => pattern.first().copied(),
    };
    if !options.dotmatch && name.first() == Some(&b'.') && first != Some(b'.') {
        return false;
    }
    let (mut p, mut s) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    loop {
        if p < pattern.len() {
            let step = match pattern[p] {
                b'*' => {
                    while pattern.get(p) == Some(&b'*') {
                        p += 1;
                    }
                    star = Some((p, s));
                    continue;
                }
                _ if s == name.len() => None,
                b'?' => Some((p + 1, s + char_at(name, s).1)),
                b'[' => {
                    let (ch, len) = char_at(name, s);
                    bracket(pattern, p + 1, ch, options).map(|next| (next, s + len))
                }
                b'\\' if options.escape && p + 1 < pattern.len() => {
                    (name[s] == pattern[p + 1]).then_some((p + 2, s + 1))
                }
                byte => (name[s] == byte).then_some((p + 1, s + 1)),
            };
            if let Some((next_p, next_s)) = step {
                p = next_p;
                s = next_s;
                continue;
            }
        } else if s == name.len() {
            return true;
        }
        match star {
            Some((after, from)) if from < name.len() => {
                let from = from + char_at(name, from).1;
                star = Some((after, from));
                p = after;
                s = from;
            }
            _ => return false,
        }
    }
}

/// The character starting `bytes` at `at`, as a code point beside its
/// length, read as UTF-8 as Linux names are, so a wildcard takes a whole
/// character as CRuby's `Inc` steps one; a byte that starts no UTF-8
/// character stands alone.
fn char_at(bytes: &[u8], at: usize) -> (u32, usize) {
    let len = match bytes[at] {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    };
    bytes
        .get(at..at + len)
        .and_then(|char| std::str::from_utf8(char).ok())
        .and_then(|char| char.chars().next())
        .map_or((u32::from(bytes[at]), 1), |char| (u32::from(char), len))
}

/// Where the bracket expression opening before `start` ends, when it holds
/// the character `ch`; `None` when it does not, or never closes.
fn bracket(pattern: &[u8], start: usize, ch: u32, options: Options) -> Option<usize> {
    let mut i = start;
    let negated = matches!(pattern.get(i), Some(b'!' | b'^'));
    if negated {
        i += 1;
    }
    let mut holds = false;
    let take = |i: &mut usize| -> u32 {
        if options.escape && pattern[*i] == b'\\' && *i + 1 < pattern.len() {
            *i += 1;
        }
        let (bound, len) = char_at(pattern, *i);
        *i += len;
        bound
    };
    while i < pattern.len() && pattern[i] != b']' {
        let low = take(&mut i);
        let mut high = low;
        if pattern.get(i) == Some(&b'-') && pattern.get(i + 1).is_some_and(|&next| next != b']') {
            i += 1;
            high = take(&mut i);
        }
        holds |= (low..=high).contains(&ch);
    }
    (i < pattern.len() && holds != negated).then_some(i + 1)
}

/// Where a walk stands, as an answer spells it.
#[derive(Clone, Copy)]
struct Place<'a> {
    path: &'a [u8],
    /// A separator goes between `path` and what is joined onto it.
    joined: bool,
    /// `path` is known to exist.
    known: bool,
    /// The way here listed a directory, so no later listing offers `.`.
    listed: bool,
}

impl Place<'_> {
    /// `name` joined onto the path. A name beneath the base is spelled
    /// without the separator after it.
    fn join(&self, name: &[u8]) -> Vec<u8> {
        if self.joined && !self.path.is_empty() {
            [self.path, b"/", name].concat()
        } else {
            [self.path, name].concat()
        }
    }
}

struct Walk<'a> {
    /// The pattern's nodes, then those of each brace being expanded where the
    /// walk met it.
    nodes: Vec<Node>,
    /// The directory a relative pattern is read from, when one is given.
    base: Option<&'a [u8]>,
    options: Options,
    paths: &'a mut Vec<Vec<u8>>,
    /// Why a directory could not be listed, which stops the walk.
    error: Option<(io::Error, Vec<u8>)>,
}

impl Walk<'_> {
    /// Where `path` stands on the host: beneath `base` when one is given, and
    /// as written otherwise.
    fn host_path(&self, path: &[u8]) -> Vec<u8> {
        match self.base {
            Some(base) if path.is_empty() => base.to_vec(),
            Some(base) => [base, b"/", path].concat(),
            None if path.is_empty() => b".".to_vec(),
            None => path.to_vec(),
        }
    }

    fn exists(&self, path: &[u8]) -> bool {
        host_os_str(&self.host_path(path)).is_ok_and(|path| fs::symlink_metadata(path).is_ok())
    }

    /// Whether `path` is a directory, following a link, or why nothing
    /// answers there.
    fn is_dir(&self, path: &[u8]) -> io::Result<bool> {
        host_os_str(&self.host_path(path))
            .and_then(fs::metadata)
            .map(|metadata| metadata.is_dir())
    }

    /// The entries of the directory `path` names, each beside whether it is a
    /// directory and not a link. None where nothing stands there, it reads as
    /// no directory, or it may not be read, as `do_opendir` ignores `ENOENT`
    /// and `ENOTDIR` and only warns of `EACCES`; any other failure stops the
    /// walk. `..` is never among them, and `.` only in the walk's first
    /// listing, and there only when `**/` is not pending or `FNM_DOTMATCH` is
    /// given, as `glob_helper`'s `skipdot` keeps a walk from answering each
    /// directory again as its own `.`.
    fn entries(&mut self, place: Place<'_>, recursive: bool) -> Vec<(Vec<u8>, bool)> {
        let listing = match host_os_str(&self.host_path(place.path)).and_then(super::read_entries) {
            Ok(listing) => listing,
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::NotADirectory
                        | io::ErrorKind::PermissionDenied
                ) =>
            {
                return Vec::new();
            }
            Err(err) => {
                self.error.get_or_insert((err, place.path.to_vec()));
                return Vec::new();
            }
        };
        let mut entries = Vec::new();
        if !place.listed && (self.options.dotmatch || !recursive) {
            entries.push((b".".to_vec(), false));
        }
        entries.extend(listing);
        if self.options.sort {
            entries.sort();
        }
        entries
    }

    /// Meet each of the `pending` nodes at `place`, as `glob_helper` does:
    /// expand the braces that no entry's name can settle, answer the ends
    /// reached, then the entries the segments match, each walked in turn.
    /// Expanding goes on with the first node pending alone, as `glob_helper`
    /// does, so the paths any other would have met are not answered.
    fn visit(&mut self, place: Place<'_>, pending: &[usize]) {
        if self.error.is_some() {
            return;
        }
        let mut here = Vec::new();
        let (mut recursive, mut brace) = (false, false);
        for &node in pending {
            here.push(node);
            let mut met = node;
            if matches!(self.nodes[node], Node::Recursive) {
                recursive = true;
                met += 1;
                here.push(met);
            }
            brace |= matches!(&self.nodes[met], Node::Brace(segment, _)
                if !recursive || segment.contains(&b'/'));
        }
        if brace {
            self.expand(place, pending[0]);
            return;
        }
        let on_path = !place.path.is_empty() || self.base.is_some();
        let (mut magical, mut plain, mut missing) = (false, false, false);
        for &node in &here {
            match self.nodes[node] {
                Node::End if on_path => {
                    if place.known || self.exists(place.path) {
                        self.paths.push(place.path.to_vec());
                    } else {
                        missing = true;
                    }
                }
                Node::DirEnd if on_path => match self.is_dir(place.path) {
                    Ok(true) => {
                        let separator: &[u8] = if place.joined { b"/" } else { b"" };
                        self.paths.push([place.path, separator].concat());
                    }
                    Ok(false) => {}
                    Err(_) => missing = true,
                },
                Node::Magic(_) => magical = true,
                Node::Plain(_) => plain = true,
                _ => {}
            }
        }
        // An end asked for a path nothing answers at, whatever kept it from
        // answering, so nothing is listed there, as `glob_helper` leaves at
        // `path_noent`.
        if missing {
            return;
        }
        if magical || recursive {
            for (name, real_dir) in self.entries(place, recursive) {
                let next = self.next_nodes(&here, &name, real_dir);
                if !next.is_empty() {
                    let child = Place {
                        path: &place.join(&name),
                        joined: true,
                        known: true,
                        listed: true,
                    };
                    self.visit(child, &next);
                }
            }
        } else if plain {
            for node in here {
                if let Node::Plain(segment) = &self.nodes[node] {
                    let child = Place {
                        path: &place.join(&unescape(segment, self.options.escape)),
                        joined: true,
                        known: false,
                        ..place
                    };
                    self.visit(child, &[node + 1]);
                }
            }
        }
    }

    /// Walk on from `place` with each pattern the braces spell in what is left
    /// of the pattern from `node`.
    fn expand(&mut self, place: Place<'_>, node: usize) {
        let rest = self.spelling_from(node);
        for spelling in brace_expand(&rest, self.options.escape) {
            let start = self.nodes.len();
            self.nodes.extend(compile(&spelling, self.options.escape));
            self.visit(place, &[start]);
            self.nodes.truncate(start);
        }
    }

    /// The pattern `node` and those after it were compiled from.
    fn spelling_from(&self, node: usize) -> Vec<u8> {
        let mut segments: Vec<&[u8]> = Vec::new();
        for node in &self.nodes[node..] {
            match node {
                Node::Plain(segment) | Node::Magic(segment) | Node::Brace(segment, _) => {
                    segments.push(segment);
                }
                Node::Recursive => segments.push(b"**"),
                Node::End => break,
                Node::DirEnd => {
                    segments.push(b"");
                    break;
                }
            }
        }
        segments.join(&b'/')
    }

    /// The nodes left to meet at the entry `name`, for each of `here` it meets.
    /// One that several lead to is met once, so a path answers once however
    /// many ways the pattern reaches it.
    fn next_nodes(&self, here: &[usize], name: &[u8], real_dir: bool) -> Vec<usize> {
        let is_match = |segment: &Vec<u8>| fnmatch(segment, name, self.options);
        let mut next = Vec::new();
        for &node in here {
            let met = match &self.nodes[node] {
                Node::Recursive => (real_dir
                    && name != b"."
                    && (self.options.dotmatch || name.first() != Some(&b'.')))
                .then_some(node),
                Node::Plain(segment) | Node::Magic(segment) => {
                    is_match(segment).then_some(node + 1)
                }
                Node::Brace(_, alternatives) => {
                    alternatives.iter().any(is_match).then_some(node + 1)
                }
                Node::End | Node::DirEnd => None,
            };
            next.extend(met.filter(|met| !next.contains(met)));
        }
        next
    }
}

/// `path` as `std` takes one. A WASI host names a path in UTF-8 on every
/// version, so it refuses other bytes with `EILSEQ`, and so does this.
#[cfg(target_os = "wasi")]
fn host_os_str(path: &[u8]) -> io::Result<&OsStr> {
    /// WASI's `ilseq`, which wasi-libc spells `EILSEQ`.
    const EILSEQ: i32 = 25;
    std::str::from_utf8(path)
        .map(OsStr::new)
        .map_err(|_| io::Error::from_raw_os_error(EILSEQ))
}

#[cfg(not(target_os = "wasi"))]
fn host_os_str(path: &[u8]) -> io::Result<&OsStr> {
    Ok(OsStr::from_bytes(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, name: &str) -> bool {
        fnmatch(pattern.as_bytes(), name.as_bytes(), Options::new(0, true))
    }

    #[test]
    fn a_segment_matches_as_cruby_fnmatch_does() {
        assert_eq!(
            [
                matches("*.rb", "a.rb"),
                matches("*.rb", ".a.rb"),
                matches(".*", ".a"),
                matches("?.rb", "ab.rb"),
                matches("[a-c].rb", "b.rb"),
                matches("[!a].rb", "a.rb"),
                matches("[^a].rb", "b.rb"),
                matches("\\*", "*"),
                matches("[a", "a"),
                matches("*b*", "abc"),
            ],
            [
                true, false, true, false, true, false, true, true, false, true
            ],
            "each segment must match as CRuby's File.fnmatch with FNM_PATHNAME matches one name"
        );
    }

    #[test]
    fn braces_expand_in_order_and_an_unclosed_one_spells_nothing() {
        let spelled = |pattern: &str| -> Vec<String> {
            brace_expand(pattern.as_bytes(), true)
                .into_iter()
                .map(|bytes| String::from_utf8(bytes).unwrap())
                .collect()
        };
        assert_eq!(
            (
                spelled("{a,{b,Z}}.*"),
                spelled("{a.rb"),
                spelled("{}"),
                spelled("x\\{a,b}")
            ),
            (
                vec!["a.*".to_string(), "b.*".to_string(), "Z.*".to_string()],
                Vec::<String>::new(),
                vec![String::new()],
                vec!["x\\{a,b}".to_string()]
            ),
            "braces must expand as CRuby's ruby_brace_expand: nested in order, an unclosed one to \
             nothing, an escaped one literal"
        );
    }
}
