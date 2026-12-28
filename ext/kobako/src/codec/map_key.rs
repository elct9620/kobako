//! What a map key hashes as in Ruby, so keys a Hash finds alike and compares
//! whole are told from keys it does not.
//!
//! CRuby's Hash hashes `nil`, `true`, `false`, a Fixnum, and a Float by one
//! 64-bit number each, and a Hash by the exclusive or of its pairs. Any other
//! values that differ hash apart, by a seed the sender does not know.

use std::hash::{BuildHasher, RandomState};

/// A value, or a step of reading one that holds others, as it is hashed. An
/// element and an entry carry the hashes of the values they hold.
#[derive(Hash)]
pub(super) enum KeyPart<'b> {
    /// A value CRuby hashes by this number, which another may share.
    Index(u64),
    /// Any NaN, which equals no key, itself included.
    Nan,
    BigInteger(u64),
    Str(&'b str),
    Bytes(&'b [u8]),
    Symbol(&'b str),
    Handle(u32),
    /// An array's next element, after what the ones before it hashed as.
    Element(u64, u64),
    /// A map's key and value.
    Entry(u64, u64),
    /// A map of this many entries, by the exclusive or of what they hash as.
    Map(usize, u64),
}

impl KeyPart<'_> {
    pub(super) const NIL: Self = Self::Index(0x04);
    pub(super) const TRUE: Self = Self::Index(0x14);
    pub(super) const FALSE: Self = Self::Index(0x00);
    /// An array holding nothing yet.
    pub(super) const EMPTY_SEQ: Self = Self::Element(0, 0);
}

impl From<i64> for KeyPart<'_> {
    fn from(n: i64) -> Self {
        match n.checked_mul(2) {
            Some(twice) => Self::Index((twice | 1).cast_unsigned()),
            None => Self::BigInteger(n.cast_unsigned()),
        }
    }
}

impl From<f64> for KeyPart<'_> {
    fn from(f: f64) -> Self {
        if f.is_nan() {
            Self::Nan
        } else if f == 0.0 {
            Self::FALSE
        } else {
            Self::Index(f.to_bits())
        }
    }
}

/// Hashes the values a map key holds, seeded for one payload.
#[derive(Default)]
pub(super) struct KeyHasher(RandomState);

impl KeyHasher {
    pub(super) fn hash(&self, part: &KeyPart<'_>) -> u64 {
        self.0.hash_one(part)
    }
}
