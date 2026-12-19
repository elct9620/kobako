# Preview2 Encoding

A Guest Binary built as a WASI 0.2 component imports `wasi:filesystem`, `wasi:cli`, `wasi:clocks`, and `wasi:random` itself. The Wasm Driver answers each import onto `kobako-runtime`, so both builds reach the same VFS and every answer it decides. The layers are in [`README.md`](README.md); how preview1 adapts to the same hosts is in [`preview1.md`](preview1.md).

```
+-----------------+  wasi:*   +-------------+  asks  +-----+  asks  +------------+
| guest (WASI 0.2)|---------->| Wasm Driver |------->| VFS |------->| Filesystem |
+-----------------+           | p2 hosts    |        +-----+        +------------+
                              +-------------+        decides
+-----------------+ preview1        ^
| guest (preview1)|-----------------+ adapts
+-----------------+
```

## One Table

A component's handle and a preview1 descriptor index one table, so an open file counts once toward the open-file cap whichever build opened it.

| Judgment | Why |
|---|---|
| A handle names a table entry | the Canonical ABI's resource rep |
| The root preopen is a view of the root the guest started with | it already counts toward the open files, as a standard stream's view does |
| A drop closes the file at its last reference | Linux's `fput` |
| An appending stream writes at the end as each write lands | Linux's `pwritev2` with `RWF_APPEND` |
| A metadata hash is the inode and device the guest sees | they already name one identity |

## Build Differences

Baselines put the newest WASI contract above each layer's reference. Where WASI 0.2 or its libc answers otherwise, a WASI 0.2 build answers as it does. Each scenario states both builds' answers.

| Call | WASI 0.2 build | preview1 build | Decided by |
|---|---|---|---|
| open past the open-file cap | EIO | EMFILE | WIT names no EMFILE |
| close a file refuses | succeeds | the refusal | a drop has no result |
| a file error naming a connected socket | EIO | EISCONN | WIT names no EISCONN for a file |
| `exit!` of 126 or more | ends with it | traps | wasmtime-wasi's `proc_exit` refuses it |
| positioned call or advice on a stream | EINVAL, EBADF | ESPIPE | wasi-libc |
| a directory's position | answered | EISDIR | wasi-libc keeps it |
| `IO.select` of nothing, no timeout | traps | ENOTSUP | WIT traps an empty `poll` |
| listing past an entry gone since | ENOENT | every name | wasi-libc hashes each entry |
| a block device's kind | `blockSpecial` | `unknown` | preview1's libc drops it |
| a FIFO's kind | `fifo`, asked of `wasi:filesystem` | `unknown` | preview1 names no FIFO |
