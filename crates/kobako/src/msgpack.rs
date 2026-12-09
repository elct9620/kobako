//! The bundled MessagePack schema's overlay on the byte-level surface.
//!
//! Every payload position this crate exposes is bytes; this module adds
//! the one schema kobako ships a spelling for, and nothing beneath it
//! knows the module exists. Each member is a thin wrapper over the
//! byte-level entry it flavours — `Execution::value` over `payload`,
//! `Yielder::call_values` over `call_payload`, `resolve_as` over `resolve`,
//! `into_receiver` over `Receiver` — so a member that could not be
//! written that way would be marking a gap in that surface rather than a
//! convenience on top of it.
//!
//! That is also the shape a schema kobako does not ship takes: written
//! outside this crate as extension traits over the same entries, needing
//! nothing here to change. The module is one file per position for the
//! same reason the guest tiers carry one namespace per schema — turning
//! the `msgpack` feature off removes this module whole.

//!
//! `Value` is this overlay's own object model: the codec beneath reads and
//! writes the schema's bytes, and each endpoint builds its own objects
//! from them, as the guest builds mruby's.

mod arguments;
mod execution;
mod handles;
mod payload;
mod process;
mod receiver;
mod value;
mod yielder;

pub use arguments::Arguments;
pub use payload::RunArg;
pub use receiver::{IntoReceiver, ValueReceiver};
pub use value::Value;

use kobako_codec::msgpack::{Decode, Decoder, Error, MAX_PAYLOAD_VALUES};

/// The one `T` a guest payload holds, read within the value budget every
/// guest payload has and refusing any bytes after it.
fn from_payload<T: Decode>(bytes: &[u8]) -> Result<T, Error> {
    let mut decoder = Decoder::new(bytes).with_value_budget(Some(MAX_PAYLOAD_VALUES));
    let value = T::decode(&mut decoder)?;
    decoder.end()?;
    Ok(value)
}
