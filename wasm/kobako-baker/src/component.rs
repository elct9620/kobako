//! The bake of a Guest Binary built as a WASI 0.2 component: the same
//! deterministic boot as a core module's, through the component model.

use kobako_transport::abi::{HOST_INTERFACE, PREAMBLE, UPCALL};
use wasmtime::component::{Component, Linker};
use wasmtime::{Result, Store};

/// Run the component's `wizer-initialize` export and snapshot the
/// resulting instance state into a new component, returned as bytes.
pub(crate) fn bake(store: &mut Store<()>, wasm: &[u8]) -> Result<Vec<u8>> {
    let mut wizer = wasmtime_wizer::Wizer::new();
    wizer.init_func("wizer-initialize");
    let (baked, _) = pollster::block_on(wizer.run_component(
        store,
        wasm,
        async |store: &mut Store<()>, component: &Component| {
            let mut linker = deterministic_linker(store.engine())?;
            // Imports outside the deterministic set instantiate as traps:
            // declared-but-uncalled WASI surface stays inert, while a boot
            // that actually calls one aborts the bake.
            linker.define_unknown_imports_as_traps(component)?;
            linker.instantiate(store, component)
        },
    ))?;
    Ok(baked)
}

fn deterministic_linker(engine: &wasmtime::Engine) -> Result<Linker<()>> {
    let mut linker = Linker::new(engine);
    // Boot must never reach the Transport or read an Invocation's
    // Preamble: either during the bake is a build bug, surfaced as a trap
    // that aborts the bake.
    let mut host = linker.instance(HOST_INTERFACE)?;
    host.func_wrap(
        UPCALL,
        |_store, _request: (Vec<u8>,)| -> Result<(Vec<u8>,)> {
            wasmtime::bail!("upcall called during the canonical boot state bake")
        },
    )?;
    host.func_wrap(PREAMBLE, |_store, (): ()| -> Result<(Vec<u8>,)> {
        wasmtime::bail!("preamble called during the canonical boot state bake")
    })?;
    Ok(linker)
}
