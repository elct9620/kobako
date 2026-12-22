//! Byte primitives for the Envelope: unsigned big-endian integers,
//! length-prefixed byte strings, counted lists, and the trailing remainder.
//!
//! `Reader` borrows rather than copies, so a decoded envelope's payload is
//! a view into the caller's buffer and reaches a frontend without a second
//! allocation.

use super::{DecodeError, EncodeError};

const TRUNCATED_ERROR: DecodeError = DecodeError::new("Envelope ended before its declared length");

/// Cursor over one message. Every read either advances past a complete
/// field or fails, so a truncated message can never be mistaken for a
/// short one.
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Reader { bytes, pos: 0 }
    }

    pub(crate) fn read_u8(&mut self) -> Result<u8, DecodeError> {
        let [byte] = *self.take()?;
        Ok(byte)
    }

    pub(crate) fn read_u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_be_bytes(*self.take()?))
    }

    pub(crate) fn read_u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_be_bytes(*self.take()?))
    }

    pub(crate) fn read_i64(&mut self) -> Result<i64, DecodeError> {
        Ok(i64::from_be_bytes(*self.take()?))
    }

    /// A `u32` length followed by that many bytes. A length no `usize`
    /// holds is past every message, so it reads as one cut short.
    pub(crate) fn read_bytes(&mut self) -> Result<&'a [u8], DecodeError> {
        let len = usize::try_from(self.read_u32()?).map_err(|_| TRUNCATED_ERROR)?;
        let slice = self.remaining().get(..len).ok_or(TRUNCATED_ERROR)?;
        self.pos += len;
        Ok(slice)
    }

    /// The next `N` bytes, consumed whole or not at all.
    fn take<const N: usize>(&mut self) -> Result<&'a [u8; N], DecodeError> {
        let bytes = self.remaining().first_chunk().ok_or(TRUNCATED_ERROR)?;
        self.pos += N;
        Ok(bytes)
    }

    /// A byte string carrying UTF-8. Every text field in the envelope is
    /// validated at decode so a frontend receives `&str` without repeating
    /// the check.
    pub(crate) fn read_text(&mut self) -> Result<&'a str, DecodeError> {
        core::str::from_utf8(self.read_bytes()?)
            .map_err(|_| DecodeError::new("Envelope text field is not valid UTF-8"))
    }

    /// A `u32` count followed by that many byte strings, each carrying
    /// UTF-8.
    ///
    /// The elements are copied rather than borrowed: a binding's path and
    /// a panic's `available` names outlive the frame buffer they arrive in.
    pub(crate) fn read_text_list(&mut self) -> Result<Vec<String>, DecodeError> {
        self.read_list(|reader| Ok(reader.read_text()?.to_owned()))
    }

    /// A `u32` count followed by that many byte strings of any content,
    /// copied for the same reason as `read_text_list`.
    pub(crate) fn read_bytes_list(&mut self) -> Result<Vec<Vec<u8>>, DecodeError> {
        self.read_list(|reader| Ok(reader.read_bytes()?.to_vec()))
    }

    /// A `u32` count of items each at least `min_len` bytes long. A count
    /// past what the bytes left can hold can never be satisfied, so it is
    /// refused with `too_many` before it sizes an allocation or bounds work.
    pub(crate) fn read_count(
        &mut self,
        min_len: usize,
        too_many: DecodeError,
    ) -> Result<usize, DecodeError> {
        usize::try_from(self.read_u32()?)
            .ok()
            .filter(|&count| count <= self.remaining().len() / min_len)
            .ok_or(too_many)
    }

    fn read_list<T>(
        &mut self,
        mut element: impl FnMut(&mut Self) -> Result<T, DecodeError>,
    ) -> Result<Vec<T>, DecodeError> {
        // Every element opens with a `u32` length.
        let count = self.read_count(size_of::<u32>(), TRUNCATED_ERROR)?;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(element(self)?);
        }
        Ok(out)
    }

    /// Everything not yet consumed. The trailing field of an envelope that
    /// carries one, so its extent comes from the transport rather than a
    /// repeated length.
    pub(crate) fn remaining(&self) -> &'a [u8] {
        &self.bytes[self.pos..]
    }

    /// Consume whatever is left without reading it. The extension seam:
    /// a field a later contract version appends is invisible to a reader
    /// built before it, and must not read as a framing desync.
    pub(crate) fn skip_unknown_fields(&mut self) {
        self.pos = self.bytes.len();
    }

    /// Refuse anything left over. Used by envelopes whose last field is
    /// self-delimiting, where trailing bytes signal a framing desync.
    pub(crate) fn finish(self) -> Result<(), DecodeError> {
        if self.pos == self.bytes.len() {
            Ok(())
        } else {
            Err(DecodeError::new(
                "Envelope carries bytes past its last field",
            ))
        }
    }
}

/// Set the `header` a message was started with again, once whoever writes its
/// body handed it back. One handed back shorter than the header holds the
/// header alone.
pub(crate) fn set_header(message: &mut Vec<u8>, header: &[u8]) {
    if message.len() < header.len() {
        message.resize(header.len(), 0);
    }
    message[..header.len()].copy_from_slice(header);
}

/// Accumulator for one message.
#[derive(Default)]
pub(crate) struct Writer {
    out: Vec<u8>,
}

impl Writer {
    pub(crate) fn new() -> Self {
        Writer::default()
    }

    pub(crate) fn u8(&mut self, byte: u8) -> &mut Self {
        self.out.push(byte);
        self
    }

    pub(crate) fn u32(&mut self, value: u32) -> &mut Self {
        self.out.extend_from_slice(&value.to_be_bytes());
        self
    }

    pub(crate) fn u64(&mut self, value: u64) -> &mut Self {
        self.out.extend_from_slice(&value.to_be_bytes());
        self
    }

    pub(crate) fn i64(&mut self, value: i64) -> &mut Self {
        self.out.extend_from_slice(&value.to_be_bytes());
        self
    }

    /// A length or a count, as the `u32` that prefixes what it measures.
    pub(crate) fn count(&mut self, n: usize) -> Result<&mut Self, EncodeError> {
        Ok(self.u32(u32::try_from(n)?))
    }

    pub(crate) fn bytes(&mut self, bytes: &[u8]) -> Result<&mut Self, EncodeError> {
        self.count(bytes.len())?;
        self.out.extend_from_slice(bytes);
        Ok(self)
    }

    /// A field `body` writes in place, prefixed by its length once it is
    /// written, so a nested field is written once.
    pub(crate) fn framed(
        &mut self,
        body: impl FnOnce(&mut Self) -> Result<(), EncodeError>,
    ) -> Result<&mut Self, EncodeError> {
        let at = self.out.len();
        self.u32(0);
        body(self)?;
        let len = u32::try_from(self.out.len() - at - size_of::<u32>())?;
        self.out[at..at + size_of::<u32>()].copy_from_slice(&len.to_be_bytes());
        Ok(self)
    }

    /// The trailing field: written without a length, since the transport
    /// already carries the message's extent.
    pub(crate) fn remainder(&mut self, bytes: &[u8]) -> &mut Self {
        self.out.extend_from_slice(bytes);
        self
    }

    pub(crate) fn list<S: AsRef<[u8]>>(&mut self, items: &[S]) -> Result<&mut Self, EncodeError> {
        self.count(items.len())?;
        for item in items {
            self.bytes(item.as_ref())?;
        }
        Ok(self)
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // @behavior WE-003
    #[test]
    fn round_trips_every_primitive() -> Result<(), EncodeError> {
        let mut w = Writer::new();
        w.u8(7)
            .u32(0xdead_beef)
            .u64(0x0123_4567_89ab_cdef)
            .bytes(b"kv")?
            .list(&[&b"a"[..], &b"bc"[..]])?;
        w.remainder(b"tail");
        let encoded = w.into_bytes();

        let mut r = Reader::new(&encoded);
        assert_eq!(
            r.read_u8(),
            Ok(7),
            "a u8 must round-trip through the writer"
        );
        assert_eq!(
            r.read_u32(),
            Ok(0xdead_beef),
            "a u32 must round-trip big-endian"
        );
        assert_eq!(
            r.read_u64(),
            Ok(0x0123_4567_89ab_cdef),
            "a u64 must round-trip big-endian"
        );
        assert_eq!(
            r.read_bytes(),
            Ok(&b"kv"[..]),
            "a length-prefixed byte string must round-trip"
        );
        assert_eq!(
            r.read_text_list(),
            Ok(vec!["a".to_owned(), "bc".to_owned()]),
            "a counted list must round-trip element for element"
        );
        assert_eq!(
            r.remaining(),
            b"tail",
            "the trailing field must be everything the prefixed fields left"
        );
        Ok(())
    }

    // @behavior WE-004
    #[test]
    fn u32_is_big_endian_on_the_wire() {
        let mut w = Writer::new();
        w.u32(1);
        assert_eq!(
            w.into_bytes(),
            vec![0, 0, 0, 1],
            "a u32 must encode big-endian so both peers read the same number"
        );
    }

    // @behavior WE-005
    #[test]
    fn a_length_running_past_the_end_is_refused() {
        // Declares 8 bytes but supplies 2.
        let bytes = [0, 0, 0, 8, b'h', b'i'];
        let mut r = Reader::new(&bytes);
        assert!(
            r.read_bytes().is_err(),
            "a byte string whose length overruns the message must be rejected, not truncated"
        );
    }

    // @behavior WE-006
    #[test]
    fn a_count_larger_than_the_message_is_refused() {
        // Declares 0xffff_ffff elements in a 4-byte message.
        let bytes = [0xff, 0xff, 0xff, 0xff];
        let mut r = Reader::new(&bytes);
        assert!(
            r.read_text_list().is_err(),
            "a list count the message cannot satisfy must be rejected before any allocation"
        );
    }

    // @behavior WE-007
    #[test]
    fn non_utf8_in_a_text_field_is_refused() -> Result<(), EncodeError> {
        let mut w = Writer::new();
        w.bytes(&[0xff, 0xfe])?;
        let encoded = w.into_bytes();
        let mut r = Reader::new(&encoded);
        assert!(
            r.read_text().is_err(),
            "a text field carrying non-UTF-8 bytes must be rejected at decode"
        );
        Ok(())
    }

    // @behavior WE-008
    #[test]
    fn trailing_bytes_after_a_self_delimiting_field_are_refused() -> Result<(), EncodeError> {
        let mut w = Writer::new();
        w.bytes(b"ok")?.remainder(b"!");
        let encoded = w.into_bytes();
        let mut r = Reader::new(&encoded);
        r.read_bytes().unwrap();
        assert!(
            r.finish().is_err(),
            "bytes past an envelope's last field must fail loudly as a framing desync"
        );
        Ok(())
    }

    // @behavior WE-097
    #[test]
    fn a_length_past_its_u32_prefix_is_refused_when_written() {
        let widest = usize::try_from(u32::MAX).expect("a 64-bit host's usize holds every u32");
        let mut w = Writer::new();
        assert_eq!(
            (w.count(widest).is_ok(), w.count(widest + 1).err()),
            (true, Some(EncodeError)),
            "a length of u32::MAX must be written whole, and one past it refused rather than \
             written short"
        );
        assert_eq!(
            w.into_bytes(),
            vec![0xff; 4],
            "a refused length must leave nothing of itself in the message"
        );
    }
}
