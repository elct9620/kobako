//! The span requests a guest sends to mark spans of its own: an entry
//! naming the span, and an exit closing it with its payload.
//!
//! The host records them without calling the host app, so the payload
//! rides the envelope as typed fields rather than as codec bytes. A field's
//! kind is a closed set: one this layout lacks is refused.

use super::bytes::{Reader, Writer};
use super::{DecodeError, EncodeError};

const KIND_NIL: u8 = 0;
const KIND_BOOL: u8 = 1;
const KIND_INTEGER: u8 = 2;
const KIND_FLOAT: u8 = 3;
const KIND_TEXT: u8 = 4;

/// The key a guest span's entry carries its label under.
pub const LABEL_KEY: &str = "label";

/// The key an exit carries the failure that ended its span under.
pub const EXCEPTION_KEY: &str = "exception";

/// The key an exit carries when the trace closed its span for it.
pub const FORCED_KEY: &str = "forced";

/// The key an exit counts the fields it left out under.
pub const DROPPED_FIELDS_KEY: &str = "dropped_fields";

/// The keys kobako writes on a span the guest opens.
const RESERVED_KEYS: [&str; 4] = [LABEL_KEY, EXCEPTION_KEY, FORCED_KEY, DROPPED_FIELDS_KEY];

/// The prefix kobako's own names stand under.
const RESERVED_PREFIX: &str = "kobako.";

/// Whether `key` is one kobako writes on a span the guest opens, or stands
/// under kobako's prefix, which a guest's payload cannot carry, so a guest
/// never passes for kobako. A key only a span the host opens carries needs
/// none: the span's name tells it apart.
pub fn is_reserved(key: &str) -> bool {
    RESERVED_KEYS.contains(&key) || key.starts_with(RESERVED_PREFIX)
}

/// The guest's request that the host open a span of the guest's own,
/// answered with the id its exit names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanEntry<'a> {
    pub label: &'a str,
}

/// The guest's request that the host close the span `id` names, with the
/// exception that ended its block, if one did, its payload in order, and
/// how many of its fields the guest could not read and left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpanExit<'a> {
    pub id: u32,
    pub exception: Option<(&'a str, &'a str)>,
    pub fields: Vec<(&'a str, FieldValue<'a>)>,
    pub dropped_fields: u32,
}

/// One payload value a span exit carries. A float travels as the bits of
/// its IEEE 754 binary64, so a field compares by what the wire holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldValue<'a> {
    Nil,
    Bool(bool),
    Integer(i64),
    Float(u64),
    Text(&'a str),
}

impl FieldValue<'_> {
    /// `value` as the field the wire carries.
    pub fn float(value: f64) -> Self {
        FieldValue::Float(value.to_bits())
    }
}

impl<'a> SpanEntry<'a> {
    pub(crate) fn decode(bytes: &'a [u8]) -> Result<Self, DecodeError> {
        let label = core::str::from_utf8(bytes)
            .map_err(|_| DecodeError::new("a span entry's label is not valid UTF-8"))?;
        Ok(SpanEntry { label })
    }

    pub(crate) fn encode<'w>(&self, writer: &'w mut Writer) -> &'w mut Writer {
        writer.remainder(self.label.as_bytes())
    }
}

impl<'a> SpanExit<'a> {
    pub(crate) fn decode(bytes: &'a [u8]) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(bytes);
        let id = reader.read_u32()?;
        let exception = match reader.read_u8()? {
            0 => None,
            1 => Some((reader.read_text()?, reader.read_text()?)),
            _ => return Err(DecodeError::new("a span exit's failed flag must be 0 or 1")),
        };
        // Every field opens with its key's `u32` length and its kind.
        let count = reader.read_count(
            size_of::<u32>() + 1,
            DecodeError::new("a span exit counts more fields than it carries"),
        )?;
        let mut fields = Vec::with_capacity(count);
        for _ in 0..count {
            let key = reader.read_text()?;
            fields.push((key, read_field_value(&mut reader)?));
        }
        let dropped_fields = reader.read_u32()?;
        reader.finish()?;
        Ok(SpanExit {
            id,
            exception,
            fields,
            dropped_fields,
        })
    }

    pub(crate) fn encode<'w>(&self, writer: &'w mut Writer) -> Result<&'w mut Writer, EncodeError> {
        writer.u32(self.id);
        match self.exception {
            None => {
                writer.u8(0);
            }
            Some((class, message)) => {
                writer
                    .u8(1)
                    .bytes(class.as_bytes())?
                    .bytes(message.as_bytes())?;
            }
        }
        writer.count(self.fields.len())?;
        for (key, field) in &self.fields {
            write_field_value(writer.bytes(key.as_bytes())?, *field)?;
        }
        Ok(writer.u32(self.dropped_fields))
    }
}

fn read_field_value<'a>(reader: &mut Reader<'a>) -> Result<FieldValue<'a>, DecodeError> {
    Ok(match reader.read_u8()? {
        KIND_NIL => FieldValue::Nil,
        KIND_BOOL => match reader.read_u8()? {
            0 => FieldValue::Bool(false),
            1 => FieldValue::Bool(true),
            _ => return Err(DecodeError::new("a span field's boolean must be 0 or 1")),
        },
        KIND_INTEGER => FieldValue::Integer(reader.read_u64()?.cast_signed()),
        KIND_FLOAT => FieldValue::Float(reader.read_u64()?),
        KIND_TEXT => FieldValue::Text(reader.read_text()?),
        _ => {
            return Err(DecodeError::new(
                "a span field's kind is not one the registry assigns",
            ))
        }
    })
}

fn write_field_value(writer: &mut Writer, field: FieldValue<'_>) -> Result<(), EncodeError> {
    match field {
        FieldValue::Nil => writer.u8(KIND_NIL),
        FieldValue::Bool(value) => writer.u8(KIND_BOOL).u8(u8::from(value)),
        FieldValue::Integer(value) => writer.u8(KIND_INTEGER).u64(value.cast_unsigned()),
        FieldValue::Float(bits) => writer.u8(KIND_FLOAT).u64(bits),
        FieldValue::Text(text) => writer.u8(KIND_TEXT).bytes(text.as_bytes())?,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::Upcall;

    fn exit_with(fields: Vec<(&'static str, FieldValue<'static>)>) -> SpanExit<'static> {
        SpanExit {
            id: 7,
            exception: Some(("RuntimeError", "boom")),
            fields,
            dropped_fields: 2,
        }
    }

    // @behavior WE-094
    #[test]
    fn golden_layout_pins_each_field_kind() -> Result<(), EncodeError> {
        let exit = exit_with(vec![
            ("n", FieldValue::Nil),
            ("b", FieldValue::Bool(true)),
            ("i", FieldValue::Integer(-2)),
            ("f", FieldValue::float(1.5)),
            ("t", FieldValue::Text("x")),
        ]);
        let mut expected = vec![
            0x0A, // tag: span exit
            0, 0, 0, 7, // id
            1, // failed
            0, 0, 0, 12, // class length
        ];
        expected.extend_from_slice(b"RuntimeError");
        expected.extend_from_slice(&[0, 0, 0, 4]);
        expected.extend_from_slice(b"boom");
        expected.extend_from_slice(&[0, 0, 0, 5]); // five fields
        expected.extend_from_slice(&[0, 0, 0, 1, b'n', 0]);
        expected.extend_from_slice(&[0, 0, 0, 1, b'b', 1, 1]);
        expected.extend_from_slice(&[0, 0, 0, 1, b'i', 2]);
        expected.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe]);
        expected.extend_from_slice(&[0, 0, 0, 1, b'f', 3]);
        expected.extend_from_slice(&[0x3f, 0xf8, 0, 0, 0, 0, 0, 0]);
        expected.extend_from_slice(&[0, 0, 0, 1, b't', 4, 0, 0, 0, 1, b'x']);
        expected.extend_from_slice(&[0, 0, 0, 2]); // two fields left out
        let encoded = Upcall::SpanExit(exit.clone()).encode()?;
        assert_eq!(
            encoded, expected,
            "a span exit must write each field as its key, its kind byte, then its value"
        );
        assert_eq!(
            Upcall::decode(&encoded),
            Ok(Upcall::SpanExit(exit)),
            "a span exit must read back as the exit that was written"
        );
        Ok(())
    }

    #[test]
    fn the_keys_kobako_writes_are_reserved() {
        assert_eq!(
            [
                "label",
                "exception",
                "forced",
                "dropped_fields",
                "kobako.event",
                "rows",
                "kobakos"
            ]
            .map(is_reserved),
            [true, true, true, true, true, false, false],
            "is_reserved must answer true for label, exception, forced, dropped_fields, and a kobako. key alone"
        );
    }

    // @behavior WE-095
    #[test]
    fn a_field_kind_the_registry_lacks_is_refused() -> Result<(), EncodeError> {
        let mut bytes = Upcall::SpanExit(exit_with(vec![("k", FieldValue::Nil)])).encode()?;
        let kind = bytes.len() - 5;
        bytes[kind] = 5;
        assert!(
            Upcall::decode(&bytes).is_err(),
            "a span exit holding a field of kind 5 must be refused"
        );
        Ok(())
    }

    #[test]
    fn a_field_count_past_the_bytes_left_is_refused() -> Result<(), EncodeError> {
        let mut bytes = Upcall::SpanExit(SpanExit {
            id: 1,
            exception: None,
            fields: Vec::new(),
            dropped_fields: 0,
        })
        .encode()?;
        let count = bytes.len() - 8;
        bytes[count..count + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(
            Upcall::decode(&bytes).is_err(),
            "a span exit counting more fields than its bytes hold must be refused before it \
             allocates"
        );
        Ok(())
    }
}
