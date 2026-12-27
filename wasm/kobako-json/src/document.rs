//! Reading JSON text into a tree that takes every member name as text.
//!
//! Under `arbitrary_precision` serde_json hands a number that fits no 64-bit
//! integer over as a map of one member under a private name, and its own tree
//! reads an object a script wrote with that name as a number. The two differ
//! in what follows the name: the number's digits arrive as an owned `String`,
//! which text never does.

use core::fmt;
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

/// The value `text` holds.
pub(crate) fn read(text: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice::<Item>(text).map(Item::into_value)
}

enum Item {
    /// A number's digits, as they were written.
    Digits(String),
    Value(Value),
}

impl Item {
    fn into_value(self) -> Value {
        match self {
            Self::Digits(digits) => Value::String(digits),
            Self::Value(value) => value,
        }
    }
}

impl<'de> Deserialize<'de> for Item {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ItemVisitor)
    }
}

struct ItemVisitor;

impl<'de> Visitor<'de> for ItemVisitor {
    type Value = Item;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("any valid JSON value")
    }

    fn visit_unit<E>(self) -> Result<Item, E> {
        Ok(Item::Value(Value::Null))
    }

    fn visit_bool<E>(self, value: bool) -> Result<Item, E> {
        Ok(Item::Value(Value::Bool(value)))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Item, E> {
        Ok(Item::Value(Value::from(value)))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Item, E> {
        Ok(Item::Value(Value::from(value)))
    }

    fn visit_str<E>(self, text: &str) -> Result<Item, E> {
        Ok(Item::Value(Value::String(text.to_owned())))
    }

    fn visit_string<E>(self, digits: String) -> Result<Item, E> {
        Ok(Item::Digits(digits))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Item, A::Error> {
        let mut array = Vec::new();
        while let Some(item) = items.next_element::<Item>()? {
            array.push(item.into_value());
        }
        Ok(Item::Value(Value::Array(array)))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut members: A) -> Result<Item, A::Error> {
        let mut object = Map::new();
        while let Some(name) = members.next_key::<String>()? {
            match members.next_value::<Item>()? {
                Item::Digits(digits) => {
                    let number = digits.parse().map_err(A::Error::custom)?;
                    return Ok(Item::Value(Value::Number(number)));
                }
                Item::Value(value) => object.insert(name, value),
            };
        }
        Ok(Item::Value(Value::Object(object)))
    }
}

#[cfg(test)]
mod tests {
    use super::read;
    use serde_json::Value;

    const NAME: &str = "$serde_json::private::Number";

    #[test]
    fn a_member_named_as_the_number_marker_is_a_member() {
        for member in [r#""5""#, "5", "null", r#""\u0035""#, r#"{"a":5}"#] {
            let text = format!(r#"{{"{NAME}":{member}}}"#);
            let value = read(text.as_bytes()).expect("the text is JSON");
            assert!(
                value.get(NAME).is_some(),
                "{text} must read as an object holding that member, not {value:?}"
            );
        }
    }

    #[test]
    fn a_number_keeps_its_digits() {
        for digits in [
            "0",
            "-7",
            "1.50",
            "340282366920938463463374607431768211456",
            "1e+400",
        ] {
            let text = format!("[{digits}]");
            let value = read(text.as_bytes()).expect("the text is JSON");
            assert!(
                matches!(&value[0], Value::Number(number) if number.to_string() == digits),
                "{text} must hold the number as it was written, not {value:?}"
            );
        }
    }
}
