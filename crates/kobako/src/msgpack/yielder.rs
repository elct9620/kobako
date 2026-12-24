//! The yield position: a block's arguments and answer as value trees.

use kobako_codec::msgpack::{Encoder, Error};

use super::Value;

use crate::yielder::{YieldError, Yielder};

impl Yielder<'_> {
    /// The bundled codec's spelling of `call_payload`: encode the
    /// positional arguments as one msgpack array and decode what the
    /// block answered.
    pub fn call_values(&mut self, args: &[Value]) -> Result<Value, YieldError> {
        let mut unencodable = None;
        let request = self.request(|message| {
            let mut encoder = Encoder::from(std::mem::take(message));
            unencodable = write_args(&mut encoder, args).err();
            *message = encoder.into_bytes();
        });
        if let Some(err) = unencodable {
            return Err(YieldError::Refused(format!(
                "Service yielded a value the block cannot receive: {err}"
            )));
        }
        decode_body(&self.send(request)?)
    }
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
    use kobako_codec::msgpack::{MAX_NESTING_DEPTH, MAX_PAYLOAD_VALUES, to_vec};
    use kobako_transport::envelope::YieldReply;

    use crate::yielder::RepliesFromScript;

    use super::*;

    // @behavior T-172
    #[test]
    fn call_ships_the_args_as_one_msgpack_array() {
        let reply = YieldReply::Ok(to_vec(&Value::Int(42)).unwrap().into());
        let mut raw = RepliesFromScript::from_replies(vec![reply]);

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
        let reply = YieldReply::Ok(to_vec(&Value::Int(42)).unwrap().into());
        let mut raw = RepliesFromScript::from_replies(vec![reply]);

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
        let len = u32::try_from(MAX_PAYLOAD_VALUES).expect("an array32 length");
        wide.extend_from_slice(&len.to_be_bytes());
        wide.resize(wide.len() + MAX_PAYLOAD_VALUES, 0x01);
        let mut raw = RepliesFromScript::from_replies(vec![YieldReply::Ok(wide.into())]);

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
        let mut raw = RepliesFromScript::from_replies(vec![YieldReply::Ok(vec![0xc1].into())]);

        let answer = Yielder::new(&mut raw).call_values(&[]);

        assert!(
            matches!(answer, Err(YieldError::Aborted(_))),
            "a well-framed reply whose payload this endpoint's schema cannot read must \
             abort the yield rather than answer it"
        );
    }

    #[test]
    fn an_argument_this_schema_cannot_write_is_refused_before_the_block_runs() {
        let too_deep =
            (0..=MAX_NESTING_DEPTH).fold(Value::Nil, |inner, _| Value::Array(vec![inner]));
        let reply = YieldReply::Ok(to_vec(&Value::Nil).unwrap().into());
        let mut raw = RepliesFromScript::from_replies(vec![reply]);

        let answer = Yielder::new(&mut raw).call_values(&[too_deep]);

        assert!(
            matches!(&answer, Err(YieldError::Refused(message)) if message.starts_with("Service yielded a value the block cannot receive: "))
                && raw.sent.is_empty(),
            "a yield argument nested past the schema's bound through Yielder::call_values must be \
             refused without running the block, got {answer:?} after sending {:?}",
            raw.sent
        );
    }
}
