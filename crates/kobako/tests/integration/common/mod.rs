//! The real Guest Binary these integration tests drive. A clean checkout
//! has not built it yet, so a missing binary skips locally; CI always
//! builds it first, so a miss there is a broken pipeline and fails.

use std::path::Path;

use kobako::{Options, Sandbox};

pub mod host_schema;

#[path = "../../../../kobako-wasmtime/src/guest_binary.rs"]
mod guest_binary;

const WASM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/kobako.wasm");

/// A Sandbox over the bundled guest, or `None` when a local checkout has
/// not built it.
pub fn real_sandbox() -> Option<Sandbox> {
    real_sandbox_with(Options::default())
}

/// A host store the guest reaches through a path; `get` answers its fixed
/// value so a test can witness which object backed the path.
#[cfg(all(feature = "msgpack", feature = "wasmtime"))]
pub struct AnswersFixed(pub &'static str);

#[cfg(all(feature = "msgpack", feature = "wasmtime"))]
impl kobako::msgpack::ValueReceiver for AnswersFixed {
    fn call(
        &self,
        _method: &str,
        _args: &[kobako::msgpack::Value],
        _kwargs: &[(String, kobako::msgpack::Value)],
        _block: Option<&mut kobako::Yielder<'_>>,
        _handles: &kobako::Handles<'_>,
    ) -> Result<kobako::msgpack::Value, kobako::Fault> {
        Ok(kobako::msgpack::Value::Str(self.0.to_string()))
    }
}

/// `real_sandbox` under the caps `options` set.
pub fn real_sandbox_with(options: Options) -> Option<Sandbox> {
    if !guest_binary::built(Path::new(WASM).exists(), "data/kobako.wasm") {
        return None;
    }
    Some(Sandbox::new(WASM, options).expect("construct the Sandbox"))
}
