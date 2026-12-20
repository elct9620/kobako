//! kobako-baker — bakes the canonical boot state into a linked kobako
//! Guest Binary.
//!
//! `bake` runs wasmtime-wizer over the component, executing its
//! `wizer-initialize` export (the `MrbGuest::bake_boot` body) against a
//! deterministic linker: the kobako ABI's `upcall` and `preamble` trap
//! (boot must never dispatch or read an Invocation's setup), and any other
//! import boot calls traps too, as boot reaches no WASI import. Identical
//! inputs therefore produce identical baked bytes; kobako's Guest Binary
//! build re-bakes and compares to gate reproducibility.

use kobako_transport::abi::{HOST_INTERFACE, PREAMBLE, UPCALL};
use wasmtime::component::{Component, Linker};
use wasmtime::{Result, Store};

/// Run the Guest Binary's `wizer-initialize` export and snapshot the
/// resulting instance state into a new component, returned as bytes. A
/// Guest Binary is a WASI 0.2 component, so wizer refuses a core module.
pub fn bake(wasm: &[u8]) -> Result<Vec<u8>> {
    // The Guest Binary's mruby unwind is wasi-sdk setjmp/longjmp, which
    // compiles to the Wasm exception-handling proposal — opt the bake
    // engine in explicitly.
    let mut config = wasmtime::Config::new();
    config.wasm_exceptions(true);
    let engine = wasmtime::Engine::new(&config)?;
    let mut store = Store::new(&engine, ());
    let mut wizer = wasmtime_wizer::Wizer::new();
    wizer.init_func("wizer-initialize");
    let (baked, _) = pollster::block_on(wizer.run_component(
        &mut store,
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_core_module_is_refused() {
        let module = b"\0asm\x01\0\0\0";

        let refused = super::bake(module).expect_err("a core module must not bake");
        assert!(
            format!("{refused:#}").contains("component"),
            "kobako_baker::bake of a core module must refuse it as no WASI 0.2 component, not {refused:#}"
        );
    }
}
