//! The message cap every list the ABI carries is held to: the host refuses
//! one it would hand the guest before handing it, and a Wasm Driver reports
//! one the guest names past it as `TooLarge` before copying it. Depth decides
//! what a refusal means, a `Trap` before the export call and a wire failure
//! the guest receives inside a callback, but it reads the same at either.

use kobako_transport::abi::MAX_MESSAGE_LEN;
use kobako_transport::envelope::EncodeError;

// The size-limit messages here and in the endpoint name the cap as 16 MiB, so
// moving the cap fails the build until they are reworded with it.
const _: () = assert!(MAX_MESSAGE_LEN == 16 << 20);

/// For a payload the host would write past the cap, at any write boundary.
const OVERSIZED_PAYLOAD_MESSAGE: &str = "payload exceeds the 16 MiB limit";

/// For a Preamble past the cap, named by what a Host App registered into
/// it, since no argument of the invocation it fails is too large.
pub(crate) const OVERSIZED_PREAMBLE_MESSAGE: &str =
    "the preloaded snippets, bound Services, and flags exceed the 16 MiB limit";

/// A list the guest named past the cap, refused before the host copies it.
pub struct TooLarge;

impl TooLarge {
    /// Why the host could not read the guest's `what`, whichever depth
    /// carries it.
    pub fn reason(&self, what: &str) -> String {
        format!("{what} {OVERSIZED_PAYLOAD_MESSAGE}")
    }
}

/// A list's length as the ABI's width, which the cap keeps whole.
pub(super) fn checked_payload_len(len: usize) -> Result<u32, &'static str> {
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

/// `bytes`, held to the cap before the host hands them to the guest.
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
