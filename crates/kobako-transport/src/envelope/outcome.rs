//! The Outcome envelope — one invocation's final result.
//!
//! Every Panic field is typed here, so a host attributes a failed
//! invocation and reports the correction for it without decoding a payload
//! byte. Only the ok arm carries codec-encoded bytes.

use super::bytes::{Reader, Writer};
use super::{DecodeError, EncodeError, ErrorRecord, OkMessage, OkValue, Unsupported, tag};

/// Who a failed invocation attributes to.
///
/// The wire field is an open set of byte strings, but only two values
/// carry meaning — so both sides read and write it through this type and
/// cannot come to spell either one differently. An Outcome whose value no
/// origin spells attributes to the sandbox rather than widening what a
/// Service can claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Origin {
    /// The guest script raised, or a boot step faulted.
    #[default]
    Sandbox,
    /// An unrescued Service call raised.
    Service,
}

impl Origin {
    /// This attribution's spelling on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Origin::Sandbox => "sandbox",
            Origin::Service => "service",
        }
    }

    /// Read a wire spelling back, `None` for one no origin spells.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "sandbox" => Some(Origin::Sandbox),
            "service" => Some(Origin::Service),
            _ => None,
        }
    }
}

/// How an invocation ended. The value stays in its message either way: the
/// message it arrived in where a side reads the Outcome, and the one it was
/// written into where a guest writes one, so it is never copied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome<V = OkValue> {
    /// The invocation completed; the bytes are its value, codec-encoded.
    Ok(V),
    /// The invocation terminated with an uncaught exception.
    Panic(Panic),
    /// The guest does not serve the invocation it was sent.
    Unsupported(Unsupported),
}

/// An uncaught top-level failure, plus what attribution and correction need.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Panic {
    pub origin: Origin,
    pub error: ErrorRecord,
    /// The names the invocation could have used in place of the one it
    /// named. Empty when the failure offers no correction.
    pub available: Vec<String>,
}

impl Outcome {
    pub fn decode(message: Vec<u8>) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(&message);
        match reader.read_u8()? {
            tag::OK => {
                let start = message.len() - reader.remaining().len();
                Ok(Outcome::Ok(OkValue::of(message, start)))
            }
            tag::PANIC => {
                let origin = Origin::from_name(reader.read_text()?).unwrap_or(Origin::Sandbox);
                let error = ErrorRecord::read(&mut reader)?;
                let available = reader.read_text_list()?;
                reader.finish()?;
                Ok(Outcome::Panic(Panic {
                    origin,
                    error,
                    available,
                }))
            }
            tag::UNSUPPORTED => Ok(Outcome::Unsupported(Unsupported::read(&mut reader)?)),
            _ => Err(DecodeError::new(
                "Outcome tag must be 0x10 (ok), 0x14 (panic), or 0x15 (unsupported)",
            )),
        }
    }
}

impl Outcome<OkMessage> {
    pub fn encode(self) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        match self {
            Outcome::Ok(message) => return Ok(message.into_bytes()),
            Outcome::Panic(panic) => {
                writer
                    .u8(tag::PANIC)
                    .bytes(panic.origin.name().as_bytes())?;
                panic.error.write(&mut writer)?;
                writer.list(&panic.available)?;
            }
            Outcome::Unsupported(refusal) => return refusal.encode(),
        }
        Ok(writer.into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panic_sample() -> Panic {
        Panic {
            origin: Origin::Sandbox,
            error: ErrorRecord {
                name: "RuntimeError".into(),
                message: "boom".into(),
                backtrace: vec!["(eval):1".into()],
            },
            available: Vec::new(),
        }
    }

    /// The message a guest would write for `outcome`.
    fn message_of(outcome: &Outcome) -> Result<Vec<u8>, EncodeError> {
        match outcome.clone() {
            Outcome::Ok(value) => Outcome::Ok(OkMessage::from(&*value)),
            Outcome::Panic(panic) => Outcome::Panic(panic),
            Outcome::Unsupported(refusal) => Outcome::Unsupported(refusal),
        }
        .encode()
    }

    // @behavior WE-027
    #[test]
    fn an_ok_outcome_round_trips() -> Result<(), EncodeError> {
        let outcome = Outcome::Ok(OkValue::of(vec![0x2a], 0));
        let bytes = message_of(&outcome)?;
        assert_eq!(
            Outcome::decode(bytes),
            Ok(outcome),
            "an ok Outcome must survive a host encode and decode unchanged"
        );
        Ok(())
    }

    #[test]
    fn an_ok_outcome_reads_its_value_where_it_arrived() -> Result<(), DecodeError> {
        let message = vec![0x10, 0x2a, 0x2b];
        let arrived = message.as_ptr();
        match Outcome::decode(message)? {
            Outcome::Ok(value) => assert_eq!(
                value.as_ptr(),
                arrived.wrapping_add(1),
                "an ok Outcome's value must be read in the message it arrived in, not a copy"
            ),
            other => panic!("expected the ok arm, got {other:?}"),
        }
        Ok(())
    }

    // @behavior WE-028
    #[test]
    fn a_panic_round_trips() -> Result<(), EncodeError> {
        let outcome = Outcome::Panic(panic_sample());
        let bytes = message_of(&outcome)?;
        assert_eq!(
            Outcome::decode(bytes),
            Ok(outcome),
            "a Panic Outcome must survive a host encode and decode unchanged"
        );
        Ok(())
    }

    // @behavior WE-029
    #[test]
    fn a_panic_carrying_available_names_round_trips() -> Result<(), EncodeError> {
        let outcome = Outcome::Panic(Panic {
            available: vec!["Worker".into(), "Helper".into()],
            ..panic_sample()
        });
        let bytes = message_of(&outcome)?;
        assert_eq!(
            Outcome::decode(bytes),
            Ok(outcome),
            "a Panic offering a correction must carry its names through in order"
        );
        Ok(())
    }

    // @behavior WE-030
    #[test]
    fn a_panic_offering_no_correction_decodes_as_an_empty_list() -> Result<(), EncodeError> {
        let bytes = message_of(&Outcome::Panic(panic_sample()))?;
        match Outcome::decode(bytes) {
            Ok(Outcome::Panic(panic)) => assert!(
                panic.available.is_empty(),
                "a Panic with no correction to offer must decode as an empty list, not a decode error"
            ),
            other => panic!("expected a Panic, got {other:?}"),
        }
        Ok(())
    }

    // @behavior WE-031
    #[test]
    fn attribution_reads_origin_alone() -> Result<(), EncodeError> {
        let service = Panic {
            origin: Origin::Service,
            ..panic_sample()
        };
        assert_eq!(
            Outcome::decode(message_of(&Outcome::Panic(service.clone()))?),
            Ok(Outcome::Panic(service)),
            "a Panic written with Service attribution must decode back to it, since the \
             origin field is all a host reads to attribute"
        );
        Ok(())
    }

    // @behavior WE-032
    #[test]
    fn bytes_past_the_available_list_are_refused() -> Result<(), EncodeError> {
        let mut bytes = message_of(&Outcome::Panic(panic_sample()))?;
        bytes.push(0x2a);
        assert!(
            Outcome::decode(bytes).is_err(),
            "a Panic is self-delimiting to its last field, so trailing bytes must fail as a framing desync"
        );
        Ok(())
    }

    // @behavior WE-033
    #[test]
    fn an_unrecognised_origin_attributes_to_the_sandbox() -> Result<(), EncodeError> {
        // Written by hand: the origin field is an open set on the wire, so
        // this is the shape a third-party guest can legally produce and the
        // one the fallback rule exists for.
        let mut writer = Writer::new();
        writer.u8(tag::PANIC).bytes(b"something-else")?;
        panic_sample().error.write(&mut writer)?;
        writer.list::<&[u8]>(&[])?;
        assert_eq!(
            Outcome::decode(writer.into_bytes()),
            Ok(Outcome::Panic(panic_sample())),
            "an origin outside the reserved set must decode as sandbox attribution rather \
             than widening what a Service can claim"
        );
        Ok(())
    }

    // @behavior WE-034
    #[test]
    fn golden_layout_pins_the_ok_tag() -> Result<(), EncodeError> {
        assert_eq!(
            message_of(&Outcome::Ok(OkValue::of(vec![0x2a], 0)))?,
            vec![0x10, 0x2a],
            "an ok Outcome must encode as tag byte 0x10 followed by the value alone"
        );
        Ok(())
    }

    // @behavior WE-035
    #[test]
    fn golden_layout_pins_the_panic_field_order() -> Result<(), EncodeError> {
        let panic = Panic {
            origin: Origin::Service,
            error: ErrorRecord {
                name: "E".into(),
                message: "m".into(),
                backtrace: vec!["l".into()],
            },
            available: vec!["W".into()],
        };
        assert_eq!(
            message_of(&Outcome::Panic(panic))?,
            vec![
                0x14, // tag: panic
                0, 0, 0, 7, b's', b'e', b'r', b'v', b'i', b'c', b'e', // origin
                0, 0, 0, 1, b'E', // name
                0, 0, 0, 1, b'm', // message
                0, 0, 0, 1, // backtrace count
                0, 0, 0, 1, b'l', // backtrace[0]
                0, 0, 0, 1, // available count
                0, 0, 0, 1, b'W', // available[0]
            ],
            "attribution reads origin before the Error Record, so the field order must stay fixed"
        );
        Ok(())
    }

    // @behavior WE-036
    #[test]
    fn a_zero_length_outcome_is_refused() {
        assert!(
            Outcome::decode(Vec::new()).is_err(),
            "a zero-length Outcome must be rejected as a wire violation"
        );
    }

    // @behavior WE-037
    #[test]
    fn an_unknown_outcome_tag_is_refused() {
        assert!(
            Outcome::decode(vec![0x11, 0x00]).is_err(),
            "an Outcome tag outside its arms must be rejected as a wire violation"
        );
    }
}
