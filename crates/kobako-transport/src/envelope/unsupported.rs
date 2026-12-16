//! A receiver saying it does not serve the operation it was sent.
//!
//! It is an answer rather than a breakage, so it rides every operation's
//! answer as its own arm and the caller decides whether to fall back or
//! give up. It names no operation: the caller knows what it sent.

use super::bytes::{Reader, Writer};
use super::{tag, DecodeError, EncodeError};

/// The only kind defined. A kind this reader predates reads as this one,
/// so a later kind still delivers its message.
const KIND_UNSUPPORTED: u8 = 0;

/// The refusal a receiver answers with when it does not serve an
/// operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported {
    pub message: String,
}

impl Unsupported {
    pub fn new(message: impl Into<String>) -> Self {
        Unsupported {
            message: message.into(),
        }
    }

    /// This refusal as a whole answer. Every operation's answer spells
    /// the arm the same way, so a receiver refusing a tag it cannot
    /// read needs no answer type to refuse it in.
    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        writer
            .u8(tag::UNSUPPORTED)
            .u8(KIND_UNSUPPORTED)
            .bytes(self.message.as_bytes())?;
        Ok(writer.into_bytes())
    }

    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        reader.read_u8()?;
        let message = reader.read_text()?.to_owned();
        // The last thing its answer carries, so whatever follows belongs
        // to a later version of these fields, as for a Fault.
        reader.skip_unknown_fields();
        Ok(Unsupported { message })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CallReply, CompileReply, Outcome, YieldReply};
    use super::*;

    // @behavior WE-069
    #[test]
    fn an_unsupported_answer_round_trips_on_every_operation() -> Result<(), EncodeError> {
        let refusal = Unsupported::new("not served");
        assert_eq!(
            refusal.encode()?,
            CallReply::Unsupported(refusal.clone()).encode()?,
            "an Unsupported encoded on its own must be the same answer every operation carries"
        );
        assert_eq!(
            (
                CallReply::decode(&CallReply::Unsupported(refusal.clone()).encode()?),
                YieldReply::decode(&YieldReply::Unsupported(refusal.clone()).encode()?),
                CompileReply::decode(&CompileReply::Unsupported(refusal.clone()).encode()?),
                Outcome::decode(&Outcome::Unsupported(refusal.clone()).encode()?),
            ),
            (
                Ok(CallReply::Unsupported(refusal.clone())),
                Ok(YieldReply::Unsupported(refusal.clone())),
                Ok(CompileReply::Unsupported(refusal.clone())),
                Ok(Outcome::Unsupported(refusal)),
            ),
            "an Unsupported through each answer's encode and decode must arrive as it was \
             given"
        );
        Ok(())
    }

    // @behavior WE-070
    #[test]
    fn a_kind_this_reader_predates_still_delivers_its_message() {
        let bytes = [0x15, 9, 0, 0, 0, 1, b'm'];
        assert_eq!(
            CallReply::decode(&bytes),
            Ok(CallReply::Unsupported(Unsupported::new("m"))),
            "a Call's reply carrying an Unsupported of an unknown kind must read as the one \
             kind defined, its message intact"
        );
    }

    // @behavior WE-090
    #[test]
    fn a_field_this_reader_predates_is_skipped() {
        let bytes = [0x15, 0, 0, 0, 0, 1, b'm', 0xff];
        assert_eq!(
            CallReply::decode(&bytes),
            Ok(CallReply::Unsupported(Unsupported::new("m"))),
            "a Call's reply carrying an Unsupported with a trailing field must skip it, \
             its message intact"
        );
    }
}
