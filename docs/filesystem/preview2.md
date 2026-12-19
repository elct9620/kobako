# Preview2 Encoding

A Guest Binary built as a WASI 0.2 component imports `wasi:filesystem`, `wasi:cli`, `wasi:clocks`, and `wasi:random` itself. The Wasm Driver answers each import onto `kobako-runtime`, so a component and a preview1 core module reach the same VFS and every answer it decides. The layers are in [`README.md`](README.md); how preview1 adapts to the same hosts is in [`preview1.md`](preview1.md).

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

A component's handle and a preview1 descriptor index one table, so an open file counts once toward the open-file cap whichever encoding opened it.

| Judgment | Why |
|---|---|
| A handle names a table entry | the Canonical ABI's resource rep |
| The root preopen is a view of the root the guest started with | it already counts toward the open files, as a standard stream's view does |
| A drop closes the file at its last reference | Linux's `fput` |
| An appending stream writes at the end as each write lands | Linux's `pwritev2` with `RWF_APPEND` |
| A metadata hash is the inode and device the guest sees | they already name one identity |

## WASI 0.2 Answers

Baselines put the newest WASI contract above each layer's reference. Where WASI 0.2 or its libc answers otherwise than Linux, the guest answers as it does.

| Call | Guest answers | Linux answers | Decided by |
|---|---|---|---|
| open past the open-file cap | EIO | EMFILE | WIT names no EMFILE |
| close a file refuses | succeeds | the refusal | a drop has no result |
| a file error naming a connected socket | EIO | EISCONN | WIT names no EISCONN for a file |
| a write taking none of its bytes | EIO | a short count | a stream write answers no count |
| a socket read or write the peer reset | EIO | ECONNRESET | wasi-libc reads a stream's failure as a file's |
| positioned call or advice on a stream | EINVAL, EBADF | ESPIPE | wasi-libc |
| wait to write a file open only to read | EBADF | ready | wasi-libc's `poll` |
| wait to read a stream open only to write | ENOTSUP | no event | wasi-libc's `poll` |
| `IO.select` of nothing, no timeout | traps | waits forever | WIT traps an empty `poll` |
| listing past an entry gone since | ENOENT | every name | wasi-libc hashes each entry |
