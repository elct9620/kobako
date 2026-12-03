//! The yield position: a block's arguments and answer as value trees.

use kobako_codec::msgpack::codec::{Encoder, Error};

use super::Value;

use crate::yielder::{YieldError, Yielder};

impl Yielder<'_> {
    /// The bundled codec's spelling of `call_payload`: encode the
    /// positional arguments as one msgpack array and decode what the
    /// block answered.
    pub fn call_values(&mut self, args: &[Value]) -> Result<Value, YieldError> {
        let body = self.call_payload(&encode_args(args)?)?;
        decode_body(&body)
    }
}

/// Positional yield arguments ride as one msgpack array, the same
/// shape the Ruby Yielder encodes.
fn encode_args(args: &[Value]) -> Result<Vec<u8>, YieldError> {
    let mut encoder = Encoder::new();
    write_args(&mut encoder, args)
        .map(|()| encoder.into_bytes())
        .map_err(|err| YieldError::Refused(format!("yield arguments are not encodable: {err}")))
}

/// Each argument sits one level into the array, and its nesting counts
/// from there.
fn write_args(encoder: &mut Encoder, args: &[Value]) -> Result<(), Error> {
    encoder.write_array_len(args.len())?;
    args.iter().try_for_each(|arg| arg.encode_at(encoder, 1))
}

/// Decode a value-carrying arm's payload. The envelope framed it, so a
/// fault here is the codec's — the guest answered with bytes this
/// endpoint's schema cannot read.
fn decode_body(body: &[u8]) -> Result<Value, YieldError> {
    super::from_payload(body)
        .map_err(|err| YieldError::Aborted(format!("malformed Yield Reply payload: {err}")))
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use kobako_codec::msgpack::codec::{to_vec, MAX_PAYLOAD_VALUES};
    use kobako_runtime::error::Trap;
    use kobako_runtime::yielder::Yielder as RawYielder;
    use kobako_transport::envelope::YieldReply;

    use super::*;

    /// A raw yielder answering from a canned script, recording
    /// what the Yielder sent into the guest.
    struct ScriptedYielder {
        replies: VecDeque<Result<YieldReply, Trap>>,
        sent: Vec<Vec<u8>>,
    }

    impl RawYielder for ScriptedYielder {
        fn frame(&self) -> u32 {
            0
        }

        fn yield_to_block(&mut self, _frame: u32, args: &[u8]) -> Result<YieldReply, Trap> {
            self.sent.push(args.to_vec());
            self.replies.pop_front().expect("script exhausted")
        }
    }

    fn script(replies: Vec<YieldReply>) -> ScriptedYielder {
        ScriptedYielder {
            replies: replies.into_iter().map(Ok).collect(),
            sent: Vec::new(),
        }
    }

    // @behavior T-172
    #[test]
    fn call_ships_the_args_as_one_msgpack_array() {
        let reply = YieldReply::Ok(to_vec(&Value::Int(42)).unwrap());
        let mut raw = script(vec![reply]);

        Yielder::new(&mut raw)
            .call_values(&[Value::Int(21)])
            .unwrap();

        assert_eq!(
            raw.sent,
            // msgpack fixarray of one element (0x91) holding int 21 (0x15).
            vec![vec![0x91, 0x15]],
            "positional yield arguments through Yielder::call must ride as one msgpack array"
        );
    }

    // @behavior T-268
    #[test]
    fn call_reads_the_answer_back() {
        let reply = YieldReply::Ok(to_vec(&Value::Int(42)).unwrap());
        let mut raw = script(vec![reply]);

        let answer = Yielder::new(&mut raw)
            .call_values(&[Value::Int(21)])
            .unwrap();

        assert_eq!(
            answer,
            Value::Int(42),
            "the block's answer through Yielder::call must read back as this schema's value"
        );
    }

    // An array of 262144 Integers is 262145 values, one past the budget.
    // @behavior T-289
    #[test]
    fn an_answer_past_the_value_budget_never_reaches_the_receiver() {
        let mut wide = vec![0xdd];
        wide.extend_from_slice(&(MAX_PAYLOAD_VALUES as u32).to_be_bytes());
        wide.resize(wide.len() + MAX_PAYLOAD_VALUES, 0x01);
        let mut raw = script(vec![YieldReply::Ok(wide)]);

        let answer = Yielder::new(&mut raw).call_values(&[]);

        assert_eq!(
            answer,
            Err(YieldError::Aborted(
                "malformed Yield Reply payload: malformed msgpack structure: payload holds \
                 more values than its budget"
                    .into()
            )),
            "a block answer holding more values than the budget through Yielder::call_values \
             must fail the yield instead of answering the receiver"
        );
    }

    // @behavior T-166
    #[test]
    fn an_ok_arm_this_schema_cannot_read_aborts() {
        let mut raw = script(vec![YieldReply::Ok(vec![0xc1])]);

        let answer = Yielder::new(&mut raw).call_values(&[]);

        assert!(
            matches!(answer, Err(YieldError::Aborted(_))),
            "a well-framed reply whose payload this endpoint's schema cannot read must \
             abort the yield rather than answer it"
        );
    }
}
