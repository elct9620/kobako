//! kobako-quickjs — a Guest Binary whose scripts are JavaScript.
//!
//! The Ruby gem drives any artifact that speaks the kobako ABI, so this
//! crate replaces the whole guest: each downcall boots a QuickJS context
//! and answers in the same MessagePack the bundled mruby guest uses.
//!
//! | Module | Holds |
//! |---|---|
//! | `engine` | an invocation: boot from the Preamble, run, answer |
//! | `service` | a Call to a bound Service, and the host's yield into its block |
//! | `convert` | JavaScript values to and from the wire's |
//! | `host` | `console` and `fs`, over WASI 0.2 |
//! | `prelude.js` | the JavaScript half: proxies, error classes, `console`, `fs` |

mod convert;
mod engine;
mod host;
mod service;

use kobako_core::{OkMessage, Outcome, Preamble, Run, YieldReply};

/// The guest behind `kobako_quickjs.wasm`. `compile` keeps its default,
/// so the host keeps sending each snippet's source.
struct JsGuest;

impl kobako_core::Guest for JsGuest {
    fn eval(preamble: Preamble, source: &[u8]) -> Outcome<OkMessage> {
        engine::eval(preamble, source)
    }

    fn run(preamble: Preamble, run: Run<'_>) -> Outcome<OkMessage> {
        engine::run(preamble, run)
    }

    fn yield_to_block(frame: u32, args: &[u8]) -> YieldReply<OkMessage> {
        service::yield_to_block(frame, args)
    }
}

kobako_core::export_guest!(JsGuest);
