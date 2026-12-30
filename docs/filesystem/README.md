# Filesystem

This document explains how kobako answers a script's file calls. Read it before you change how a path is found, checked, or opened.

What a Host App can rely on is in the [mounts guide](../guides/mounts.md). How each WASI call is translated is in [Preview2 Encoding](preview2.md).

## The Problem

A script opens files by path, and the files may be real ones on the host. Three things make this hard:

1. A path is an attack. It can hold `..` or a link that leads out of the directory the Host App shared.
2. Others change the files meanwhile. The host, or another run on the same filesystem, may swap a directory while a path is being followed.
3. WASI does not say what each call answers. It names the calls and says they are "similar to" POSIX, so each implementation fills in the rest differently.

Linux has solved all three for decades. So kobako does not invent its own answers: it follows Linux's code, step by step and name by name.

## The Whole Path

A file call passes through three layers:

```
┌─────────────────┐
│ Wasm Driver (a) │
└────────┬────────┘
         │ calls
         ▼
┌─────────────────┐  asks   ┌────────────────────┐
│ VFS (b)         │────────▶│ security hooks (c) │
└────────┬────────┘         └────────────────────┘
         │ asks
         ▼
┌─────────────────┐
│ filesystem (d)  │
└─────────────────┘
```

- (a) Turns WASI arguments into Linux ones, and errors back. It keeps the table of open files.
- (b) Follows the path, takes the locks, and keeps names it has seen.
- (c) May refuse a call, and can never allow what another refused.
- (d) Answers for one entry at a time: `Tmpfs`, `Bind`, `Overlay`, or one a Host App wrote.

A filesystem never sees a whole path. It gets one name in a directory already open, so a filesystem someone else wrote cannot be led outside.

## One Open

Take `File.open("/work/a/b.txt", "w")`, with a mount at `/work`:

1. The Wasm Driver checks that the file table has room, then calls `do_file_open`.
2. The VFS follows the path one name at a time, and steps onto the mount at `/work`. It refuses a link that leads out.
3. At the last name it asks whether the mount can be written. A read-only mount still opens a file to read, but makes and empties none.
4. It locks the directory and looks the name up. If the file is missing, it asks the hooks, then the filesystem makes it.
5. It unlocks the directory. If the file existed, it asks the filesystem's own permission, then the hooks.
6. The hooks judge the open itself: kobako's rules first, then the Host App's modules, then the mount's policy.
7. Only then does the filesystem open the file, and the VFS empties it.

### Order and Errors

The order decides which error a script sees when several apply, so it is Linux's order too.

A filesystem may also find, make, and open a file in one step, as NFS does. The hooks are then asked inside that step.

## Rules

Break one of these and a script may get past a mount:

1. A walk goes one name at a time, never by handing the host a whole path. Otherwise a directory swapped midway leads it outside.
2. Only the VFS checks for read-only mounts and asks the hooks. A filesystem that had to do it could forget.
3. A hook only refuses. So adding a module never opens anything.
4. The Wasm Driver asks `WalkGuard` before a call starts from an open directory. Otherwise a directory moved behind kobako's back is judged by its old path.
5. A script never sees the host's inode numbers, since they tell it about the host. `cp_new_stat` replaces them, and hides times on a hermetic profile.
6. A `stat` and a listing give the same number for one file. A script compares them to tell whether two paths are one file.

## Lock Order

Take these locks from top to bottom, as Linux's `directory-locking.rst` does:

| Order | Lock | Held |
|---|---|---|
| 1 | the filesystem's rename lock, `rename_mutex` | only to move between two directories |
| 2 | the directory above the other | whenever its names change |
| 3 | the other directory | same |
| 4 | the entries themselves: a moved directory first, then by address | to move or remove them |

A filesystem's own locks come after these, and `Tmpfs` takes a directory's before those of the entries in it.

An `Overlay` stands on other filesystems. It takes its own locks first, the one for copying a file up last, and only then any of theirs. The filesystems beneath it never call back up.

[Locking](../locking/README.md) shows how these locks fit with the rest of kobako.

### Name Cache

The cache of names has short locks of its own, taken beneath those above:

```
inode dentry ─▶ hash table ─▶ rename_lock ─▶ dentry state ─▶ LRU
```

Never take `rename_lock` while writing one: it does not nest. Code that needs a directory's lock from inside may only try it, and answers `ESTALE` if it is held.

Linux has one `rename_lock` for the whole machine, and kobako has one for each filesystem. With a shared one, a script could tell when another sandbox moves a file.

## Differences from Linux

kobako refuses more than Linux does, and never allows what Linux refuses. Each difference is one of these:

| Difference | Example | Decided in |
|---|---|---|
| a rule of its own | no FIFO opens, no link can be read | `security` |
| a feature left out | no link can be made | the shipped filesystems |
| a layer not needed | file descriptors, processes | the Wasm Driver |
| mounts are placed again each run | see below | the mount namespace |

In Linux a mount stays where it is, even when a directory above it moves. A kobako run keeps nothing, so the next run finds each mount by its path again. That path must therefore still lead there:

- Moving or removing a directory above a mount answers `EBUSY`.
- A mount whose path passes through a link fails with `ELOOP`, since someone could change the link.

If you find a difference not in this table, it is a bug.

## References

When you are unsure what an answer should be, look here:

| Question | Look at |
|---|---|
| following a path, opening, moving | Linux `fs/namei.c` |
| names kept in memory | Linux `fs/dcache.c` |
| lock order | Linux `directory-locking.rst` |
| `Tmpfs`, `Overlay` | Linux `mm/shmem.c`, `fs/overlayfs/` |
| security hooks | Linux LSM; Landlock for how rules are set up |
| names a host changes on its own | gVisor's `revalidatePath` |
| inode numbers | gVisor's gofer; Linux PID namespaces for the limit |

## Code Map

Paths are beneath `crates/kobako-runtime/src/`.

| To change | Start at |
|---|---|
| how a path is followed or opened | `vfs/namei.rs` |
| which names are kept | `vfs/dentry.rs` |
| what an open file does | `vfs/file.rs` |
| what `stat` shows | `vfs/stat.rs` |
| where mounts are placed | `vfs/namespace.rs` |
| what is refused, and to whom | `security.rs`, `security/` |
| one filesystem | `filesystem/tmpfs.rs`, `bind.rs`, `overlay.rs` |
| the translation from WASI | `crates/kobako-wasmtime/src/preview2/mount_view.rs` |
