//! The reads that go through the buffer CRuby's `io.c` keeps before a
//! socket: what an earlier read held back comes first, and what a read took
//! past what it answered stays for the next.

use std::task::Poll;

use beni::prelude::*;
use beni::value::qnil;
use beni::{Error, Integer, IntoValue, Mrb, RClass, TryConvert, Value};

use super::basic::{
    SocketIo, Wait, exception_option_of, open_socket_of, outbuf_of, reader_of, ready_of, source_of,
};
use crate::convert::string_bytes_of;
use crate::errno::eof_error;
use crate::gc::{in_arena_scope, str_from_read};
use crate::io::{Direction, read_length_of, required_block, strbuf_length_of, would_wait};
use crate::lines::{self, LineSource};
use crate::wasi::MAX_READ;

pub(super) fn init(mrb: &Mrb, basic: RClass) -> Result<(), Error> {
    basic.define_method(mrb, c"read", beni::method!(socket_read, -1))?;
    basic.define_method(mrb, c"readpartial", beni::method!(socket_readpartial, -1))?;
    basic.define_method(
        mrb,
        c"read_nonblock",
        beni::method!(socket_read_nonblock, -1),
    )?;
    basic.define_method(mrb, c"gets", beni::method!(socket_gets, -1))?;
    basic.define_method(mrb, c"readline", beni::method!(socket_readline, -1))?;
    basic.define_method(mrb, c"getc", beni::method!(socket_getc, 0))?;
    basic.define_method(mrb, c"readchar", beni::method!(socket_readchar, 0))?;
    basic.define_method(mrb, c"getbyte", beni::method!(socket_getbyte, 0))?;
    basic.define_method(mrb, c"readbyte", beni::method!(socket_readbyte, 0))?;
    basic.define_method(mrb, c"each_char", beni::method!(socket_each_char, 0))?;
    basic.define_method(mrb, c"each_byte", beni::method!(socket_each_byte, 0))?;
    basic.define_method(mrb, c"ungetc", beni::method!(socket_ungetc, 1))?;
    basic.define_method(mrb, c"ungetbyte", beni::method!(socket_ungetbyte, 1))?;
    basic.define_method(mrb, c"each_line", beni::method!(socket_each_line, -1))?;
    basic.define_method(mrb, c"readlines", beni::method!(socket_readlines, -1))?;
    basic.define_method(mrb, c"eof?", beni::method!(socket_eof_p, 0))?;
    basic.define_method(mrb, c"eof", beni::method!(socket_eof_p, 0))?;
    Ok(())
}

/// Up to `len` bytes, what an earlier read held back first, else what the
/// host brings next, asked for no more than `len` so nothing is held back, as
/// CRuby's `io_getpartial` reads; `None` at the end, and `Pending` when
/// nothing came and `wait` does not wait.
fn read_some(
    mrb: &Mrb,
    source: &dyn SocketIo,
    len: usize,
    wait: Wait,
) -> Result<Poll<Option<Vec<u8>>>, Error> {
    match take_held(source, len) {
        Some(bytes) => Ok(Poll::Ready(Some(bytes))),
        None => source.receive(mrb, len, wait),
    }
}

/// Up to `len` of the bytes the buffer holds, `None` when it holds none.
fn take_held(source: &dyn SocketIo, len: usize) -> Option<Vec<u8>> {
    let mut rbuf = source.io().rbuf.borrow_mut();
    let take = rbuf.len().min(len);
    (take > 0).then(|| rbuf.drain(..take).collect())
}

/// Fill the buffer from the host when it holds nothing, as CRuby's
/// `io_fillbuf` does, answering whether bytes came before the end; `Pending`
/// when none have come and `wait` does not wait.
fn refill(mrb: &Mrb, source: &dyn SocketIo, wait: Wait) -> Result<Poll<bool>, Error> {
    if !source.io().rbuf.borrow().is_empty() {
        return Ok(Poll::Ready(true));
    }
    Ok(match source.receive(mrb, MAX_READ, wait)? {
        Poll::Ready(Some(bytes)) => {
            *source.io().rbuf.borrow_mut() = bytes.into();
            Poll::Ready(true)
        }
        Poll::Ready(None) => Poll::Ready(false),
        Poll::Pending => Poll::Pending,
    })
}

/// `outbuf`, a `String` buffer a read is given, made to hold `read`, or
/// emptied when the read answers `nil`, as CRuby fills it.
pub(super) fn fill(mrb: &Mrb, outbuf: Option<Value>, read: Value) -> Result<Value, Error> {
    let Some(outbuf) = outbuf else {
        return Ok(read);
    };
    let filling = if read.is_nil() {
        mrb.str_new_static(b"").as_value()
    } else {
        read
    };
    outbuf.funcall::<_, _, Value>(mrb, c"replace", [filling])?;
    Ok(if read.is_nil() { read } else { outbuf })
}

/// `read(length = nil, outbuf = nil)` reads `length` bytes, or to the end
/// without one, into `outbuf` when given, as CRuby's `IO#read` does; `nil` at
/// the end when a length was asked for.
fn socket_read(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 0..=2)?;
    let (length, outbuf) = (args.first().copied(), args.get(1).copied());
    // CRuby's `io_read` takes the open stream before the buffer when no length
    // is given, and the length and the buffer before the stream otherwise.
    let (length, outbuf, source) = match length.filter(|v| !v.is_nil()) {
        None => {
            let source = reader_of(mrb, self_)?;
            (None, outbuf_of(mrb, outbuf)?, source)
        }
        Some(v) => {
            let length = read_length_of(mrb, v)?;
            let outbuf = outbuf_of(mrb, outbuf)?;
            (Some(length), outbuf, reader_of(mrb, self_)?)
        }
    };
    // Begun over held bytes, CRuby's `io_bufread` goes on filling its buffer,
    // holding back what the last fill brought past the length.
    let fills = !source.io().rbuf.borrow().is_empty();
    let mut read = Vec::new();
    while length.is_none_or(|length| read.len() < length) {
        let want = length.map_or(MAX_READ, |length| length - read.len());
        let some = if fills {
            ready_of(refill(mrb, source, Wait::Blocking)?);
            take_held(source, want)
        } else {
            ready_of(source.receive(mrb, want, Wait::Blocking)?)
        };
        match some {
            Some(bytes) => {
                let needed = read.len() + bytes.len();
                if needed > read.capacity() {
                    // Doubled as `Vec` grows, but never past the length asked.
                    let grown = needed.max(read.len() * 2);
                    let capacity = length.map_or(grown, |length| grown.min(length));
                    read.reserve_exact(capacity - read.len());
                }
                read.extend(bytes);
            }
            None => break,
        }
    }
    let answer = if read.is_empty() && length.is_some_and(|length| length > 0) {
        qnil().as_value()
    } else {
        str_from_read(mrb, &read)?.as_value()
    };
    fill(mrb, outbuf, answer)
}

/// `readpartial(maxlen, outbuf = nil)` answers what one read brings, into
/// `outbuf` when given, raising `EOFError` at the end, as CRuby does.
fn socket_readpartial(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    read_partial(mrb, self_, args, Wait::Blocking, true)
}

/// `read_nonblock(maxlen, outbuf = nil, exception: true)` answers as
/// `readpartial` does, at once: with nothing come yet it raises
/// `IO::EAGAINWaitReadable`. With `exception: false` it answers
/// `:wait_readable` instead, and `nil` at the end.
fn socket_read_nonblock(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (args, exception) = exception_option_of(mrb, args)?;
    read_partial(mrb, self_, args, Wait::DontWait, exception)
}

/// What one read brings, as CRuby's `io_getpartial` serves `readpartial` and
/// `read_nonblock` alike, apart from whether it waits.
fn read_partial(
    mrb: &Mrb,
    self_: Value,
    args: &[Value],
    wait: Wait,
    exception: bool,
) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 1..=2)?;
    let (maxlen, outbuf) = (args[0], args.get(1).copied());
    // `readpartial` reads its length as `io_getpartial` does, and
    // `read_nonblock` as `rsock_read_nonblock` sizes its buffer.
    let maxlen = match wait {
        Wait::Blocking => read_length_of(mrb, maxlen)?,
        Wait::DontWait => strbuf_length_of(mrb, maxlen)?,
    };
    let outbuf = outbuf_of(mrb, outbuf)?;
    // CRuby's `io_getpartial` takes the open IO before it answers a read of
    // nothing; `readpartial` asks for a readable side too, while
    // `read_nonblock` reads past a `close_read`, as `rsock_read_nonblock`
    // takes the IO alone.
    let source = match wait {
        Wait::Blocking => reader_of(mrb, self_)?,
        Wait::DontWait => open_socket_of(mrb, self_)?,
    };
    if maxlen == 0 {
        return fill(mrb, outbuf, mrb.str_new_static(b"").as_value());
    }
    match read_some(mrb, source, maxlen, wait)? {
        Poll::Ready(Some(bytes)) => fill(mrb, outbuf, str_from_read(mrb, &bytes)?.as_value()),
        Poll::Ready(None) if !exception => fill(mrb, outbuf, qnil().as_value()),
        Poll::Ready(None) => {
            fill(mrb, outbuf, qnil().as_value())?;
            Err(eof_error(mrb))
        }
        Poll::Pending => would_wait(mrb, Direction::Read, "read would block", exception),
    }
}

/// A socket read line by line: its buffer first, then what the host brings,
/// waiting for it, with what a line read past held for the next read. What a
/// line is yielded to may close the socket, so each chunk asks for it again.
struct SocketLines(Value);

impl SocketLines {
    /// The lines `self_` reads, a socket that may be read.
    fn new(mrb: &Mrb, self_: Value) -> Result<Self, Error> {
        reader_of(mrb, self_)?;
        Ok(Self(self_))
    }
}

impl LineSource for SocketLines {
    fn read_chunk(
        &mut self,
        mrb: &Mrb,
        take: &mut dyn FnMut(&[u8]) -> usize,
    ) -> Result<bool, Error> {
        let source = reader_of(mrb, self.0)?;
        if !ready_of(refill(mrb, source, Wait::Blocking)?) {
            return Ok(false);
        }
        let mut rbuf = source.io().rbuf.borrow_mut();
        let taken = take(rbuf.make_contiguous());
        rbuf.drain(..taken);
        Ok(true)
    }
}

fn socket_gets(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    lines::gets(mrb, args, || SocketLines::new(mrb, self_))
}

/// `readline(sep = $/, limit = nil, chomp: false)` answers as `gets` does,
/// raising `EOFError` at the end.
fn socket_readline(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let line = socket_gets(mrb, self_, args)?;
    if line.is_nil() {
        Err(eof_error(mrb))
    } else {
        Ok(line)
    }
}

/// The next byte, waiting for one; `None` at the end.
fn take_byte(mrb: &Mrb, source: &dyn SocketIo) -> Result<Option<u8>, Error> {
    ready_of(refill(mrb, source, Wait::Blocking)?);
    Ok(source.io().rbuf.borrow_mut().pop_front())
}

/// The next character, one byte, as a socket reads in binary mode, which
/// CRuby's `rsock_init_sock` sets; `None` at the end.
fn take_char(mrb: &Mrb, source: &dyn SocketIo) -> Result<Option<Vec<u8>>, Error> {
    Ok(take_byte(mrb, source)?.map(|byte| vec![byte]))
}

/// `getc` answers the next character, `nil` at the end.
fn socket_getc(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(match take_char(mrb, reader_of(mrb, self_)?)? {
        Some(char) => mrb.str_new(&char)?.as_value(),
        None => qnil().as_value(),
    })
}

/// `readchar` answers the next character, raising `EOFError` at the end.
fn socket_readchar(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    match take_char(mrb, reader_of(mrb, self_)?)? {
        Some(char) => Ok(mrb.str_new(&char)?.as_value()),
        None => Err(eof_error(mrb)),
    }
}

/// `getbyte` answers the next byte as an Integer, `nil` at the end.
fn socket_getbyte(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(match take_byte(mrb, reader_of(mrb, self_)?)? {
        Some(byte) => byte.into_value(mrb),
        None => qnil().as_value(),
    })
}

/// `readbyte` answers the next byte as an Integer, raising `EOFError` at the
/// end.
fn socket_readbyte(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    match take_byte(mrb, reader_of(mrb, self_)?)? {
        Some(byte) => Ok(byte.into_value(mrb)),
        None => Err(eof_error(mrb)),
    }
}

/// `each_char { |char| }` yields each character to the end.
fn socket_each_char(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let block = required_block(mrb, "each_char")?;
    while let Some(char) = take_char(mrb, reader_of(mrb, self_)?)? {
        in_arena_scope(mrb, || {
            block.call::<_, Value>(mrb, [mrb.str_new(&char)?.as_value()])
        })?;
    }
    Ok(self_)
}

/// `each_byte { |byte| }` yields each byte as an Integer to the end.
fn socket_each_byte(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let block = required_block(mrb, "each_byte")?;
    while let Some(byte) = take_byte(mrb, reader_of(mrb, self_)?)? {
        block.call::<_, Value>(mrb, [byte.into_value(mrb)])?;
    }
    Ok(self_)
}

/// Put `bytes` back before what the buffer holds, for the next read to take
/// first.
fn push_back(source: &dyn SocketIo, bytes: &[u8]) {
    let mut rbuf = source.io().rbuf.borrow_mut();
    bytes.iter().rev().for_each(|&byte| rbuf.push_front(byte));
}

/// `ungetc(string)` puts `string`, or the byte an Integer numbers, back for
/// the next read, as CRuby's does in binary mode: a socket's character is
/// one byte, so a number past 255 raises `RangeError`.
fn socket_ungetc(mrb: &Mrb, self_: Value, pushed: Value) -> Result<Value, Error> {
    let source = reader_of(mrb, self_)?;
    let bytes = match Integer::from_value(pushed) {
        Some(_) => {
            let code = i64::try_convert(pushed, mrb)?;
            let byte = u8::try_from(code).map_err(|_| {
                crate::errno::to_error(
                    mrb,
                    mrb.exception_range_error(),
                    &format!("{code} out of char range"),
                )
            })?;
            vec![byte]
        }
        None => string_bytes_of(mrb, pushed)?,
    };
    push_back(source, &bytes);
    Ok(qnil().as_value())
}

/// `ungetbyte(byte)` puts back an Integer's low byte, or a String's bytes;
/// `nil` puts back nothing, as CRuby's does.
fn socket_ungetbyte(mrb: &Mrb, self_: Value, pushed: Value) -> Result<Value, Error> {
    let source = reader_of(mrb, self_)?;
    if pushed.is_nil() {
        return Ok(qnil().as_value());
    }
    match Integer::from_value(pushed) {
        Some(_) => push_back(source, &[i64::try_convert(pushed, mrb)?.to_le_bytes()[0]]),
        None => push_back(source, &string_bytes_of(mrb, pushed)?),
    }
    Ok(qnil().as_value())
}

fn socket_each_line(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    lines::each_line(mrb, self_, args, || SocketLines::new(mrb, self_))
}

fn socket_readlines(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    lines::readlines(mrb, args, || SocketLines::new(mrb, self_))
}

/// `eof?` waits for the next bytes, holding them for the next read, and
/// answers whether the end came instead, as CRuby's fills its buffer.
fn socket_eof_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(!ready_of(refill(
        mrb,
        reader_of(mrb, self_)?,
        Wait::Blocking,
    )?))
}

/// Whether `value` is a socket holding bytes a `gets` read past, which a read
/// answers before the socket is asked, as CRuby's read buffer is.
pub(crate) fn holds_buffered(mrb: &Mrb, value: Value) -> bool {
    source_of(mrb, value).is_ok_and(|source| !source.io().rbuf.borrow().is_empty())
}
