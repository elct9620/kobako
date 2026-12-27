//! What the Ruby frontend's MessagePack Codec asks before it builds a guest
//! payload. The msgpack gem builds the values; the rules on which payloads
//! may be built are `kobako-codec`'s, so both frontends refuse the same ones.

use magnus::value::Lazy;
use magnus::{Error as MagnusError, ExceptionClass, RModule, RString, Ruby, function, prelude::*};

use kobako_codec::msgpack::{Decoder, Error, MAX_PAYLOAD_VALUES, MapAccess, SeqAccess, Visitor};

static INVALID_TYPE_ERROR: Lazy<ExceptionClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["Codec", "InvalidTypeError"]));

static INVALID_ENCODING_ERROR: Lazy<ExceptionClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["Codec", "InvalidEncodingError"]));

pub(crate) fn register(kobako: RModule) -> Result<(), MagnusError> {
    kobako.define_singleton_method("assert_payload_buildable", function!(assert_buildable, 1))
}

/// Refuse a payload past the value budget or the nesting bound, or holding
/// text that is not UTF-8, which the gem would build before anyone could
/// tell. Any other bytes the Codec cannot read stop the gem at the same
/// value, so it words those refusals.
fn assert_buildable(ruby: &Ruby, payload: RString) -> Result<(), MagnusError> {
    let read = crate::with_bytes(payload, |bytes| {
        Decoder::new(bytes)
            .with_value_budget(Some(MAX_PAYLOAD_VALUES))
            .read(IgnoredAny)
    });
    match read {
        Err(Error::Malformed(reason)) => Err(MagnusError::new(
            ruby.get_inner(&INVALID_TYPE_ERROR),
            reason,
        )),
        Err(error @ Error::Utf8) => Err(MagnusError::new(
            ruby.get_inner(&INVALID_ENCODING_ERROR),
            error.to_string(),
        )),
        _ => Ok(()),
    }
}

/// Takes any value and builds nothing, as serde's `IgnoredAny` does.
struct IgnoredAny;

impl Visitor for IgnoredAny {
    type Value = ();

    fn visit_unit(self) -> Result<(), Error> {
        Ok(())
    }
    fn visit_bool(self, _: bool) -> Result<(), Error> {
        Ok(())
    }
    fn visit_i64(self, _: i64) -> Result<(), Error> {
        Ok(())
    }
    fn visit_u64(self, _: u64) -> Result<(), Error> {
        Ok(())
    }
    fn visit_f64(self, _: f64) -> Result<(), Error> {
        Ok(())
    }
    fn visit_str(self, _: &str) -> Result<(), Error> {
        Ok(())
    }
    fn visit_bytes(self, _: &[u8]) -> Result<(), Error> {
        Ok(())
    }
    fn visit_sym(self, _: &str) -> Result<(), Error> {
        Ok(())
    }
    fn visit_handle(self, _: u32) -> Result<(), Error> {
        Ok(())
    }
    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<(), Error> {
        while seq.next_element_seed(IgnoredAny)?.is_some() {}
        Ok(())
    }
    fn visit_map<A: MapAccess>(self, mut map: A) -> Result<(), Error> {
        while map.next_key_seed(IgnoredAny)?.is_some() {
            map.next_value_seed(IgnoredAny)?;
        }
        Ok(())
    }
}
