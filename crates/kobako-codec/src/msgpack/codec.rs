//! MessagePack codec — Rust-side glue over the `rmp` crate.
//!
//! The kobako codec is plain MessagePack with
//! two ext type codes — 0x00 Symbol (variable-length ext carrying the
//! symbol name as UTF-8 bytes) and 0x01 Capability Handle (`fixext 4`,
//! big-endian u32). The Ruby host encodes through the
//! official `msgpack` gem; the Rust side encodes through `rmp` here.
//! Both pickers apply MessagePack's narrowest-encoding rule, which
//! keeps the two implementations byte-aligned without any cross-language
//! sharing.
//!
//! This module is a thin shim: the public surface — `Encoder`, `Decoder`
//! with its `Visitor`, `Error` — carries the whole wire byte form, and every
//! consumer (the host SDK's and the mruby guest's payload overlays, the
//! oracle binaries) reaches the bytes only through it, each building its
//! own objects; the byte-level work is delegated to `rmp::encode` /
//! `rmp::decode`. One file per responsibility — `error`, `encoder`,
//! `decoder` — each re-exported at this root, and again at `msgpack`, so
//! call sites name it `msgpack::Encoder` etc.

pub mod decoder;
pub mod encoder;
pub mod error;
#[cfg(test)]
mod value;

pub use decoder::{cautious, from_slice, Decode, Decoder, MapAccess, SeqAccess, Visitor};
pub use encoder::{to_vec, Encode, Encoder};
pub use error::Error;

use kobako_transport::envelope::MAX_HANDLE_ID;

/// MessagePack ext type code reserved for Symbol. Module-private
/// — mirrors the `EXT_SYMBOL`
/// constant on the Ruby Factory side.
const EXT_SYMBOL: i8 = 0x00;

/// MessagePack ext type code reserved for Capability Handle. Module-private — every
/// encoder/decoder that needs it lives inside this module.
const EXT_HANDLE: i8 = 0x01;

/// Maximum structural nesting depth a payload may reach. The decoder
/// refuses deeper bytes, and each writer refuses a deeper object before
/// writing it: `kobako-mruby`'s walk of mruby values and the SDK's value
/// tree share this one cap, so no walk drifts from the others. The cap keeps
/// a reference cycle or a pathologically deep payload from overflowing the
/// wasm stack and hard-trapping the guest; it sits far below that overflow
/// threshold and matches the limit the host's MessagePack library imposes,
/// so both sides reject the same boundary.
pub const MAX_NESTING_DEPTH: usize = 128;

/// The most values one guest payload may make the host build, whatever the
/// guest's memory cap: the Codec decodes outside that memory, so it bounds
/// the work by its own amount. Shared with the Ruby host's Codec, so both
/// hosts refuse the same payload.
pub const MAX_PAYLOAD_VALUES: usize = 262_144;
