//! The Reply envelope and its reverse-direction sibling, the Yield Reply.
//!
//! Success-versus-fault is decided by a tag byte rather than a reserved
//! payload value, so a side learns the outcome of a Call whatever schema
//! the payload carries. Each tag is the answer's arm in the shared
//! registry, so the same byte means the same arm in every answer.

use super::bytes::{Reader, Writer};
use super::{tag, DecodeError, EncodeError, ErrorRecord, Fault, OkMessage, OkValue, Unsupported};

/// The answer to one dispatch Call. The value is the message it was written
/// into where the host builds an answer, and a borrow of the Envelope where
/// the guest reads one, so neither side copies a large value to frame it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallReply<B = OkMessage> {
    /// The method returned; the bytes are the value, codec-encoded.
    Ok(B),
    /// The method refused or failed. Typed rather than codec-encoded:
    /// every field of a Fault is kobako's, so a guest reads a refusal
    /// whatever schema it speaks.
    Fault(Fault),
    /// A block exit unwound the method; the guest continues that exit,
    /// which it kept, so nothing of it crosses.
    Break,
    /// The receiver does not serve the request it was sent.
    Unsupported(Unsupported),
}

impl<'a> CallReply<&'a [u8]> {
    pub fn decode(bytes: &'a [u8]) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(bytes);
        match reader.read_u8()? {
            tag::OK => Ok(CallReply::Ok(reader.remaining())),
            // No `finish` here: a Fault owns everything after the tag,
            // including the fields a later contract version appends.
            tag::FAULT => Ok(CallReply::Fault(Fault::read(&mut reader)?)),
            tag::BREAK => {
                reader.finish()?;
                Ok(CallReply::Break)
            }
            tag::UNSUPPORTED => Ok(CallReply::Unsupported(Unsupported::read(&mut reader)?)),
            _ => Err(DecodeError::new(
                "Reply tag must be 0x10 (ok), 0x11 (fault), 0x12 (break), or 0x15 (unsupported)",
            )),
        }
    }
}

impl CallReply {
    pub fn encode(self) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        match self {
            CallReply::Ok(message) => return Ok(message.into_bytes()),
            CallReply::Fault(fault) => {
                fault.write(writer.u8(tag::FAULT))?;
            }
            CallReply::Break => {
                writer.u8(tag::BREAK);
            }
            CallReply::Unsupported(refusal) => return refusal.encode(),
        }
        Ok(writer.into_bytes())
    }
}

/// The answer to one Yield Call. The value stays in its message either way:
/// the message it arrived in where a side reads the answer, and the one it
/// was written into where a guest writes one, so it is never copied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YieldReply<V = OkValue> {
    /// The block completed; the bytes are its value, codec-encoded.
    Ok(V),
    /// The block ran `break` or `return` to a frame past the Service.
    /// The guest keeps the exit, so the Service is only unwound.
    Break,
    /// The block raised, or failed in a way the host re-raises at the
    /// yield site.
    Error(ErrorRecord),
    /// The guest supports no block.
    Unsupported(Unsupported),
}

impl YieldReply {
    pub fn decode(message: Vec<u8>) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(&message);
        match reader.read_u8()? {
            tag::OK => {
                let start = message.len() - reader.remaining().len();
                Ok(YieldReply::Ok(OkValue::of(message, start)))
            }
            tag::BREAK => {
                reader.finish()?;
                Ok(YieldReply::Break)
            }
            tag::ERROR => {
                let record = ErrorRecord::read(&mut reader)?;
                reader.finish()?;
                Ok(YieldReply::Error(record))
            }
            tag::UNSUPPORTED => Ok(YieldReply::Unsupported(Unsupported::read(&mut reader)?)),
            _ => Err(DecodeError::new("Yield Reply tag is not recognised")),
        }
    }
}

impl YieldReply<OkMessage> {
    pub fn encode(self) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        match self {
            YieldReply::Ok(message) => return Ok(message.into_bytes()),
            YieldReply::Break => {
                writer.u8(tag::BREAK);
            }
            YieldReply::Error(record) => {
                record.write(writer.u8(tag::ERROR))?;
            }
            YieldReply::Unsupported(refusal) => return refusal.encode(),
        }
        Ok(writer.into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Reply `bytes` decode to, its value copied out so it compares with
    /// the Reply a side built.
    fn decode_owned(bytes: &[u8]) -> Result<CallReply, DecodeError> {
        Ok(match CallReply::decode(bytes)? {
            CallReply::Ok(value) => CallReply::Ok(OkMessage::from(value)),
            CallReply::Fault(fault) => CallReply::Fault(fault),
            CallReply::Break => CallReply::Break,
            CallReply::Unsupported(refusal) => CallReply::Unsupported(refusal),
        })
    }

    /// The message a guest would write for `reply`.
    fn yield_encoded(reply: &YieldReply) -> Result<Vec<u8>, EncodeError> {
        match reply.clone() {
            YieldReply::Ok(value) => YieldReply::Ok(OkMessage::from(&*value)),
            YieldReply::Break => YieldReply::Break,
            YieldReply::Error(record) => YieldReply::Error(record),
            YieldReply::Unsupported(refusal) => YieldReply::Unsupported(refusal),
        }
        .encode()
    }

    // @behavior WE-018
    #[test]
    fn every_reply_arm_round_trips() -> Result<(), EncodeError> {
        for reply in [
            CallReply::Ok(OkMessage::from(&[0x2a][..])),
            CallReply::Fault(Fault::new(
                super::super::FaultKind::Undefined,
                "no such method",
            )),
            CallReply::Break,
            CallReply::Unsupported(Unsupported::new("no such operation")),
        ] {
            let encoded = reply.clone().encode()?;
            assert_eq!(
                decode_owned(&encoded),
                Ok(reply),
                "a Reply must survive a host encode and decode on every arm"
            );
        }
        Ok(())
    }

    #[test]
    fn an_ok_reply_is_sent_in_the_message_its_value_was_written_into() -> Result<(), EncodeError> {
        let message = OkMessage::from(&[0x2a; 64][..]);
        let written = message.as_ptr();
        let encoded = CallReply::Ok(message).encode()?;
        assert_eq!(
            encoded[1..].as_ptr(),
            written,
            "an ok Reply through CallReply::encode must keep the message its value was written \
             into, not copy the value into another"
        );
        Ok(())
    }

    // @behavior WE-019
    #[test]
    fn an_empty_ok_body_round_trips() -> Result<(), EncodeError> {
        let encoded = CallReply::Ok(OkMessage::from(&[][..])).encode()?;
        assert_eq!(
            CallReply::decode(&encoded),
            Ok(CallReply::Ok(&[][..])),
            "a Reply whose payload is empty must decode as an empty value, not a truncation"
        );
        Ok(())
    }

    // @behavior WE-020
    #[test]
    fn an_unknown_reply_tag_is_refused() {
        assert!(
            CallReply::decode(&[0x13, 0]).is_err(),
            "a Reply tag outside its arms must be rejected as a wire violation"
        );
    }

    // @behavior WE-021
    #[test]
    fn a_zero_length_reply_is_refused() {
        assert!(
            CallReply::decode(&[]).is_err(),
            "a zero-length Reply must be rejected rather than read as a missing tag"
        );
    }

    // @behavior WE-022
    #[test]
    fn every_live_yield_arm_round_trips() -> Result<(), EncodeError> {
        let arms = [
            YieldReply::Ok(OkValue::of(vec![0xa4], 0)),
            YieldReply::Break,
            YieldReply::Error(ErrorRecord {
                name: "LocalJumpError".into(),
                message: "no block".into(),
                backtrace: vec!["(eval):1".into()],
            }),
            YieldReply::Unsupported(Unsupported::new("no block support")),
        ];
        for arm in arms {
            let encoded = yield_encoded(&arm)?;
            assert_eq!(
                YieldReply::decode(encoded),
                Ok(arm),
                "every live Yield Reply arm must survive a host encode and decode"
            );
        }
        Ok(())
    }

    #[test]
    fn an_ok_yield_reply_reads_its_value_where_it_arrived() -> Result<(), DecodeError> {
        let message = vec![tag::OK, 0x2a, 0x2b];
        let arrived = message.as_ptr();
        match YieldReply::decode(message)? {
            YieldReply::Ok(value) => assert_eq!(
                value.as_ptr(),
                arrived.wrapping_add(1),
                "a block's value must be read in the Yield Reply it arrived in, not a copy"
            ),
            other => panic!("expected the ok arm, got {other:?}"),
        }
        Ok(())
    }

    // @behavior WE-024
    #[test]
    fn an_unknown_yield_tag_is_refused() {
        for tag in [0x03, 0x11, 0x7f] {
            assert!(
                YieldReply::decode(vec![tag]).is_err(),
                "a Yield Reply tag {tag:#04x} outside the live set must be rejected as a \
                 wire violation"
            );
        }
    }

    // @behavior WE-025
    #[test]
    fn golden_layout_pins_the_reply_tags() -> Result<(), EncodeError> {
        // The same body on both arms: what separates "the Service returned
        // this" from "the Service failed with this" is the tag alone, which
        // is what lets a side read the outcome without a payload codec.
        assert_eq!(
            CallReply::Ok(OkMessage::from(&[0x2a][..])).encode()?,
            vec![0x10, 0x2a],
            "a successful Reply must encode as tag byte 0x10 followed by the body alone"
        );
        assert_eq!(
            CallReply::Fault(Fault::new(super::super::FaultKind::Runtime, "x")).encode()?,
            vec![0x11, 0, 0, 0, 0, 1, b'x'],
            "a fault Reply must encode as tag byte 0x11 followed by the Fault's own fixed \
             layout, so a guest reads a refusal without reaching a payload codec"
        );
        assert_eq!(
            CallReply::Unsupported(Unsupported::new("x")).encode()?,
            vec![0x15, 0, 0, 0, 0, 1, b'x'],
            "an unsupported Reply must encode as tag byte 0x15 followed by kind 0 and the \
             message"
        );
        assert_eq!(
            CallReply::Break.encode()?,
            vec![0x12],
            "a break Reply must encode as tag byte 0x12 alone, since the guest keeps the exit"
        );
        Ok(())
    }

    // @behavior WE-068
    #[test]
    fn every_answer_takes_its_ok_tag_from_one_registry() -> Result<(), EncodeError> {
        let body = vec![0x2a];
        assert_eq!(
            [
                CallReply::Ok(OkMessage::from(&body[..])).encode()?[0],
                YieldReply::Ok(OkMessage::from(&body[..])).encode()?[0],
                super::super::CompileReply::Ok(vec![body.clone()]).encode()?[0],
                super::super::Outcome::Ok(OkMessage::from(&body[..])).encode()?[0],
            ],
            [0x10, 0x10, 0x10, 0x10],
            "a Reply, a Yield Reply, a Compile Reply and an Outcome on their ok arm must all \
             open with tag byte 0x10"
        );
        Ok(())
    }

    // @behavior WE-026
    #[test]
    fn golden_layout_pins_the_yield_tags() -> Result<(), EncodeError> {
        assert_eq!(
            YieldReply::Ok(OkMessage::from(&[0xc0][..])).encode()?,
            vec![0x10, 0xc0],
            "a Yield Reply carrying the block's value must encode as tag byte 0x10"
        );
        assert_eq!(
            YieldReply::Break.encode()?,
            vec![0x12],
            "a Yield Reply for a block exit must encode as tag byte 0x12 alone"
        );
        assert_eq!(
            YieldReply::Unsupported(Unsupported::new("x")).encode()?,
            vec![0x15, 0, 0, 0, 0, 1, b'x'],
            "a Yield Reply from a guest supporting no block must encode as tag byte 0x15"
        );
        assert_eq!(
            YieldReply::Error(ErrorRecord {
                name: "E".into(),
                message: "m".into(),
                backtrace: Vec::new(),
            })
            .encode()?,
            vec![
                0x13, // tag: error
                0, 0, 0, 1, b'E', // name
                0, 0, 0, 1, b'm', // message
                0, 0, 0, 0, // backtrace count
            ],
            "a Yield Reply carrying a guest failure must encode as tag byte 0x13 followed \
             by an Error Record rather than a codec-encoded body"
        );
        Ok(())
    }
}
