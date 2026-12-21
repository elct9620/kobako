//! The message of an answer on its ok arm, written before the answer.
//!
//! A value is the tail of the message that carries it, so a codec that
//! writes the value straight after the tag leaves nothing to copy when the
//! answer is encoded. Every answer spells its ok arm with the same tag,
//! which is what lets one message serve the Outcome and the Yield Reply.

use super::tag;

/// An answer's message on its ok arm: the tag, then the value a codec
/// wrote after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OkMessage(Vec<u8>);

impl OkMessage {
    /// Hand `value` a message holding only the ok tag, and keep what it
    /// writes after it.
    pub fn write<E>(value: impl FnOnce(Vec<u8>) -> Result<Vec<u8>, E>) -> Result<Self, E> {
        value(vec![tag::OK]).map(OkMessage)
    }

    /// The message carrying `value`, for a test that builds an answer by
    /// hand.
    #[cfg(test)]
    pub(crate) fn of(value: &[u8]) -> Self {
        let mut message = vec![tag::OK];
        message.extend_from_slice(value);
        OkMessage(message)
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::{EncodeError, Outcome};

    #[test]
    fn a_written_value_follows_the_ok_tag() -> Result<(), EncodeError> {
        let message = OkMessage::write(|mut message| {
            message.push(0x2a);
            Ok::<_, EncodeError>(message)
        })?;
        assert_eq!(
            Outcome::decode(&Outcome::Ok(message).encode()?),
            Ok(Outcome::Ok(vec![0x2a])),
            "a value a guest writes into an OkMessage must reach the host as the Outcome's value"
        );
        Ok(())
    }
}
