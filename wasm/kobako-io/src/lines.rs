//! Reading a stream line by line, as CRuby's `rb_io_getline` does for every
//! IO: `gets`, `readline`, `each_line`, and `readlines` take one separator,
//! limit, and `chomp:` form whatever the stream reads from, so a File and a
//! socket answer alike.

use beni::prelude::*;
use beni::value::qnil;
use beni::{Error, Mrb, RHash, RString, Symbol, TryConvert, Value};

use crate::convert::to_int;
use crate::convert::{responds_to, string_bytes_of};
use crate::errno::argument_error;
use crate::gc::{in_arena_scope, str_from_read};
use crate::io::required_block;

/// What a stream reads lines from, a chunk at a time.
pub(crate) trait LineSource {
    /// Show `take` the next bytes the stream has, and keep for the next read
    /// those past the count it answers. `false` at the end, where `take` sees
    /// none.
    fn read_chunk(
        &mut self,
        mrb: &Mrb,
        take: &mut dyn FnMut(&[u8]) -> usize,
    ) -> Result<bool, Error>;

    /// Refuse a stream not opened to read, for a line that reads nothing and
    /// so would never find out.
    fn ensure_readable(&self, _mrb: &Mrb) -> Result<(), Error> {
        Ok(())
    }
}

/// What `gets` and its kin take: the separator, `None` to read to the end,
/// the limit, and whether to chomp the separator.
pub(crate) type LineArgs = (Option<Vec<u8>>, Option<usize>, bool);

/// `gets(sep = $/, limit = nil, chomp: false)`'s arguments; an empty
/// separator reads a paragraph, as CRuby's does.
pub(crate) fn line_args_of(mrb: &Mrb, args: &[Value]) -> Result<LineArgs, Error> {
    let (args, chomp) = match args.split_last() {
        Some((last, rest)) if RHash::try_convert(*last, mrb).is_ok() => {
            let options = RHash::try_convert(*last, mrb)?;
            let chomp: Value = options.aref(mrb, Symbol::new(mrb, "chomp")?.as_value())?;
            (rest, chomp.to_bool())
        }
        _ => (args, false),
    };
    let (separator, limit) = separator_and_limit_of(mrb, args)?;
    Ok((separator, limit, chomp))
}

/// `gets(sep = $/, limit = nil)`'s separator, `None` to read to the end, and
/// its limit.
fn separator_and_limit_of(
    mrb: &Mrb,
    args: &[Value],
) -> Result<(Option<Vec<u8>>, Option<usize>), Error> {
    let limit_of = |value: Value| -> Result<Option<usize>, Error> {
        if value.is_nil() {
            return Ok(None);
        }
        Ok(usize::try_from(to_int(mrb, value)?.to_i64(mrb)?).ok())
    };
    let separator_of = |value: Value| -> Result<Option<Vec<u8>>, Error> {
        if value.is_nil() {
            return Ok(None);
        }
        Ok(Some(string_bytes_of(mrb, value)?))
    };
    // One argument that `rb_check_string_type` finds no String in, through
    // `to_str`, is the limit, as CRuby's `rb_io_getline_args` reads it, so a
    // Symbol raises TypeError as a limit.
    let is_limit = |value: Value| -> Result<bool, Error> {
        if value.is_nil() || RString::from_value(value).is_some() {
            return Ok(false);
        }
        Ok(!responds_to(mrb, value, "to_str")?)
    };
    mrb.check_arity(args.len(), 0..=2)?;
    match args {
        [] => Ok((Some(b"\n".to_vec()), None)),
        [only] if is_limit(*only)? => Ok((Some(b"\n".to_vec()), limit_of(*only)?)),
        [separator] => Ok((separator_of(*separator)?, None)),
        _ => Ok((separator_of(args[0])?, limit_of(args[1])?)),
    }
}

/// A limit of zero raises `ArgumentError` for `name`, as CRuby's `readlines`
/// and `each_line` refuse one that would never end.
pub(crate) fn ensure_limit(mrb: &Mrb, (_, limit, _): &LineArgs, name: &str) -> Result<(), Error> {
    match limit {
        Some(0) => Err(argument_error(mrb, &format!("invalid limit: 0 for {name}"))),
        _ => Ok(()),
    }
}

/// `gets(sep = $/, limit = nil, chomp: false)`: the next line the stream
/// `source` opens reads, or `nil` at the end, kept in `$_` as
/// `rb_io_gets_m` keeps it.
pub(crate) fn gets<S: LineSource>(
    mrb: &Mrb,
    args: &[Value],
    source: impl FnOnce() -> Result<S, Error>,
) -> Result<Value, Error> {
    let line_args = line_args_of(mrb, args)?;
    let mut source = source()?;
    if let (_, Some(0), _) = line_args {
        source.ensure_readable(mrb)?;
    }
    let line = take_line(mrb, &mut source, &line_args)?;
    // The earlier line goes first, so a long one's room is free for the next.
    mrb.gv_set(c"$_", qnil())?;
    let line = match line {
        Some(line) => str_from_read(mrb, &line)?.as_value(),
        None => return Ok(qnil().as_value()),
    };
    mrb.gv_set(c"$_", line)?;
    Ok(line)
}

/// `each_line(sep = $/, limit = nil, chomp: false) { |line| }`: yields each
/// line the stream `source` opens reads to the end, answering `self_`.
pub(crate) fn each_line<S: LineSource>(
    mrb: &Mrb,
    self_: Value,
    args: &[Value],
    source: impl FnOnce() -> Result<S, Error>,
) -> Result<Value, Error> {
    let block = required_block(mrb, "each_line")?;
    let line_args = line_args_of(mrb, args)?;
    ensure_limit(mrb, &line_args, "each_line")?;
    let mut source = source()?;
    while let Some(line) = take_line(mrb, &mut source, &line_args)? {
        in_arena_scope(mrb, || {
            block.call::<_, Value>(mrb, [str_from_read(mrb, &line)?.as_value()])
        })?;
    }
    Ok(self_)
}

/// `readlines(sep = $/, limit = nil, chomp: false)`: every line the stream
/// `source` opens reads to the end.
pub(crate) fn readlines<S: LineSource>(
    mrb: &Mrb,
    args: &[Value],
    source: impl FnOnce() -> Result<S, Error>,
) -> Result<Value, Error> {
    let line_args = line_args_of(mrb, args)?;
    ensure_limit(mrb, &line_args, "readlines")?;
    let mut source = source()?;
    let lines = mrb.ary_new();
    while let Some(line) = take_line(mrb, &mut source, &line_args)? {
        lines.push(mrb, str_from_read(mrb, &line)?.as_value())?;
    }
    Ok(lines.as_value())
}

/// The next line, its separator kept unless `chomp`, or `None` at the end.
/// A limit of zero answers an empty line at once; an empty separator reads a
/// paragraph, skipping the newlines before and after it, as CRuby's `rspara`
/// does.
pub(crate) fn take_line(
    mrb: &Mrb,
    source: &mut dyn LineSource,
    (separator, limit, chomp): &LineArgs,
) -> Result<Option<Vec<u8>>, Error> {
    if *limit == Some(0) {
        return Ok(Some(Vec::new()));
    }
    let paragraph = separator.as_deref().is_some_and(<[u8]>::is_empty);
    if paragraph {
        skip_newlines(mrb, source)?;
    }
    let separator = if paragraph {
        Some(&b"\n\n"[..])
    } else {
        separator.as_deref()
    };
    let mut line = Vec::new();
    loop {
        let mut end = None;
        let read = source.read_chunk(mrb, &mut |chunk| {
            end = line_end_in(chunk, &line, separator, *limit);
            let taken = end.unwrap_or(chunk.len());
            line.extend_from_slice(&chunk[..taken]);
            taken
        })?;
        if end.is_some() || !read {
            break;
        }
    }
    if line.is_empty() {
        return Ok(None);
    }
    if paragraph {
        skip_newlines(mrb, source)?;
    }
    if let Some(separator) = separator.filter(|_| *chomp)
        && line.ends_with(separator)
    {
        line.truncate(line.len() - separator.len());
        // A lone "\n" separator takes the "\r" before it too, as CRuby's
        // `chomp_cr` drops a CRLF line ending.
        if separator == b"\n" && line.ends_with(b"\r") {
            line.pop();
        }
    }
    Ok(Some(line))
}

/// Drop the newlines that stand next, reading on until another byte or the
/// end comes, as CRuby's `swallow` does around a paragraph.
fn skip_newlines(mrb: &Mrb, source: &mut dyn LineSource) -> Result<(), Error> {
    loop {
        let mut past = false;
        let read = source.read_chunk(mrb, &mut |chunk| {
            let newlines = chunk.iter().take_while(|byte| **byte == b'\n').count();
            past = newlines < chunk.len();
            newlines
        })?;
        if past || !read {
            return Ok(());
        }
    }
}

/// Where in `chunk` the line `line` began ends: past its separator, or at its
/// limit, whichever comes first; `None` while neither is in it. `line` holds
/// neither yet, so only `chunk` is searched, for a separator that may begin in
/// `line`.
fn line_end_in(
    chunk: &[u8],
    line: &[u8],
    separator: Option<&[u8]>,
    limit: Option<usize>,
) -> Option<usize> {
    let by_separator = separator.and_then(|separator| {
        (1..=chunk.len()).find(|end| {
            let begun = separator.len().saturating_sub(*end);
            chunk[..*end].ends_with(&separator[begun..]) && line.ends_with(&separator[..begun])
        })
    });
    let by_limit = limit
        .map(|limit| limit - line.len())
        .filter(|left| chunk.len() >= *left);
    match (by_separator, by_limit) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (end, None) | (None, end) => end,
    }
}
