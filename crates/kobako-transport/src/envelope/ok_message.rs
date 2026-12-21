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
    /// writes after it. The tag is set again once `value` returns, so the
    /// arm is the transport's to decide, as it is for every other arm: a
    /// codec that touches the tag spoils only its own value.
    pub fn write<E>(value: impl FnOnce(Vec<u8>) -> Result<Vec<u8>, E>) -> Result<Self, E> {
        let mut message = value(vec![tag::OK])?;
        match message.first_mut() {
            Some(first) => *first = tag::OK,
            None => message.push(tag::OK),
        }
        Ok(OkMessage(message))
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// The message carrying `value`, copied in once, for a side that answers
/// with bytes it does not own.
impl From<&[u8]> for OkMessage {
    fn from(value: &[u8]) -> Self {
        let mut message = Vec::with_capacity(1 + value.len());
        message.push(tag::OK);
        message.extend_from_slice(value);
        OkMessage(message)
    }
}

impl std::ops::Deref for OkMessage {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0[1..]
    }
}

/// An answer's value on its ok arm, read where it arrived: the message stays
/// whole and the value is its tail, so reading an answer copies nothing.
#[derive(Clone, Eq)]
pub struct OkValue {
    message: Vec<u8>,
    start: usize,
}

impl OkValue {
    /// The value of `message`, whose bytes from `start` on are the value.
    pub(crate) fn of(message: Vec<u8>, start: usize) -> Self {
        OkValue { message, start }
    }
}

impl From<Vec<u8>> for OkValue {
    fn from(value: Vec<u8>) -> Self {
        OkValue::of(value, 0)
    }
}

impl std::ops::Deref for OkValue {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.message[self.start..]
    }
}

impl PartialEq for OkValue {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl std::fmt::Debug for OkValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("OkValue").field(&&**self).finish()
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
            Outcome::decode(Outcome::Ok(message).encode()?),
            Ok(Outcome::Ok(OkValue::of(vec![0x2a], 0))),
            "a value a guest writes into an OkMessage must reach the host as the Outcome's value"
        );
        Ok(())
    }

    #[test]
    fn a_codec_that_rewrites_the_tag_still_answers_on_the_ok_arm() -> Result<(), EncodeError> {
        for rewrite in [vec![0x14, 0x2a], Vec::new()] {
            let message = OkMessage::write(|_| Ok::<_, EncodeError>(rewrite.clone()))?;
            assert!(
                matches!(
                    Outcome::decode(Outcome::Ok(message).encode()?),
                    Ok(Outcome::Ok(_))
                ),
                "an OkMessage whose codec returned {rewrite:02x?} must still reach the host on \
                 the ok arm, since the arm is the transport's to decide"
            );
        }
        Ok(())
    }
}
