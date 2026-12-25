# Preview2 Encoding

A Guest Binary built as a WASI 0.2 component imports `wasi:filesystem`, `wasi:cli`, `wasi:clocks`, and `wasi:random` itself. One built for preview1 imports them through the preview1 adapter the Wasm Driver wraps it in at load. The Wasm Driver answers each import onto `kobako-runtime`, so both reach the same VFS and every answer it decides. The layers are in [`README.md`](README.md).

```
+------------------+  wasi:*  +-------------+  asks  +-----+  asks  +------------+
| guest (WASI 0.2) |--------->| Wasm Driver |------->| VFS |------->| Filesystem |
+------------------+          | p2 hosts    |        +-----+        +------------+
                              +-------------+        decides
                                     ^
+------------------+  wasi:*         |
| guest (preview1) |-----------------+
| (a)              |
+------------------+
```

- (a) Wrapped in the preview1 adapter, which encodes each preview1 call as WASI 0.2 inside the guest.

## One Table

Each handle a guest holds indexes one table, so an open file counts once toward the open-file cap however many handles stand for it.

| Judgment | Why |
|---|---|
| A handle names a table entry | the Canonical ABI's resource rep |
| The root preopen is a view of the root the guest started with | it already counts toward the open files, as a standard stream's view does |
| A drop closes the file at its last reference | Linux's `fput` |
| An appending stream writes at the end as each write lands | Linux's `pwritev2` with `RWF_APPEND` |
| One write to a file takes up to 1 MiB | Linux's `write` appends whole, where a libc splits at what it is offered |
| A file's read stream reads on once the file grows | Linux's `read` does, and a libc keeps one stream |
| A metadata hash and `is-same-object` read the inode and device the guest sees | they already name one identity |
| An entry just listed answers its first metadata hash from the listing | `getdents64` hands `d_ino`, which `directory-entry` leaves out |
| An open asks only its own flags, never what its directory may mutate | Linux holds no rights on a descriptor; the Mount and the Policy judge |

## Call Mapping

Each WASI call reaches the VFS entry its Linux syscall reaches. kobako keeps the Linux name, except that an entry on an open file drops its prefix and hangs off `File`.

| WASI | Linux syscall | Linux VFS | kobako |
|---|---|---|---|
| `open-at` | `openat` | `do_file_open` | same |
| `create-directory-at` | `mkdirat` | `filename_mkdirat` | same |
| `unlink-file-at` | `unlinkat` | `filename_unlinkat` | same |
| `rename-at` | `renameat` | `filename_renameat2` | same |
| `stat-at` | `fstatat` | `vfs_fstatat` | same |
| `read` | `pread64` | `vfs_read` | `File::pread` |
| `read-directory` | `getdents64` | `iterate_dir` | `File::iterate_dir` |
| `set-size` | `ftruncate` | `do_ftruncate` | `File::truncate` |

## WASI 0.2 Answers

Baselines put the newest WASI contract above each layer's reference. Where WASI 0.2 or its libc answers otherwise than Linux, the guest answers as it does.

| Call | Guest answers | Linux answers | Decided by |
|---|---|---|---|
| open past the open-file cap | EIO | EMFILE | WIT names no EMFILE |
| close a file refuses | succeeds | the refusal | a drop has no result |
| a file error naming a connected socket | EIO | EISCONN | WIT names no EISCONN for a file |
| a write taking none of its bytes | EIO | a short count | a stream write answers no count |
| a socket read or write the peer reset | EIO | ECONNRESET | wasi-libc reads a stream's failure as a file's |
| `pwrite` on a file opened to append | writes at the offset | appends, against POSIX | WIT's `write` takes an offset |
| positioned call or advice on a stream | EINVAL, EBADF | ESPIPE | wasi-libc |
| wait to write a file open only to read | EBADF | ready | wasi-libc's `poll` |
| wait to read a stream open only to write | ENOTSUP | no event | wasi-libc's `poll` |
| `IO.select` of nothing, no timeout | traps | waits forever | WIT traps an empty `poll` |

### Failed Streams

WIT closes a stream for good once a call on it fails. wasi-libc keeps that stream while the position stays, so each later write answers EPIPE and each later read answers an end. A guest that goes on with the file opens another stream, by moving the position away and back.

| After a failed call | Position | Next call |
|---|---|---|
| a script's `File` | where the failure left it | reaches the file anew |
| a guest that leaves the position | the same | EPIPE, or an end |

## WASI Subset

kobako diverges from WASI only by refusing. These refusals are the whole of it.

| Refused | Answer | Owner |
|---|---|---|
| Making a symlink or link | not offered | the built-in Filesystems |
| Reading where a link points | `unsupported` | kobako's rules |
| Opening a FIFO, a socket, or a device | `access` | kobako's rules |
| Serving HTTP: an incoming request, an outgoing response | traps | the Wasm Driver |
| An `@unstable` function but `network-error-code` | fails to link | the Wasm Driver |

wasi-testsuite at the pinned commit fails only six tests, all for links. `testsuite-expected.txt` beside the harness names each failing test and why.

## Testsuite Harness

The harness is a Rust test, not wasi-testsuite's Python runner. It runs with the crate's other tests, over a suite fetched beforehand, since no test reaches the network.

| Item | Value |
|---|---|
| Test | `testsuite.rs` in `kobako-wasmtime` |
| Guest | each prebuilt preview1 test, wrapped in the preview1 adapter |
| Root | a Bind at `/`, one copy per test |
| Source | `WebAssembly/wasi-testsuite`, pinned commit |
| Fetch | `rake crates:testsuite` |
| Run | `rake crates:test` |

The fetch takes the prebuilt preview1 tests at the commit `tasks/crates.rake` pins. A checkout that never fetched them runs nothing and says so, and CI fetches them first. Only the calls kobako deliberately refuses may fail.
