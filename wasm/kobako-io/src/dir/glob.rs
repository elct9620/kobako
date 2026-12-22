//! The paths a `Dir.glob` pattern names, matched as CRuby's `dir.c` matches
//! them on Linux: braces expand first, each segment between separators is
//! literal, a wildcard, or `**/`, and the walk visits a directory's entries in
//! order, descending into each before the next.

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
    let mut paths = Vec::new();
    for spelling in brace_expand(pattern, options.escape) {
        let mut walk = Walk {
            nodes: compile(&spelling, options.escape),
            base,
            options,
            paths: &mut paths,
            listed: false,
            error: None,
        };
        walk.start(&spelling);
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
    /// A segment without wildcards, its escapes removed.
    Plain(Vec<u8>),
    /// A segment with `*`, `?`, or `[`.
    Magic(Vec<u8>),
    /// `**/`: no directory or any number of them, links not followed.
    Recursive,
    /// The pattern ends here and names what the path names.
    End,
    /// The pattern ends in a separator and names only a directory.
    DirEnd,
}

/// A compiled pattern: each node beside the separators that follow it.
type Nodes = Vec<(Node, Vec<u8>)>;

/// The leading separators of `pattern`, which root its walk.
fn root_of(pattern: &[u8]) -> &[u8] {
    let len = pattern.iter().take_while(|&&byte| byte == b'/').count();
    &pattern[..len]
}

fn compile(pattern: &[u8], escape: bool) -> Nodes {
    let mut nodes = Vec::new();
    let mut rest = &pattern[root_of(pattern).len()..];
    while !rest.is_empty() {
        let len = rest
            .iter()
            .position(|&byte| byte == b'/')
            .unwrap_or(rest.len());
        let (segment, after) = rest.split_at(len);
        let seps = after.iter().take_while(|&&byte| byte == b'/').count();
        let (separators, next) = after.split_at(seps);
        let node = if segment == b"**" && seps > 0 {
            Node::Recursive
        } else if has_magic(segment, escape) {
            Node::Magic(segment.to_vec())
        } else {
            Node::Plain(unescape(segment, escape))
        };
        let repeated =
            matches!(node, Node::Recursive) && matches!(nodes.last(), Some((Node::Recursive, _)));
        if !repeated {
            nodes.push((node, separators.to_vec()));
        }
        rest = next;
        if rest.is_empty() && seps > 0 {
            nodes.push((Node::DirEnd, Vec::new()));
            return nodes;
        }
    }
    nodes.push((Node::End, Vec::new()));
    nodes
}

fn has_magic(segment: &[u8], escape: bool) -> bool {
    let mut i = 0;
    while i < segment.len() {
        match segment[i] {
            b'*' | b'?' | b'[' => return true,
            b'\\' if escape => i += 1,
            _ => {}
        }
        i += 1;
    }
    false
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

/// A node a path still has to meet, beside the separators that join the
/// next name onto the path.
type PendingNode = (usize, Vec<u8>);

struct Walk<'a> {
    nodes: Nodes,
    base: Option<&'a [u8]>,
    options: Options,
    paths: &'a mut Vec<Vec<u8>>,
    /// The walk has listed a directory, so no later listing offers `.`.
    listed: bool,
    /// Why a directory could not be listed, which stops the walk.
    error: Option<(io::Error, Vec<u8>)>,
}

impl Walk<'_> {
    fn start(&mut self, pattern: &[u8]) {
        self.visit(root_of(pattern), vec![(0, Vec::new())], false);
    }

    /// Where `path` stands on the host: as written when absolute, beneath
    /// `base` when one is given, and the working directory's otherwise.
    fn host_path(&self, path: &[u8]) -> Vec<u8> {
        match self.base {
            Some(base) if path.first() != Some(&b'/') => match path {
                [] => base.to_vec(),
                _ => [base, b"/", path].concat(),
            },
            _ if path.is_empty() => b".".to_vec(),
            _ => path.to_vec(),
        }
    }

    fn exists(&self, path: &[u8]) -> bool {
        host_os_str(&self.host_path(path)).is_ok_and(|path| fs::symlink_metadata(path).is_ok())
    }

    fn is_dir(&self, path: &[u8]) -> bool {
        host_os_str(&self.host_path(path))
            .and_then(fs::metadata)
            .is_ok_and(|metadata| metadata.is_dir())
    }

    /// The entries of the directory `path` names, each beside whether it is a
    /// directory and not a link. None where nothing stands there, it reads as
    /// no directory, or it may not be read, as `do_opendir` ignores `ENOENT`
    /// and `ENOTDIR` and only warns of `EACCES`; any other failure stops the
    /// walk. `..` is never among them, and `.` only in the walk's first
    /// listing, and there only when `**/` is not pending or `FNM_DOTMATCH` is
    /// given, as `glob_helper`'s `skipdot` keeps a walk from answering each
    /// directory again as its own `.`.
    fn entries(&mut self, path: &[u8], recursive: bool) -> Vec<(Vec<u8>, bool)> {
        let listing = match host_os_str(&self.host_path(path)).and_then(super::read_entries) {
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
                self.error.get_or_insert((err, path.to_vec()));
                return Vec::new();
            }
        };
        let mut entries = Vec::new();
        if !self.listed && (self.options.dotmatch || !recursive) {
            entries.push((b".".to_vec(), false));
        }
        self.listed = true;
        entries.extend(listing);
        if self.options.sort {
            entries.sort();
        }
        entries
    }

    /// Meet each of `pending_nodes` at `path`, as `glob_helper` does: answer
    /// the ends it reaches, then the entries its segments match, each walked
    /// in turn. `known` says whether `path` is known to exist.
    fn visit(&mut self, path: &[u8], pending_nodes: Vec<PendingNode>, known: bool) {
        if self.error.is_some() {
            return;
        }
        let mut here = Vec::new();
        for (node, separators) in pending_nodes {
            here.push((node, separators.clone()));
            if matches!(self.nodes[node].0, Node::Recursive) {
                here.push((node + 1, separators));
            }
        }
        let (mut magical, mut recursive, mut plain) = (false, false, false);
        for (node, separators) in &here {
            match self.nodes[*node].0 {
                Node::End if !path.is_empty() && (known || self.exists(path)) => {
                    self.paths.push(path.to_vec());
                }
                Node::DirEnd if !path.is_empty() && self.is_dir(path) => {
                    self.paths.push([path, separators.as_slice()].concat());
                }
                Node::Magic(_) => magical = true,
                Node::Recursive => recursive = true,
                Node::Plain(_) => plain = true,
                _ => {}
            }
        }
        if magical || recursive {
            for (name, real_dir) in self.entries(path, recursive) {
                self.descend(path, &here, &name, real_dir);
            }
        } else if plain {
            for (node, separators) in &here {
                if let Node::Plain(name) = &self.nodes[*node].0 {
                    let child = [path, separators.as_slice(), name].concat();
                    let next = vec![(node + 1, self.nodes[*node].1.clone())];
                    self.visit(&child, next, false);
                }
            }
        }
    }

    /// Walk the entry `name` of `path` with every node of `here` it meets.
    fn descend(&mut self, path: &[u8], here: &[PendingNode], name: &[u8], real_dir: bool) {
        let mut children: Vec<(Vec<u8>, Vec<PendingNode>)> = Vec::new();
        for (node, separators) in here {
            let (kind, after) = &self.nodes[*node];
            let next = match kind {
                Node::Recursive
                    if real_dir
                        && name != b"."
                        && (self.options.dotmatch || name.first() != Some(&b'.')) =>
                {
                    *node
                }
                Node::Magic(segment) if fnmatch(segment, name, self.options) => node + 1,
                Node::Plain(literal) if literal == name => node + 1,
                _ => continue,
            };
            let child = [path, separators.as_slice(), name].concat();
            let pending_node = (next, after.clone());
            match children.iter_mut().find(|(other, _)| *other == child) {
                Some((_, pending_nodes)) => pending_nodes.push(pending_node),
                None => children.push((child, vec![pending_node])),
            }
        }
        for (child, pending_nodes) in children {
            self.visit(&child, pending_nodes, true);
        }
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
