//! kobako-core — Guest ABI contract crate root.
//!
//! Language-agnostic building blocks for a kobako Guest Binary: the
//! `Guest` trait + `export_guest!` macro turn the operations a downcall
//! carries into a compiler-checked contract, and `abi` / `preamble`
//! / `proxy` carry the guest-bound machinery behind it.
//! The messages themselves — the envelopes and the ABI's own values —
//! live in `kobako-transport`, this crate's only runtime dependency and the tier
//! every kobako assembly shares. No payload codec enters here: routing a
//! message never reads one, which is what lets a guest speaking its own
//! schema build on this crate unchanged. mruby never enters either; the
//! assembled mruby guest and any third-party guest build on it alike.

pub mod abi;
mod guest;
// The guest crates of this repository keep their per-instance statics in
// it; no guest outside them is promised it.
#[doc(hidden)]
pub mod instance_cell;
mod panic;
mod preamble;
pub mod proxy;

// The names a guest writes: the contract it implements and the messages
// its entries take and answer with, the call it makes, and what comes
// back when the exchange does not complete.
pub use guest::Guest;
pub use kobako_transport::envelope::{
    CompileReply, Flag, OkMessage, Outcome, Preamble, Run, Unsupported, YieldReply,
};
pub use panic::sandbox_panic;

// `export_guest!` spells its export names through this, in the shell that
// expands it, which need not depend on `kobako-transport` itself.
#[doc(hidden)]
pub use kobako_transport::abi_name as __abi_name;

// The `component-type` section `export_guest!` places in the shell, naming
// the `kobako:abi` world for a WASI 0.2 link.
#[doc(hidden)]
pub const __COMPONENT_TYPE: [u8; include_bytes!(concat!(env!("OUT_DIR"), "/component_type.bin"))
    .len()] = *include_bytes!(concat!(env!("OUT_DIR"), "/component_type.bin"));
pub use proxy::{dispatch, enter_span, exit_span, DispatchError, ReplyValue};
