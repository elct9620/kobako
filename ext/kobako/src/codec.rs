//! What the Ruby frontend's MessagePack Codec asks before it builds a guest
//! payload. The msgpack gem builds the values; `kobako-codec` reads the bytes
//! by the rules every frontend shares, and what Ruby's own Hash costs beyond
//! them is counted here.

mod map_key;

use std::cell::Cell;
use std::collections::HashMap;

use magnus::value::Lazy;
use magnus::{Error as MagnusError, ExceptionClass, RModule, RString, Ruby, function, prelude::*};

use kobako_codec::msgpack::{Decoder, Error, MAX_PAYLOAD_VALUES, MapAccess, SeqAccess, Visitor};
use map_key::{KeyHasher, KeyPart};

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
    let read = crate::with_bytes(payload, |bytes| charge(bytes, MAX_PAYLOAD_VALUES));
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

/// Read the value `bytes` holds, refusing one that costs Ruby more than
/// `budget` values to build.
fn charge(bytes: &[u8], budget: usize) -> Result<(), Error> {
    let meter = Meter {
        left: &Cell::new(budget),
        key_hasher: &KeyHasher::default(),
        in_key: false,
    };
    Decoder::new(bytes).read(meter).map(drop)
}

/// How many bytes of text in a key that holds others cost as much as one
/// value, so hashing them again spends `MAX_PAYLOAD_VALUES` over 16 MiB, the
/// bytes of one message at its largest.
const KEY_BYTES_PER_VALUE: usize = 64;

/// Builds nothing, and spends a budget by what each value costs Ruby to build.
/// Every value costs one. A map key costs what it holds once more, as a Hash
/// hashes it, and whole again for each key before it that Ruby hashes alike,
/// as a Hash compares them.
#[derive(Clone, Copy)]
struct Meter<'m> {
    left: &'m Cell<usize>,
    key_hasher: &'m KeyHasher,
    /// The value being read is a map key, or inside one.
    in_key: bool,
}

/// What a value read comes to, for the key it may be part of.
struct Reading {
    /// What it hashes as, zero outside a key, which nothing compares.
    hash: u64,
    /// How many values it is, itself included.
    values: usize,
    /// How many bytes of text it holds.
    bytes: usize,
}

impl Reading {
    fn add(&mut self, other: &Self) {
        self.values += other.values;
        self.bytes += other.bytes;
    }
}

impl Meter<'_> {
    fn spend(self, values: usize) -> Result<(), Error> {
        let left = self.left.get().checked_sub(values).ok_or(Error::Malformed(
            "payload holds more values than its budget",
        ))?;
        self.left.set(left);
        Ok(())
    }

    fn hash(self, part: &KeyPart<'_>) -> u64 {
        if self.in_key {
            self.key_hasher.hash(part)
        } else {
            0
        }
    }

    /// One value holding no other, and `bytes` of text.
    fn read(self, part: &KeyPart<'_>, bytes: usize) -> Result<Reading, Error> {
        self.spend(1)?;
        Ok(Reading {
            hash: self.hash(part),
            values: 1,
            bytes,
        })
    }

    /// Charge `key` for being hashed, and for being compared with each before
    /// it in its map that Ruby hashes alike, counted in `keys_alike`.
    fn spend_key(self, key: &Reading, keys_alike: &mut HashMap<u64, usize>) -> Result<(), Error> {
        let holds_others = key.values > 1;
        // Few keys that hold no other hash alike, unless they are NaNs.
        if !holds_others && key.hash != self.key_hasher.hash(&KeyPart::Nan) {
            return Ok(());
        }
        // A key holding no other is hashed once, as its bytes were read once.
        let key_bytes = if holds_others { key.bytes } else { 0 };
        let cost = key.values + key_bytes / KEY_BYTES_PER_VALUE;
        let alike = keys_alike.entry(key.hash).or_default();
        self.spend((cost - 1).saturating_add(cost.saturating_mul(*alike)))?;
        *alike += 1;
        Ok(())
    }
}

impl Visitor for Meter<'_> {
    type Value = Reading;

    fn visit_unit(self) -> Result<Reading, Error> {
        self.read(&KeyPart::NIL, 0)
    }
    fn visit_bool(self, value: bool) -> Result<Reading, Error> {
        let part = if value { KeyPart::TRUE } else { KeyPart::FALSE };
        self.read(&part, 0)
    }
    fn visit_i64(self, value: i64) -> Result<Reading, Error> {
        self.read(&KeyPart::from(value), 0)
    }
    fn visit_u64(self, value: u64) -> Result<Reading, Error> {
        self.read(&KeyPart::BigInteger(value), 0)
    }
    fn visit_f64(self, value: f64) -> Result<Reading, Error> {
        self.read(&KeyPart::from(value), 0)
    }
    fn visit_str(self, text: &str) -> Result<Reading, Error> {
        self.read(&KeyPart::Str(text), text.len())
    }
    fn visit_bytes(self, bytes: &[u8]) -> Result<Reading, Error> {
        self.read(&KeyPart::Bytes(bytes), bytes.len())
    }
    fn visit_sym(self, name: &str) -> Result<Reading, Error> {
        self.read(&KeyPart::Symbol(name), name.len())
    }
    fn visit_handle(self, id: u32) -> Result<Reading, Error> {
        self.read(&KeyPart::Handle(id), 0)
    }
    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<Reading, Error> {
        let mut whole = self.read(&KeyPart::EMPTY_SEQ, 0)?;
        while let Some(element) = seq.next_element_seed(self)? {
            whole.add(&element);
            whole.hash = self.hash(&KeyPart::Element(whole.hash, element.hash));
        }
        Ok(whole)
    }
    fn visit_map<A: MapAccess>(self, mut map: A) -> Result<Reading, Error> {
        let mut whole = self.read(&KeyPart::Map(0, 0), 0)?;
        let mut keys_alike = HashMap::new();
        let (mut entries, mut pairs) = (0, 0);
        let key_meter = Self {
            in_key: true,
            ..self
        };
        while let Some(key) = map.next_key_seed(key_meter)? {
            self.spend_key(&key, &mut keys_alike)?;
            let value = map.next_value_seed(self)?;
            whole.add(&key);
            whole.add(&value);
            entries += 1;
            pairs ^= self.hash(&KeyPart::Entry(key.hash, value.hash));
        }
        whole.hash = self.hash(&KeyPart::Map(entries, pairs));
        Ok(whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAN64: [u8; 9] = [0xcb, 0x7f, 0xf8, 0, 0, 0, 0, 0, 0];
    const NAN32: [u8; 5] = [0xca, 0x7f, 0xc0, 0, 0];

    #[track_caller]
    fn assert_costs(payload: &[u8], cost: usize, promise: &str) {
        assert_eq!(
            [cost, cost - 1].map(|budget| charge(payload, budget).is_err()),
            [false, true],
            "{promise}: {payload:02x?} must cost {cost} values"
        );
    }

    /// `{first => 0, second => 0}`.
    fn map_of_two(first: &[u8], second: &[u8]) -> Vec<u8> {
        [&[0x82], first, &[0], second, &[0]].concat()
    }

    fn f64_of(bits: u64) -> Vec<u8> {
        [&[0xcb][..], &bits.to_be_bytes()].concat()
    }

    #[test]
    fn each_nan_key_costs_one_value_for_each_nan_key_before_it() {
        // {NaN => 0, NaN => 0, NaN => 0}: seven values, and the keys after
        // the first cost 1 and 2 more.
        let map = [&[0x83][..], &NAN64, &[0], &NAN32, &[0], &NAN64, &[0]].concat();
        assert_costs(&map, 10, "a NaN key pays for each NaN key before it");
    }

    #[test]
    fn a_key_holding_a_nan_inside_costs_as_a_nan_key() {
        // {[1, NaN] => 0, [1, NaN] => 0}: nine values, four more for hashing
        // what the keys hold, and three for comparing the second key whole.
        let key = [&[0x92, 0x01][..], &NAN64].concat();
        assert_costs(
            &map_of_two(&key, &key),
            16,
            "a key holding a NaN pays whole for each before it",
        );
    }

    #[test]
    fn a_key_costs_as_much_again_for_each_ruby_hashes_alike() {
        // Two keys of two values each: seven values, two for hashing what
        // the keys hold, and two for comparing the second whole.
        let array = |element: &[u8]| [&[0x91], element].concat();
        let alike = [
            (vec![0xc0], f64_of(4)),
            (vec![0xc3], f64_of(20)),
            (vec![0xc2], f64_of(0)),
            (vec![0xc2], f64_of(1 << 63)),
            (vec![0x01], f64_of(3)),
        ];
        for (value, float) in alike {
            assert_costs(
                &map_of_two(&array(&value), &array(&float)),
                11,
                "an array key pays for one holding the Float Ruby hashes as its element",
            );
        }
    }

    #[test]
    fn map_keys_whose_pairs_hash_alike_cost_as_one_another() {
        // {false => n, 0.0 => n} hashes alike whatever n is, as the two pairs
        // cancel out. Two keys of five values each: thirteen values, eight for
        // hashing what the keys hold, and five for comparing the second whole.
        let key = |n: u8| [&[0x82, 0xc2, n][..], &f64_of(0), &[n]].concat();
        assert_costs(
            &map_of_two(&key(1), &key(2)),
            26,
            "a map key pays for one whose pairs cancel out as its own do",
        );
    }

    #[test]
    fn keys_ruby_hashes_apart_cost_nothing_for_one_another() {
        let pairs: [(&[u8], &[u8]); 4] = [
            (&[0x92, 1, 2], &[0x92, 2, 1]),
            (&[0x92, 1, 0xa1, b'x'], &[0x92, 1, 0xc4, 1, b'x']),
            (&[0x92, 0xc2, 1], &[0x92, 0xc3, 1]),
            (&[0x81, 1, 2], &[0x81, 2, 1]),
        ];
        for (first, second) in pairs {
            // Nine values, and two for hashing what each key holds.
            assert_costs(
                &map_of_two(first, second),
                13,
                "keys of different hashes pay for hashing alone",
            );
        }
    }

    #[test]
    fn a_key_costs_what_it_holds_again_at_each_map_it_is_nested_through() {
        let promise = "a key pays for what it holds at each map it is a key of";
        // {[1, 2] => 0}: five values and the two the key holds.
        assert_costs(&[0x81, 0x92, 0x01, 0x02, 0x00], 7, promise);
        // {{[1, 2] => 0} => 0}: seven values, the two the inner key holds,
        // and the four the outer one does.
        assert_costs(&[0x81, 0x81, 0x92, 0x01, 0x02, 0x00, 0x00], 13, promise);
    }

    #[test]
    fn a_key_costs_its_text_at_each_map_it_is_nested_through() {
        let promise = "a key holding others pays for each 64 bytes of its text";
        // [a str of 128 bytes], so two values more.
        let inner = [&[0x91, 0xd9, 128][..], &[b'x'; 128]].concat();
        // {inner => 0}: four values, and the one and the two the key costs.
        let once = [&[0x81][..], &inner, &[0]].concat();
        assert_costs(&once, 7, promise);
        // {{inner => 0} => 0}: six values, three for the inner key, and for
        // the outer one the three it holds and the two its text costs.
        let twice = [&[0x81][..], &once, &[0]].concat();
        assert_costs(&twice, 14, promise);
    }

    #[test]
    fn a_str_key_costs_one_value() {
        // {"ab" => [1, 2]}: five values.
        let map = [0x81, 0xa2, b'a', b'b', 0x92, 0x01, 0x02];
        assert_costs(&map, 5, "a key holding no other value costs as any value");
    }

    #[test]
    fn a_nan_as_a_value_or_in_another_map_costs_nothing_more() {
        // [{NaN => NaN}, {NaN => 0}]: seven values, each map holding one NaN key.
        let payload = [&[0x92, 0x81][..], &NAN64, &NAN64, &[0x81], &NAN64, &[0]].concat();
        assert_costs(&payload, 7, "a NaN pays only for NaN keys of its own map");
    }
}
