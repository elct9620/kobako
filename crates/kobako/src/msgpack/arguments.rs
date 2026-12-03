//! The invocation arguments a Run or a Call carries, in this schema's
//! shape.

use kobako_codec::msgpack::codec::{self, Decode, Decoder, Encode, Encoder};

use super::Value;

/// The invocation arguments a Call or a Run carries: a 2-element msgpack
/// array, `args` then `kwargs`. Both elements are always present, so field
/// positions stay stable when either is empty.
///
/// The positional-versus-keyword split lives here rather than in the
/// envelope because it is Ruby's call semantics, not the wire's: a
/// codec for a language without them carries whatever shape it needs and
/// the envelope is unchanged.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Arguments {
    pub args: Vec<Value>,
    pub kwargs: Vec<(String, Value)>,
}

impl Arguments {
    pub fn new(args: Vec<Value>, kwargs: Vec<(String, Value)>) -> Self {
        Arguments { args, kwargs }
    }
}

impl Encode for Arguments {
    /// `kwargs` keys are Symbols (ext 0x00) on the wire. Each argument
    /// sits two levels into the frame, and its nesting counts from there.
    fn encode(&self, encoder: &mut Encoder) -> Result<(), codec::Error> {
        encoder.write_array_len(2)?;
        encoder.write_array_len(self.args.len())?;
        for arg in &self.args {
            arg.encode_at(encoder, 2)?;
        }
        encoder.write_map_len(self.kwargs.len())?;
        for (name, value) in &self.kwargs {
            encoder.write_sym(name)?;
            value.encode_at(encoder, 2)?;
        }
        Ok(())
    }
}

impl Decode for Arguments {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, codec::Error> {
        let frame = Value::decode(decoder)?;
        // `try_into` on a Vec succeeds iff the length matches, which the
        // guard establishes.
        let [args_value, kwargs_value]: [Value; 2] = match frame {
            Value::Array(items) if items.len() == 2 => items.try_into().unwrap(),
            _ => {
                return Err(codec::Error::Malformed(
                    "an invocation payload must be a 2-element array of args and kwargs",
                ))
            }
        };

        let args = match args_value {
            Value::Array(items) => items,
            _ => return Err(codec::Error::Malformed("payload args must be an array")),
        };
        let kwargs = match kwargs_value {
            Value::Map(pairs) => {
                let mut out = Vec::with_capacity(pairs.len());
                for (key, value) in pairs {
                    match key {
                        Value::Sym(name) => out.push((name, value)),
                        _ => {
                            return Err(codec::Error::Malformed(
                                "payload kwargs keys must be Symbol (ext 0x00)",
                            ))
                        }
                    }
                }
                out
            }
            _ => return Err(codec::Error::Malformed("payload kwargs must be a map")),
        };
        Ok(Arguments { args, kwargs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kobako_codec::msgpack::codec::{from_slice, to_vec};

    // @behavior WP-001
    #[test]
    fn round_trips_positional_and_keyword_arguments() {
        let arguments = Arguments::new(
            vec![Value::Int(1), Value::Str("two".into())],
            vec![("force".into(), Value::Bool(true))],
        );
        let encoded = to_vec(&arguments).unwrap();
        assert_eq!(
            from_slice::<Arguments>(&encoded),
            Ok(arguments),
            "an invocation payload must survive an encode and decode with both argument kinds"
        );
    }

    // @behavior WP-002
    #[test]
    fn an_empty_payload_keeps_both_positions() {
        let encoded = to_vec(&Arguments::default()).unwrap();
        assert_eq!(
            encoded,
            vec![0x92, 0x90, 0x80],
            "a call with no arguments must still emit both the args array and the kwargs map"
        );
        assert_eq!(
            from_slice::<Arguments>(&encoded),
            Ok(Arguments::default()),
            "an empty invocation payload must decode as empty rather than as a malformed frame"
        );
    }

    // @behavior WP-094
    #[test]
    fn kwargs_keys_ride_as_symbols() {
        let encoded = to_vec(&Arguments::new(
            Vec::new(),
            vec![("name".into(), Value::Nil)],
        ))
        .unwrap();
        let kwargs = match from_slice::<Value>(&encoded).unwrap() {
            Value::Array(items) => items[1].clone(),
            other => panic!("expected a 2-element frame, got {other:?}"),
        };
        assert_eq!(
            kwargs,
            Value::Map(vec![(Value::Sym("name".into()), Value::Nil)]),
            "a kwargs key must reach the wire as an ext 0x00 Symbol, never as a str"
        );
    }

    // @behavior WP-003
    #[test]
    fn a_string_kwargs_key_is_refused() {
        let bytes = to_vec(&Value::Array(vec![
            Value::Array(Vec::new()),
            Value::Map(vec![(Value::Str("name".into()), Value::Nil)]),
        ]))
        .unwrap();
        assert!(
            from_slice::<Arguments>(&bytes).is_err(),
            "a kwargs key that is not a Symbol must be rejected as a wire violation"
        );
    }

    #[test]
    fn an_argument_counts_its_nesting_from_inside_the_frame() {
        use kobako_codec::msgpack::codec::{Error, MAX_NESTING_DEPTH};

        // Each argument sits two levels into the `[args, kwargs]` frame.
        let nested =
            |levels: usize| (0..levels).fold(Value::Nil, |inner, _| Value::Array(vec![inner]));
        let at_cap = Arguments::new(vec![nested(MAX_NESTING_DEPTH - 2)], Vec::new());
        let past_cap = Arguments::new(
            Vec::new(),
            vec![("deep".into(), nested(MAX_NESTING_DEPTH - 1))],
        );
        assert_eq!(
            to_vec(&at_cap).and_then(|bytes| from_slice::<Arguments>(&bytes)),
            Ok(at_cap),
            "an argument reaching the cap inside the frame must be written and read back"
        );
        assert_eq!(
            to_vec(&past_cap),
            Err(Error::Malformed("nesting exceeds maximum depth")),
            "an argument past the cap inside the frame must be refused before it is written, \
             as the decoder would refuse the payload"
        );
    }

    // @behavior WP-005
    #[test]
    fn a_frame_of_the_wrong_arity_is_refused() {
        let bytes = to_vec(&Value::Array(vec![Value::Array(Vec::new())])).unwrap();
        assert!(
            from_slice::<Arguments>(&bytes).is_err(),
            "an invocation payload that is not a 2-element array must be rejected"
        );
    }
}
