//! A Guest Binary as the component the Driver loads. A component is taken as
//! it is; a core module built for preview1 is wrapped in wasmtime's preview1
//! adapter, as Spin componentizes what it loads, so the host answers WASI 0.2
//! alone. Wrapping prunes the preview1 adapter to what the module calls, so the
//! wrapped binary imports only the WASI 0.2 functions it uses.

use wasi_preview1_component_adapter_provider::{
    WASI_SNAPSHOT_PREVIEW1_ADAPTER_NAME, WASI_SNAPSHOT_PREVIEW1_REACTOR_ADAPTER,
};
use wasmparser::Parser;
use wit_component::{ComponentEncoder, StringEncoding};
use wit_parser::Resolve;

use kobako_runtime::error::SetupError;
use kobako_transport::abi::{WIT, WORLD};

/// `binary` as a component. A core module is handed the `kobako:abi` world a
/// preview1 toolchain leaves out, so one built against another ABI version
/// does not wrap.
pub(crate) fn componentize(binary: Vec<u8>) -> Result<Vec<u8>, SetupError> {
    if !Parser::is_core_wasm(&binary) {
        return Ok(binary);
    }
    let mut module = binary;
    embed_world(&mut module)?;
    // The host enters a guest only through its downcall, as a reactor's
    // exports are entered, so a command's `_start` never runs.
    wrap(&module, WASI_SNAPSHOT_PREVIEW1_REACTOR_ADAPTER).map_err(|err| not_wrapped(&err))
}

/// `module` wrapped in the preview1 adapter it is handed, pruned to what it calls; a
/// refusal carries each of its causes.
pub(crate) fn wrap(module: &[u8], adapter: &[u8]) -> Result<Vec<u8>, String> {
    ComponentEncoder::default()
        .validate(true)
        .module(module)
        .and_then(|encoder| encoder.adapter(WASI_SNAPSHOT_PREVIEW1_ADAPTER_NAME, adapter))
        .and_then(|encoder| encoder.encode())
        .map_err(|err| format!("{err:#}"))
}

/// Append the `kobako:abi` world to `module`, as the `component-type` section
/// a WASI 0.2 toolchain places.
fn embed_world(module: &mut Vec<u8>) -> Result<(), SetupError> {
    let mut resolve = Resolve::default();
    let world = resolve
        .push_str("kobako-abi.wit", WIT)
        .and_then(|package| resolve.select_world(&[package], Some(WORLD)))
        .map_err(|err| not_wrapped(&err))?;
    // Legacy names, as the preview1 adapter and kobako's export names spell
    // an interface's functions.
    wit_component::embed_component_metadata(module, &resolve, world, StringEncoding::UTF8, false)
        .map_err(|err| not_wrapped(&err))
}

/// A Guest Binary that does not wrap is one only rebuilding fixes; the
/// message carries each cause, so it names what cannot be wrapped.
fn not_wrapped(err: &dyn std::fmt::Display) -> SetupError {
    SetupError::Dead(format!("failed to compile Sandbox runtime: {err:#}"))
}
