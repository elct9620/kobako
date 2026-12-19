//! The message cap every list the ABI carries is held to, and how a Wasm
//! Driver reports a list it could not hand across, whether the invocation
//! body or an upcall moves one. Each failure carries its kind, and each
//! caller reads it, because depth decides what the same problem means:
//! before the export call it is a `Trap`, inside a callback it is a wire
//! failure the guest receives. An oversized payload reads the same at either
//! depth.

use kobako_transport::abi::MAX_MESSAGE_LEN;
use kobako_transport::envelope::EncodeError;

// The size-limit messages here and in the endpoint name the cap as 16 MiB, so
// moving the cap fails the build until they are reworded with it.
const _: () = assert!(MAX_MESSAGE_LEN == 16 << 20);

/// For a payload the host would write past the cap, at any write boundary.
const OVERSIZED_PAYLOAD_MESSAGE: &str = "payload exceeds the 16 MiB limit";

/// Why a host write of a list into the guest failed.
pub enum WriteError<F> {
    /// The host refuses the write: the bytes are past the payload cap, or
    /// the allocator or the memory is missing or mistyped. Carries why.
    Refused(&'static str),
    /// The guest trapped while giving room for the list.
    Trapped(F),
    /// The room or the return area lies outside the guest's memory.
    OutOfBounds,
}

/// Why a host read of a list the guest named failed.
pub enum ReadError {
    /// The host refuses the read: the guest has no memory to read. Carries
    /// why.
    Refused(&'static str),
    TooLarge,
    OutOfBounds,
}

impl ReadError {
    /// Why the host could not read the guest's `what`, whichever depth
    /// carries it.
    pub fn reason(&self, what: &str) -> String {
        match self {
            Self::Refused(message) => (*message).to_string(),
            Self::TooLarge => format!("{what} {OVERSIZED_PAYLOAD_MESSAGE}"),
            Self::OutOfBounds => format!("the Sandbox produced an out-of-bounds {what}"),
        }
    }
}

/// Every host write boundary routes its length through here, and takes it
/// back as the ABI's width, which the cap keeps whole.
pub fn checked_payload_len(len: usize) -> Result<u32, &'static str> {
    u32::try_from(len)
        .ok()
        .filter(|_| len <= MAX_MESSAGE_LEN)
        .ok_or(OVERSIZED_PAYLOAD_MESSAGE)
}

/// A message the host could not encode, read as past the cap: a field
/// outgrew its `u32` prefix, and the ABI names a message's length in a
/// `u32` too, so no cap holds such a message.
pub(super) fn oversized(_: EncodeError) -> &'static str {
    OVERSIZED_PAYLOAD_MESSAGE
}

/// `bytes`, held to the cap before a write boundary is reached, for a
/// caller that answers an oversized message differently from the write.
pub(super) fn within_cap(bytes: Vec<u8>) -> Result<Vec<u8>, &'static str> {
    checked_payload_len(bytes.len())?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::{checked_payload_len, MAX_MESSAGE_LEN};

    // @behavior WE-059
    #[test]
    fn a_transfer_of_nothing_or_at_the_cap_is_admitted() {
        assert_eq!(
            (
                checked_payload_len(0),
                checked_payload_len(MAX_MESSAGE_LEN).map(usize::try_from)
            ),
            (Ok(0), Ok(Ok(MAX_MESSAGE_LEN))),
            "0 bytes and MAX_MESSAGE_LEN bytes through checked_payload_len must be admitted"
        );
    }

    // @behavior WE-060
    #[test]
    fn a_transfer_past_the_cap_is_refused() {
        assert!(
            checked_payload_len(MAX_MESSAGE_LEN + 1).is_err()
                && checked_payload_len(usize::MAX).is_err(),
            "one byte past MAX_MESSAGE_LEN and usize::MAX through checked_payload_len must be \
             refused"
        );
    }
}
