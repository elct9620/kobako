//! The Call envelope — a message inviting the other side to run one
//! method and answer.
//!
//! Borrows from the buffer it decoded, so the payload reaches a frontend
//! as a view rather than a copy.

use super::bytes::{Reader, Writer};
use super::{tag, DecodeError, EncodeError};

/// Whether `target` names a bound constant or a capability Handle. The tag
/// is explicit so a side reads the routing fields without interpreting any
/// encoding but this one.
const KIND_PATH: u8 = 0;
const KIND_HANDLE: u8 = 1;

/// The most a Capability Handle id may be: the wire pins ids to the positive
/// i32 range, so no table issues one past it and no side takes one.
pub const MAX_HANDLE_ID: u32 = 0x7fff_ffff;

/// The object a Call is addressed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    /// A bound constant's path — `"MyService::KV"`, or a single segment
    /// like `"File"`.
    Path(&'a str),
    /// A capability Handle, by the id this invocation's table issued.
    Handle(u32),
}

/// One dispatch invitation: where it goes, what to run, whether a block
/// came with it, and the arguments the resolved method consumes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call<'a> {
    pub target: Target<'a>,
    pub method: &'a str,
    pub block_given: bool,
    pub payload: &'a [u8],
}

impl<'a> Call<'a> {
    pub(crate) fn decode(bytes: &'a [u8]) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(bytes);
        let target = match reader.read_u8()? {
            KIND_PATH => Target::Path(reader.read_text()?),
            KIND_HANDLE => Target::Handle(reader.read_u32()?),
            _ => return Err(DecodeError::new("Call kind must be 0 (path) or 1 (handle)")),
        };
        match target {
            Target::Handle(0) => {
                return Err(DecodeError::new(
                    "Call target Handle id 0 is the invalid sentinel",
                ))
            }
            Target::Handle(id) if id > MAX_HANDLE_ID => {
                return Err(DecodeError::new(
                    "Call target Handle id must be at most 0x7fff_ffff",
                ))
            }
            _ => {}
        }
        let method = reader.read_text()?;
        let block_given = match reader.read_u8()? {
            0 => false,
            1 => true,
            _ => return Err(DecodeError::new("Call block_given must be 0 or 1")),
        };
        Ok(Call {
            target,
            method,
            block_given,
            payload: reader.remaining(),
        })
    }

    pub(crate) fn write<'w>(&self, writer: &'w mut Writer) -> Result<&'w mut Writer, EncodeError> {
        match self.target {
            Target::Path(path) => writer.u8(KIND_PATH).bytes(path.as_bytes())?,
            Target::Handle(id) => writer.u8(KIND_HANDLE).u32(id),
        };
        Ok(writer
            .bytes(self.method.as_bytes())?
            .u8(u8::from(self.block_given))
            .remainder(self.payload))
    }
}

/// A Call's message as a guest sends it: the upcall tag and the routing,
/// then the payload a codec wrote after them. A payload is the message's
/// tail, so a codec that writes it straight after the routing leaves
/// nothing to copy when the Call goes out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallMessage {
    message: Vec<u8>,
    routing: usize,
}

impl CallMessage {
    /// The message routing a Call to `method` on `target`, its payload not
    /// written yet.
    pub fn new(target: Target<'_>, method: &str) -> Result<Self, EncodeError> {
        let call = Call {
            target,
            method,
            block_given: false,
            payload: &[],
        };
        let mut writer = Writer::new();
        call.write(writer.u8(tag::CALL))?;
        let message = writer.into_bytes();
        Ok(Self {
            routing: message.len(),
            message,
        })
    }

    /// Hand `payload` the message and keep what it writes after the
    /// routing. The routing is set again once `payload` returns, so where
    /// the Call goes is the transport's to decide: a codec that touches the
    /// routing spoils only its own payload.
    pub fn write<E>(self, payload: impl FnOnce(Vec<u8>) -> Result<Vec<u8>, E>) -> Result<Self, E> {
        let routing = self.message[..self.routing].to_vec();
        let mut message = payload(self.message)?;
        match message.get_mut(..self.routing) {
            Some(head) => head.copy_from_slice(&routing),
            None => message = routing,
        }
        Ok(Self {
            message,
            routing: self.routing,
        })
    }

    /// The bytes the guest hands the host's upcall, marked with whether a
    /// block came with the Call: the routing's last byte.
    pub fn into_bytes(mut self, block_given: bool) -> Vec<u8> {
        self.message[self.routing - 1] = u8::from(block_given);
        self.message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes `call` writes as an upcall's body.
    fn body(call: &Call<'_>) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        call.write(&mut writer)?;
        Ok(writer.into_bytes())
    }

    // @behavior WE-009
    #[test]
    fn a_path_target_round_trips() -> Result<(), EncodeError> {
        let call = Call {
            target: Target::Path("MyService::KV"),
            method: "get",
            block_given: false,
            payload: b"\x92\x90\x80",
        };
        let encoded = body(&call)?;
        assert_eq!(
            Call::decode(&encoded),
            Ok(call),
            "a constant-path Call must survive a host encode and decode unchanged"
        );
        Ok(())
    }

    // @behavior WE-010
    #[test]
    fn a_handle_target_round_trips() -> Result<(), EncodeError> {
        let call = Call {
            target: Target::Handle(7),
            method: "commit",
            block_given: true,
            payload: b"",
        };
        let encoded = body(&call)?;
        assert_eq!(
            Call::decode(&encoded),
            Ok(call),
            "a Handle-targeted Call must survive a host encode and decode unchanged"
        );
        Ok(())
    }

    // @behavior WE-011
    #[test]
    fn the_payload_is_borrowed_not_interpreted() -> Result<(), EncodeError> {
        // Bytes that are not valid msgpack: the envelope layer must carry
        // them through untouched, since the payload's encoding is not its
        // concern.
        let call = Call {
            target: Target::Path("S"),
            method: "m",
            block_given: false,
            payload: &[0xc1, 0xff, 0x00],
        };
        let encoded = body(&call)?;
        assert_eq!(
            Call::decode(&encoded).map(|c| c.payload.to_vec()),
            Ok(vec![0xc1, 0xff, 0x00]),
            "a payload the envelope cannot parse must still cross unchanged"
        );
        Ok(())
    }

    // @behavior WE-012
    #[test]
    fn golden_layout_pins_the_path_kind_and_field_order() -> Result<(), EncodeError> {
        let call = Call {
            target: Target::Path("S"),
            method: "m",
            block_given: true,
            payload: b"\x01",
        };
        assert_eq!(
            body(&call)?,
            vec![
                0, // kind: path
                0, 0, 0, 1, b'S', // target
                0, 0, 0, 1, b'm', // method
                1,    // block_given
                0x01, // payload remainder
            ],
            "a constant-path Call must encode as kind byte 0 followed by target, method, \
             block flag, and payload in that order"
        );
        Ok(())
    }

    // @behavior WE-013
    #[test]
    fn golden_layout_pins_the_handle_kind_and_its_bare_id() -> Result<(), EncodeError> {
        let call = Call {
            target: Target::Handle(0x0102_0304),
            method: "m",
            block_given: false,
            payload: b"",
        };
        assert_eq!(
            body(&call)?,
            vec![
                1, // kind: handle
                1, 2, 3, 4, // target: the id alone, with no length prefix
                0, 0, 0, 1, b'm', // method
                0,    // block_given
            ],
            "a Handle-targeted Call must encode as kind byte 1 followed by the bare \
             big-endian id, not a length-prefixed byte string"
        );
        Ok(())
    }

    // @behavior WE-014
    #[test]
    fn an_unknown_kind_is_refused() {
        let bytes = [9u8, 0, 0, 0, 0];
        assert!(
            Call::decode(&bytes).is_err(),
            "a Call kind that is neither path nor handle must be rejected as a wire violation"
        );
    }

    // @behavior WE-015
    #[test]
    fn handle_id_zero_is_refused() -> Result<(), EncodeError> {
        let call_bytes = {
            let mut w = Writer::new();
            w.u8(KIND_HANDLE).u32(0).bytes(b"m")?.u8(0);
            w.into_bytes()
        };
        assert!(
            Call::decode(&call_bytes).is_err(),
            "the invalid-sentinel Handle id must be rejected in the target position"
        );
        Ok(())
    }

    // @behavior WE-091
    #[test]
    fn a_handle_id_past_the_wire_range_is_refused() -> Result<(), EncodeError> {
        let call_of = |id: u32| -> Result<Vec<u8>, EncodeError> {
            let mut w = Writer::new();
            w.u8(KIND_HANDLE).u32(id).bytes(b"m")?.u8(0);
            Ok(w.into_bytes())
        };
        assert!(
            Call::decode(&call_of(0x7fff_ffff)?).is_ok()
                && Call::decode(&call_of(0x8000_0000)?).is_err(),
            "a Call read off the wire must take a Handle id of 0x7fff_ffff in the target \
             position and refuse 0x8000_0000"
        );
        Ok(())
    }

    // @behavior WE-016
    #[test]
    fn a_non_boolean_block_flag_is_refused() -> Result<(), EncodeError> {
        let bytes = {
            let mut w = Writer::new();
            w.u8(KIND_PATH).bytes(b"S")?.bytes(b"m")?.u8(2);
            w.into_bytes()
        };
        assert!(
            Call::decode(&bytes).is_err(),
            "a block_given byte that is neither 0 nor 1 must be rejected rather than coerced"
        );
        Ok(())
    }

    // @behavior WE-017
    #[test]
    fn a_truncated_call_is_refused() {
        let bytes = [KIND_PATH, 0, 0, 0, 4, b'a'];
        assert!(
            Call::decode(&bytes).is_err(),
            "a Call whose target length overruns the message must be rejected, not truncated"
        );
    }

    /// The Call `message` reaches the host as, marked with `block_given`.
    fn sent(message: CallMessage, block_given: bool) -> Result<Vec<u8>, DecodeError> {
        let bytes = message.into_bytes(block_given);
        match crate::envelope::Upcall::decode(&bytes)? {
            crate::envelope::Upcall::Call(call) => {
                assert_eq!(
                    (call.target, call.method, call.block_given),
                    (Target::Path("MyService::KV"), "put", block_given),
                    "a CallMessage must reach the host routed where it was made for"
                );
                Ok(call.payload.to_vec())
            }
            other => panic!("a CallMessage must reach the host as a Call, got {other:?}"),
        }
    }

    #[test]
    fn a_written_payload_follows_the_routing() -> Result<(), Box<dyn std::error::Error>> {
        for block_given in [false, true] {
            let message =
                CallMessage::new(Target::Path("MyService::KV"), "put")?.write(|mut message| {
                    message.extend_from_slice(b"\x92\x90\x80");
                    Ok::<_, EncodeError>(message)
                })?;
            assert_eq!(
                sent(message, block_given)?,
                b"\x92\x90\x80",
                "a payload a guest writes into a CallMessage must reach the host as the Call's \
                 payload"
            );
        }
        Ok(())
    }

    #[test]
    fn a_codec_that_rewrites_the_routing_still_reaches_the_same_method(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let made = CallMessage::new(Target::Path("MyService::KV"), "put")?;
        let routing = made.routing;
        for (rewrite, payload) in [
            (vec![0xff; routing + 2], vec![0xff, 0xff]),
            (vec![0x14], Vec::new()),
        ] {
            let message = made
                .clone()
                .write(|_| Ok::<_, EncodeError>(rewrite.clone()))?;
            assert_eq!(
                sent(message, false)?,
                payload,
                "a CallMessage whose codec returned {rewrite:02x?} must still reach the method it \
                 was made for, since the routing is the transport's to decide"
            );
        }
        Ok(())
    }
}
