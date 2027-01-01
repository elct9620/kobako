//! kobako-mruby — the assembled mruby implementation of the kobako
//! Guest ABI.
//!
//! `MrbGuest` is the harness: a required `Codec` and one required
//! `init_gems` hook naming the shell-chosen `beni::Gem` set, an
//! `apply_flag` hook for the flags the shell recognises, plus provided `eval` / `run` /
//! `main` / `yield_to_block` / `compile` flows implementing the `kobako_core::Guest`
//! contract over mruby (canonical-boot-state acquisition per
//! invocation, flag, binding, and snippet replay, codec
//! conversion, block-yield re-entry, snippet compilation) and the build-time `bake_boot`
//! hook the wizer pre-initialization entry calls. The crate ships
//! exactly one built-in gem — the wire-tied `KobakoBridge` (Service
//! / Handle dispatch + block machinery) — which the boot path
//! installs itself; IO-style capabilities are separate gems (the
//! sibling `kobako-io` crate is the worked example).
//!
//! A shell implements `MrbGuest`, forwards `kobako_core::Guest` to it
//! (the orphan rule keeps that three-line impl in the shell), and
//! emits the wasm exports with `kobako_core::export_guest!`. Any
//! provided flow stays overridable by implementing it in the `Guest`
//! impl instead of forwarding.

mod call;
mod codec;
mod exception;
mod flows;
#[cfg(feature = "msgpack")]
mod msgpack;
mod reply_room;
mod runtime;

pub use call::{CallMessage, DispatchError, ReplyValue, Target, dispatch};
pub use codec::{Arguments, CodecError, PayloadCodec};
#[cfg(feature = "msgpack")]
pub use msgpack::MsgpackCodec;
pub use runtime::{InstallError, Kobako};

use beni::{Error, Mrb};
use kobako_transport::envelope::{
    CompileReply, Flag, OkMessage, Outcome, Preamble, Run, YieldReply,
};

/// The assembled mruby guest as a template: implement `init_gems`
/// and inherit the provided flows.
///
/// The flows install the built-in `KobakoBridge` before running the
/// hook, so `init_gems` names only the shell's additional gems —
/// returning `Ok(())` yields a bridge-only guest. Each provided
/// method matches one `kobako_core::Guest` entry; a shell forwards
/// them in its own `Guest` impl.
pub trait MrbGuest {
    /// The schema this guest reads and writes payloads with. Nothing
    /// below the flows names one, so a shell speaking its own wire picks
    /// its codec here and the transport is unchanged. `MsgpackCodec`
    /// is what the bundled Guest Binary chooses.
    type Codec: PayloadCodec;

    /// Install the shell-chosen gem set onto the freshly booted VM, once
    /// per boot and after `KobakoBridge`. An `Err` aborts the boot and
    /// reaches the host as a `Kobako::BootError` Panic.
    fn init_gems(mrb: &Mrb) -> Result<(), Error>;

    /// Apply one of the host's flags to this invocation's VM, before any
    /// binding or snippet. `Ok(false)` says the shell does not recognise
    /// it, which the flows skip when it is advisory and refuse as a
    /// `Kobako::UnsupportedFlagError` Panic when it is critical; an `Err`
    /// reaches the host as a `Kobako::BootError` Panic. The default
    /// recognises no flag.
    fn apply_flag(_mrb: &Mrb, _flag: &Flag) -> Result<bool, Error> {
        Ok(false)
    }

    /// The `eval` operation — runs one-shot user source and answers with
    /// its Outcome.
    fn eval(preamble: Preamble, source: &[u8]) -> Outcome<OkMessage>
    where
        Self: Sized,
    {
        flows::eval::<Self>(&preamble, source)
    }

    /// The `run` operation — calls the entrypoint the host's Run names
    /// and answers with its Outcome.
    fn run(preamble: Preamble, run: Run<'_>) -> Outcome<OkMessage>
    where
        Self: Sized,
    {
        flows::run::<Self>(&preamble, run)
    }

    /// The `yield` operation — host-initiated re-entry into the block of
    /// the open Call `frame` counts to.
    fn yield_to_block(frame: u32, args: &[u8]) -> YieldReply<OkMessage>
    where
        Self: Sized,
    {
        let reply = flows::yield_to_block::<Self>(frame, args);
        // The host writes next, the following yield's arguments or the Reply
        // its Service answers, and what this block let go of may hold the room.
        reply_room::reserve();
        reply
    }

    /// The `compile` operation — compiles the Preamble's source snippets
    /// under the flags a replay applies, without running them, and
    /// answers their bytecode.
    fn compile(preamble: Preamble) -> CompileReply
    where
        Self: Sized,
    {
        flows::compile::<Self>(&preamble)
    }

    /// The `main` operation — runs the guest as a process from the
    /// arguments WASI hands it, answering its exit status.
    fn main(preamble: Preamble) -> Outcome<OkMessage>
    where
        Self: Sized,
    {
        flows::main::<Self>(&preamble)
    }

    /// Bake the canonical boot state — the VM, the Kobako runtime, and the
    /// shell gem set — into the running instance, for the shell's
    /// build-time pre-initialization export. Panics on failure so a bake
    /// aborts instead of shipping a half-booted image.
    fn bake_boot()
    where
        Self: Sized,
    {
        flows::bake_boot::<Self>()
    }
}
