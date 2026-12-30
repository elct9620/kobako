# Isolation

The Wasm Driver runs a guest on a WebAssembly engine. kobako brings one for wasmtime, and you can replace it.

Read this before you change how a run starts, stops, or meets WASI. To write your own, begin with [Customization](../guides/customization.md#bring-an-engine).

## The Problem

An engine executes WebAssembly and keeps a guest's memory apart. Three things are left:

1. A guest asks WASI for files, a network, and the time, and someone must decide what it may have.
2. A guest can loop for ever or fill memory, and one run must leave nothing for the next.
3. A script should see the same answers whichever engine runs it.

So the engine is a part you can change, and `kobako-runtime` decides every answer without knowing which one is there. The Wasm Driver joins the two, and does as little as it can.

## Names

These are easy to mix up:

| Name | Is | In Linux terms |
|---|---|---|
| engine | what executes WebAssembly, such as wasmtime | the CPU |
| Wasm Driver | what drives one engine, such as `kobako-wasmtime` | the syscall entry |
| `Runtime` | the trait every Wasm Driver implements | |
| `kobako-runtime` | the crate that decides the answers | the kernel |

`kobako-runtime` implements no `Runtime`. A filesystem is never called a driver.

## The Whole Path

Only the two parts on the right change with the engine:

```
┌──────────┐ invoke  ┌─────────────┐  drives  ┌────────┐
│ Frontend │────────▶│ Wasm Driver │─────────▶│ engine │
└──────────┘         │             │◀─────────│ guest  │
                     └──────┬──────┘   WASI   └────────┘
                            │ asks
                            ▼
                     ┌────────────────┐
                     │ kobako-runtime │
                     └────────────────┘
```

A Frontend knows only the `Runtime` trait, and `kobako-runtime` names no engine type.

## One Run

Every Wasm Driver goes through these steps, each in its engine's own way:

1. **Refuse early.** If the guest cannot read a critical flag set for it, answer before it starts.
2. **Prepare.** Make a fresh instance that holds only this run's memory budget, mounts, and network.
3. **Start the clock.** Count the timeout before the guest starts, so a slow start uses its own time.
4. **Answer.** At each WASI call, read the arguments, ask `kobako-runtime`, and translate the answer.
5. **Settle.** Name how the run ended: a result, an exit, or a trap and its cause. Output and usage survive each of them.
6. **Drop the instance.** Nothing of the guest is left.

## Driver Duties

The engine supplies the means, and `kobako-runtime` keeps the count or makes the decision:

| The Driver must | With |
|---|---|
| let `kobako-runtime` call into the guest | `endpoint::GuestInstance` |
| run the guest under its time limits | `sched::run_task` |
| stop a guest that never makes a call | a check of its engine's own |
| charge each growth of memory | `memcg::MemoryBudget` |
| say which profile it provides | `Runtime::profile` |
| say whether it offers mounts and a network | `Runtime::supports` |

A Driver that offers no mounts or network says so, and a Frontend then refuses to register them. Compiling snippets ahead is optional too.

## Who Decides

When you add a check, this tells you where it goes:

| The check | Goes in |
|---|---|
| exists only in one WASI version, as `start-*` and `finish-*` do | the Wasm Driver |
| is one Linux makes at syscall entry, as whether a descriptor is a file | the Wasm Driver |
| is anything else | `kobako-runtime` |

Errors follow the same line. `kobako-runtime` gives a POSIX name, and the Driver turns it into the code its WASI version has.

## Rules

1. Never decide in a Driver what a script may do. Another engine would answer otherwise.
2. Never let an engine's type into `kobako-runtime` or a Frontend. The engine could no longer be changed.
3. Never keep anything of a guest after its run. The next script could read it.
4. Never let a real clock or randomness reach a hermetic guest. Two runs would differ, and a script could measure the host.
5. Check whether to stop each time a call returns to the guest. Otherwise a run past its limit goes on.
6. Match every `Profile` by name, with no `_` arm. A new profile must stop the build until each Driver handles it.

## Replacement Layers

The WASI world offers eight places to put a filesystem of your own:

```
┌─ inside the guest ──────────────────┐
│   L1  libc           wasi-libc      │
│   L2  in-guest VFS   wasi-vfs       │
│   L3  transform      wasm-tools     │
│   L4  composition    WASI-Virt      │
└─────────────────────────────────────┘

════  L5  core module imports  ════
════  L6  WIT interfaces       ════  ◀── kobako

┌─ on the host ───────────────────────┐
│   L7  backend trait  virtual_fs     │
│   L8  WASI library   wasi-common    │
└─────────────────────────────────────┘
```

| Layer | For kobako |
|---|---|
| L1 to L4 | a hostile guest can change them, so they protect nothing |
| L5, L6 | the WASI standard itself, the same for every engine |
| L7, L8 | belong to one engine or library, so changing it means starting over |

So kobako answers at the standard's own line, and takes L6 as the newer of the two.

## The Default

`kobako-wasmtime` is the Wasm Driver you get without choosing one. These are its own choices, and yours may differ:

| It | Because |
|---|---|
| answers WASI 0.2 alone | wasmtime's preview1 adapter wraps an older guest as it loads |
| shares a compiled guest, in memory and on disk | compiling costs far more than a run |
| reads clocks and randomness through `wasmtime-wasi` | it takes the frozen sources a hermetic profile needs |
| answers files and network itself | `wasmtime-wasi` offers only host directories, with no policy for each path |

If `wasmtime-wasi` ever takes a filesystem from outside, only this Driver would have a reason to use it.

## References

When the code does not settle a question, look here:

| Question | Look at |
|---|---|
| how to split deciding from translating | gVisor's Sentry and platforms; Linux syscall entry |
| what a WASI call must answer | the WIT first, then `wasmtime-wasi` as an example |
| how an old interface uses a new one | Linux compat syscalls; wasmtime's preview1 adapter |
| how security modules are chosen | Linux's `lsm=` |

## Code Map

What every Driver shares is in `crates/kobako-runtime/src/`, and the default Driver in `crates/kobako-wasmtime/src/`:

| To change | Start at |
|---|---|
| what a Driver must implement | `kobako-runtime`: `runtime.rs`, `endpoint.rs` |
| time limits, memory accounting | `kobako-runtime`: `sched.rs`, `memcg.rs` |
| how the default runs a guest | `kobako-wasmtime`: `driver.rs`, `invocation.rs` |
| how it compiles and caches | `kobako-wasmtime`: `cache.rs`, `instance_pre.rs` |
| how it answers a WASI call | `kobako-wasmtime`: `preview2/` |
| how it freezes the clock | `kobako-wasmtime`: `ambient.rs` |
