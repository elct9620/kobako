//! kobako-baker — bakes the canonical boot state into a linked kobako
//! Guest Binary.
//!
//! `bake` runs wasmtime-wizer over the module, executing its
//! `wizer.initialize` export (the `MrbGuest::bake_boot` body) against a
//! deterministic linker: the WASI surface wasi-libc's reactor
//! `_initialize` touches is stubbed with constant results (mirroring
//! the host's ambient denial), the kobako ABI's `upcall` and `preamble`
//! trap (boot must never dispatch or read an Invocation's setup), and any
//! other import fails instantiation
//! loudly. Identical inputs therefore produce identical baked bytes;
//! kobako's Guest Binary build re-bakes and compares to gate reproducibility.

use kobako_transport::abi::{HOST_INTERFACE, PREAMBLE, UPCALL};
use wasmtime::Result;

mod component;

/// `Caller` against the bake's unit store data — the type every WASI
/// stub closure receives.
type Caller<'a> = wasmtime::Caller<'a, ()>;

/// Run the Guest Binary's bake entry and snapshot the resulting instance
/// state into a new binary of the same kind, returned as bytes: a core
/// module's `wizer.initialize` export, or a component's
/// `wizer-initialize`.
pub fn bake(wasm: &[u8]) -> Result<Vec<u8>> {
    // The Guest Binary's mruby unwind is wasi-sdk setjmp/longjmp, which
    // compiles to the Wasm exception-handling proposal — opt the bake
    // engine in explicitly.
    let mut config = wasmtime::Config::new();
    config.wasm_exceptions(true);
    let engine = wasmtime::Engine::new(&config)?;
    let mut store = wasmtime::Store::new(&engine, ());
    if wasmparser::Parser::is_component(wasm) {
        return component::bake(&mut store, wasm);
    }
    let mut wizer = wasmtime_wizer::Wizer::new();
    wizer.init_func("wizer.initialize");
    pollster::block_on(wizer.run(
        &mut store,
        wasm,
        |store: &mut wasmtime::Store<()>, module: &wasmtime::Module| {
            let instance = deterministic_linker(store.engine()).and_then(|mut linker| {
                // Imports outside the deterministic set instantiate as
                // traps: declared-but-uncalled WASI surface stays inert,
                // while a boot that actually calls one aborts the bake.
                linker.define_unknown_imports_as_traps(module)?;
                linker.instantiate(store, module)
            });
            async move { instance }
        },
    ))
}

fn deterministic_linker(engine: &wasmtime::Engine) -> Result<wasmtime::Linker<()>> {
    let mut linker = wasmtime::Linker::new(engine);
    add_deterministic_wasi_stubs(&mut linker)?;
    // Boot must never reach the Transport or read an Invocation's
    // Preamble: either during the bake is a build bug, surfaced as a trap
    // that aborts the bake.
    linker.func_wrap(
        HOST_INTERFACE,
        UPCALL,
        |_ptr: u32, _len: u32, _ret: u32| -> Result<()> {
            wasmtime::bail!("upcall called during the canonical boot state bake")
        },
    )?;
    linker.func_wrap(HOST_INTERFACE, PREAMBLE, |_ret: u32| -> Result<()> {
        wasmtime::bail!("preamble called during the canonical boot state bake")
    })?;
    Ok(linker)
}

/// The minimal WASI preview1 surface wasi-libc's reactor ctors reach
/// during boot, each answering a constant: no environment, no args, no
/// preopens, frozen clock, zeroed randomness, unwritable stdio. Any
/// import outside this set (and the dispatch stub) stays undefined, so
/// a boot that grows a new ambient dependency fails the bake instead
/// of absorbing nondeterminism.
fn add_deterministic_wasi_stubs(linker: &mut wasmtime::Linker<()>) -> Result<()> {
    const WASI: &str = "wasi_snapshot_preview1";
    const ERRNO_SUCCESS: i32 = 0;
    const ERRNO_BADF: i32 = 8;

    linker.func_wrap(
        WASI,
        "environ_sizes_get",
        |mut caller: Caller, count_ptr: u32, size_ptr: u32| -> i32 {
            write_u32(&mut caller, count_ptr, 0);
            write_u32(&mut caller, size_ptr, 0);
            ERRNO_SUCCESS
        },
    )?;
    linker.func_wrap(
        WASI,
        "environ_get",
        |_caller: Caller, _environ_ptr: u32, _buf_ptr: u32| -> i32 { ERRNO_SUCCESS },
    )?;
    linker.func_wrap(
        WASI,
        "args_sizes_get",
        |mut caller: Caller, count_ptr: u32, size_ptr: u32| -> i32 {
            write_u32(&mut caller, count_ptr, 0);
            write_u32(&mut caller, size_ptr, 0);
            ERRNO_SUCCESS
        },
    )?;
    linker.func_wrap(
        WASI,
        "args_get",
        |_caller: Caller, _argv_ptr: u32, _buf_ptr: u32| -> i32 { ERRNO_SUCCESS },
    )?;
    linker.func_wrap(
        WASI,
        "fd_prestat_get",
        |_caller: Caller, _fd: u32, _buf_ptr: u32| -> i32 { ERRNO_BADF },
    )?;
    linker.func_wrap(
        WASI,
        "clock_time_get",
        |mut caller: Caller, _id: u32, _precision: u64, time_ptr: u32| -> i32 {
            write_u64(&mut caller, time_ptr, 0);
            ERRNO_SUCCESS
        },
    )?;
    linker.func_wrap(
        WASI,
        "random_get",
        |mut caller: Caller, buf_ptr: u32, len: u32| -> i32 {
            let zeros = vec![0u8; len as usize];
            write_bytes(&mut caller, buf_ptr, &zeros);
            ERRNO_SUCCESS
        },
    )?;
    linker.func_wrap(
        WASI,
        "fd_write",
        |_caller: Caller, _fd: u32, _iovs_ptr: u32, _iovs_len: u32, _nwritten_ptr: u32| -> i32 {
            ERRNO_BADF
        },
    )?;
    linker.func_wrap::<_, ()>(WASI, "proc_exit", |_caller: Caller, code: i32| {
        panic!("proc_exit({code}) called during the canonical boot state bake");
    })?;
    Ok(())
}

fn write_u32(caller: &mut Caller, ptr: u32, value: u32) {
    write_bytes(caller, ptr, &value.to_le_bytes());
}

fn write_u64(caller: &mut Caller, ptr: u32, value: u64) {
    write_bytes(caller, ptr, &value.to_le_bytes());
}

fn write_bytes(caller: &mut Caller, ptr: u32, bytes: &[u8]) {
    let memory = caller
        .get_export("memory")
        .and_then(|e| e.into_memory())
        .expect("guest exports linear memory");
    memory
        .write(caller, ptr as usize, bytes)
        .expect("in-bounds WASI stub write");
}
