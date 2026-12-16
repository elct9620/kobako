//! The frame the parity harness and its oracles exchange over a pipe: a
//! big-endian length word, its high bit set for a harness-level error
//! message, then that many bytes.

use std::io::{self, Read, Write};

/// Width in bytes of the length word in front of every frame.
const FRAME_LEN_SIZE: usize = 4;

/// The longest frame a reader allocates for: a declared length is read
/// before anything else, so this bounds what it may make the reader
/// allocate.
const MAX_FRAME_LEN: usize = 64 * 1024 * 1024;

/// High bit of the length word: the payload is an error message, not an
/// answer.
const ERROR_FLAG: u32 = 0x8000_0000;

/// The next frame's bytes, or `None` once the peer closed the pipe between
/// frames. A frame longer than `MAX_FRAME_LEN` is refused.
pub fn read(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut header = [0u8; FRAME_LEN_SIZE];
    match input.read_exact(&mut header) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(err) => return Err(err),
    }
    let len = u32::from_be_bytes(header) as usize;
    if len > MAX_FRAME_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("frame length {len} exceeds {MAX_FRAME_LEN}"),
        ));
    }
    let mut payload = vec![0u8; len];
    input.read_exact(&mut payload)?;
    Ok(Some(payload))
}

/// Write `payload` as one frame, marked as an error message when
/// `is_error`, and flush it so the peer reads it at once. A payload longer
/// than `MAX_FRAME_LEN` is refused, as `read` refuses one.
pub fn write(output: &mut impl Write, payload: &[u8], is_error: bool) -> io::Result<()> {
    let len = u32::try_from(payload.len())
        .ok()
        .filter(|_| payload.len() <= MAX_FRAME_LEN)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("frame length {} exceeds {MAX_FRAME_LEN}", payload.len()),
            )
        })?;
    let word = if is_error { len | ERROR_FLAG } else { len };
    output.write_all(&word.to_be_bytes())?;
    output.write_all(payload)?;
    output.flush()
}
