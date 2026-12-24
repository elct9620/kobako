# Isolation

The Isolation Context owns the Engine, the Wasm Driver that drives it, and the Ambient authority a Profile grants. This document records where the Wasm Driver sits, what it may decide, and when that placement should be reconsidered. The whole map is in [`architecture.md`](../architecture.md).

| Document | Holds |
|---|---|
| this one | the Wasm Driver's role, its replacement layer, the Engines, standard bridging |
| [`architecture.md`](../architecture.md) | the parts, the seams, capability negotiation |
| [`filesystem/README.md`](../filesystem/README.md) | the VFS beneath the Wasm Driver |
| [`filesystem/preview2.md`](../filesystem/preview2.md) | how the Wasm Driver answers WASI 0.2, and where it decides otherwise than Linux |
| [`guides/customization.md`](../guides/customization.md) | bringing another Engine |

## Name Map

An Engine and the Wasm Driver are two concepts: one runs wasm, the other drives it. Each concept has its own name in code, and the two differ. `Runtime` the trait and `kobako-runtime` the crate are also two things.

| Name | Means | In code |
|---|---|---|
| Engine | the wasm runtime itself | wasmtime |
| Wasm Driver | the layer that drives an Engine | `kobako_wasmtime::Driver` |
| `Runtime` | the trait each Wasm Driver implements | `kobako_runtime::Runtime` |
| `kobako-runtime` | the crate that decides every answer | the `kobako-runtime` crate |
| Filesystem | what answers for entries beneath a Mount | Tmpfs, Bind, Overlay |

The wasmtime type is `Driver` with no prefix, because its crate path already names the Engine. A Filesystem is never called a driver, so the word stays with the Wasm Driver.

## Abstraction Map

kobako's layers line up with gVisor's and Linux's. The table is an analogy only; the names above stay the formal ones.

| Role | kobako | gVisor | Linux |
|---|---|---|---|
| program | Guest Binary | application | process |
| libc | wasi-libc | libc | glibc |
| boundary | WASI 0.2, kobako ABI | syscall ABI | syscall ABI |
| decides answers | `kobako-runtime` | Sentry | kernel VFS |
| encodes | Wasm Driver | syscall table | syscall entry |
| executes | Engine | Platform | CPU |

The rows run in the order one system call passes through them. The boundary row is where the guest ends and the host begins.

## Driver Role

`kobako-runtime` decides the answers, and the Wasm Driver encodes them. A judgment belongs to the Wasm Driver in two cases. One is a step only its ABI has, such as preview2's `start-*` and `finish-*`. The other is a check a syscall entry makes itself, such as which descriptor a call takes. Every other judgment belongs to `kobako-runtime`. Reading a clock, the environment, or random bytes reads the sources `wasmtime-wasi` holds, the frozen ones wired in by the Wasm Driver. A clock's `subscribe-duration` is kobako's, since its pollable waits beside a socket's.

```
+- Wasm Driver: encode ----------------+
|   decode arguments                   |
|   error codes                        |
|   resource table                     |
|   preopens                           |
|   syscall-entry checks, Cred         |
|   frozen ambient sources             |
+------------------+-------------------+
                   | asks
                   v
+- kobako-runtime: decide -------------+
|   Open File                          |
|   VFS, Policy hook                   |
|   Filesystems                        |
+--------------------------------------+
```

Errors follow the same split. `kobako-runtime` names each failure in POSIX terms through `Errno::posix_name`, and the Wasm Driver turns that name into a WASI error code. Where WASI 0.2 decides an answer otherwise than Linux is in [`filesystem/preview2.md`](../filesystem/preview2.md).

## Kernel Assembly

The kernel is the whole the Wasm Driver assembles from `kobako-runtime`'s subsystems. Besides encoding, the Wasm Driver chooses which security modules to stack, as Linux picks its LSMs with `lsm=` at boot.

| Linux | kobako | Does |
|---|---|---|
| Kconfig, boot `lsm=` | Wasm Driver and its `Config` | assembles |
| syscall entry | Wasm Driver | encodes |
| task's `cred`, `files_struct` | Wasm Driver's Cred, resource table | holds per caller |
| `fs/`, `security/` | `kobako-runtime` | decides answers |
| CPU | Engine | executes |

Modules arrive through `kobako_wasmtime::Config::security`. Each is asked after kobako's own rules and before any Mount's Policy. Assembly only picks subsystems and decides no single call's answer, so the Driver Role test still holds.

## Replacement Layers

The WASI ecosystem has eight layers where a filesystem can be replaced. The upper four run inside the guest's trust domain, so none of them can hold a security boundary.

```
+- guest trust domain ----------------+
|   L1  libc           wasi-libc      |
|   L2  in-guest VFS   wasi-vfs       |
|   L3  transform      wasm-tools     |
|   L4  composition    WASI-Virt      |
+-------------------------------------+

====  L5  core-module imports  ====
====  L6  WIT interfaces       ====  <-- kobako

+- host trust domain -----------------+
|   L7  backend trait  virtual_fs     |
|   L8  WASI library   wasi-common    |
+-------------------------------------+
```

kobako replaces the filesystem interfaces at L6, answering each WIT import a component makes. A core module reaches L6 through the preview1 adapter the Wasm Driver wraps it in.

| Layer | For kobako |
|---|---|
| L1-L4 | can only add on top |
| L5 | what the preview1 adapter encodes onto L6 |
| L6 | the current place |
| L7 | path interface tied to one Engine |
| L8 | its underlying crate is frozen |

L7 has no hook in wasmtime. `wasmtime-wasi` 50's `WasiFilesystemCtx` holds only host directory preopens confined by `cap-primitives`, with no backend trait. `wasi-common` was removed in wasmtime 47.

## Native Delegation

The same test applies beyond the filesystem. kobako answers only what native WASI cannot give and kobako's guarantees need.

| Concern | Answered by | Reason |
|---|---|---|
| reading a clock, environment, random | `wasmtime-wasi`'s sources | the Wasm Driver wires in the frozen sources |
| a clock's `subscribe-duration` | `kobako-runtime` | its pollable waits beside a socket's |
| Preamble, standard output and standard error | `kobako-runtime` | kobako's own concepts |
| kobako ABI host side | `kobako-runtime` | no Engine supports it |
| memory budget accounting | `kobako-runtime` | the growth hook stays in the Wasm Driver |
| networking | `kobako-runtime` | a new kind of Grant |

Preview1 has `sock_accept`, `sock_recv`, `sock_send`, and `sock_shutdown`, but no connect. Networking is therefore WASI 0.2's `wasi:sockets`, `wasi:http`, and `wasi:io`, which a guest imports itself.

## Standard Bridging

Every WASI version asks the same `kobako-runtime` for answers. An older version adapts to a newer one, never the reverse, so the Wasm Driver answers WASI 0.2 alone. A newer WASI adds an encoding and rewrites nothing beneath it.

```
+------------------+  +------------------+
| core module (a)  |  | component        |
+--------+---------+  +--------+---------+
         | wasi:*              | wasi:*
         v                     v
+----------------------------------------+
| resource table (b)                     |
+-------------------+--------------------+
                    | asks
                    v
+----------------------------------------+
| kobako-runtime (c)                     |
+----------------------------------------+
```

- (a) Built for preview1 and wrapped in the preview1 adapter at load, which numbers its own descriptors over WASI 0.2 handles inside the guest.
- (b) The WASI 0.2 table: files, sockets, http, and io, everything WASI 0.2 hands out.
- (c) The Open File, the VFS, and `OpenFiles`.

A handle in wasmtime's `ResourceTable` holding a file counts against `OpenFiles` until dropped, as `RLIMIT_NOFILE` counts a descriptor. A listing, a header list, and an HTTP request with its response and bodies each count too, since the host holds their content. The descriptors open before the guest runs count as files. Every handle refers to the Open File `kobako-runtime` holds. Precedents take this shape:

| Precedent | Shape |
|---|---|
| wasmtime's preview1 adapter | preview1 built on WASI 0.2, inside the guest |
| Linux compat syscalls | a second table, one kernel |
| io_uring | the syscalls' VFS entry points (`io_uring/fs.c`) |

## Trigger Conditions

kobako stays at L6 until one of these holds; then the layer or the bridging is reconsidered.

| Condition | Action |
|---|---|
| `wasmtime-wasi` opens a filesystem backend | weigh moving onto it |

kobako's Guest Binary is a WASI 0.2 component, and a core module is wrapped into one, so the Wasm Driver links WASI 0.2 alone.
