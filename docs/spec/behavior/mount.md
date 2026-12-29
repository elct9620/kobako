# Mount

How a Host App hands the guest a Mount. A Filesystem mounts at a guest path, seals with the Sandbox, and is replaceable for one invocation.

```
sandbox.mount(at, filesystem, access) ─ sealed at the first invocation
ctx.mount(at, ...)                    ─ replaces it for that invocation only
each invocation ─ Grants ─> runtime ─ preopen ─> guest File
```

### Why these scenarios

A mount is a registration, so it is refused once the Sandbox is sealed. A path means one mount, as Docker refuses a duplicate mount point. A Context replaces a mount but never adds one.

A mount may sit inside another, and every spelling of a path reaches what stands there. It hides what its parent holds where it stands.

A mount neither moves nor goes while mounted, as in Linux. Unlike Linux, no directory above it moves or goes. Its path passes no link either, as each run places it again by that path.

A mount's block judges each access a call makes. An open that may create asks a change, then what it opens for. Its refusal reaches the guest as a denied call and leaves the run going. A block raising a StandardError refuses the same way, and anything else it raises belongs to the host.

```
block answers truthy        -> the call proceeds
block answers falsy         -> Errno::EACCES in the guest, the script goes on
block raises StandardError  -> Errno::EACCES in the guest, the script goes on
block raises anything else  -> the run ends, and it raises in the Host App
```

### Where a mount stands

The guest holds one preopen, `/`, and walks from it to every mount, as Linux walks from a process's root. Where the Host App mounts nothing at `/`, the root is read-only. It holds only the directories leading to each mount, as a container runtime makes its mount points.

Mounts are placed shallowest first, each where Linux's `mount` places it. Of two landing on one directory, the later hides the earlier.

A mount Linux would refuse fails the run, and so does one whose path passes a link.

## Includes

- `test/e2e/test_context_replacements_at_once.rb`
- `test/e2e/test_mount.rb`
- `test/e2e/test_mount_nested.rb`
- `test/e2e/test_mount_point.rb`
- `test/e2e/test_mount_placement.rb`
- `test/e2e/test_mount_held.rb`
- `test/e2e/test_mount_unreached.rb`
- `test/e2e/test_mount_root.rb`
- `test/e2e/test_host_exception.rb`
- `test/e2e/test_mount_limit.rb`
- `test/e2e/test_mount_collected.rb`
- `test/e2e/test_mount_rename.rb`
- `test/e2e/test_overlay_threads.rb`
- `test/e2e/test_directory_lock_threads.rb`
- `test/e2e/test_directory_lock_stops.rb`
- `test/e2e/test_filesystem_neighbours.rb`
- `crates/kobako/tests/integration/mount.rs`
- `crates/kobako-runtime/src/vfs/namespace.rs`
- `test/parity/test_mount.rb`

## `MT-001` A mounted Filesystem is reachable from the guest

| Attribute | Value |
| --- | --- |
| relates | `FL-001`, `RT-075` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Tmpfs holding a file mounted at `/data` |
| When | the script reads that file beneath `/data` |
| Then | it reads the file's content |

## `MT-002` A mount after the first invocation is refused

| Attribute | Value |
| --- | --- |
| relates | `S-018` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox that has run an invocation |
| When | a Filesystem is mounted on it |
| Then | the mount is refused |

## `MT-003` A mount path that is not an absolute guest path is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | a Filesystem is mounted at a relative path or one climbing with `..` |
| Then | the mount is refused |

## `MT-004` A path mounted twice is refused

| Attribute | Value |
| --- | --- |
| relates | `MT-003` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Filesystem mounted at `/data` |
| When | another Filesystem is mounted at `/data` |
| Then | the mount is refused |

## `MT-005` A mount nested inside another reaches its own Filesystem

| Attribute | Value |
| --- | --- |
| relates | `MT-004` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Filesystem holding `inner/note` at `/data`, and another holding `note` at `/data/inner` |
| When | the script reads `/data/inner/note` |
| Then | it reads the inner Filesystem's note |

## `MT-006` A runtime presenting no Mount refuses the mount

| Attribute | Value |
| --- | --- |
| relates | `RT-075` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over a runtime that supports no Mount |
| When | a Filesystem is mounted on it |
| Then | the mount is refused as a setup failure |

## `MT-007` A mount's block refusing an open denies it and the script goes on

| Attribute | Value |
| --- | --- |
| refines | `RT-080` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose mount's block refuses a path |
| When | the script opens that path and rescues the failure |
| Then | it rescues `Errno::EACCES` and runs to its end |

## `MT-008` A mount's block that raises a StandardError refuses the open

| Attribute | Value |
| --- | --- |
| refines | `MT-007` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose mount's block raises a `RuntimeError` |
| When | the script opens a path beneath the mount and rescues the failure |
| Then | it rescues `Errno::EACCES` |

## `MT-009` A Context replaces a mount for its invocation only

| Attribute | Value |
| --- | --- |
| relates | `SV-024` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Tmpfs mounted at `/data`, and an invocation whose Context mounted another Tmpfs there |
| When | the next invocation reads beneath `/data` |
| Then | it reads the Sandbox's own Tmpfs |

## `MT-010` A Context cannot mount a path the Sandbox never mounted

| Attribute | Value |
| --- | --- |
| relates | `MT-009` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with nothing mounted at `/other` |
| When | an invocation's Context mounts a Filesystem at `/other` |
| Then | the override is refused before the guest runs |

## `MT-011` An Overlay reaches the guest as one view

| Attribute | Value |
| --- | --- |
| relates | `MT-001`, `FS-008`, `FS-009` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox mounting an Overlay of an upper Tmpfs over a lower Tmpfs holding a file |
| When | the script overwrites that file and reads it back |
| Then | it reads what it wrote, and the lower Tmpfs still holds the file as it was |

## `MT-013` A Tmpfs's size given in Ruby bounds what the guest writes

| Attribute | Value |
| --- | --- |
| refines | `FL-012` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox mounting a Tmpfs seeded with files and given a size |
| When | the script writes past that size |
| Then | the script raises `Errno::ENOSPC`, and the seeded files still read |

## `MT-015` A Tmpfs refuses a keyword it does not know

| Attribute | Value |
| --- | --- |
| relates | `MT-013` |

| Step | Statement |
| --- | --- |
| Given | no Tmpfs |
| When | one is created with a misspelled `size` keyword |
| Then | the creation raises `ArgumentError` naming the unknown keyword |

## `MT-016` A mount's block answers after the host compacts its heap

| Attribute | Value |
| --- | --- |
| relates | `MT-007`, `T-071` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose mount's block allows a path |
| When | the host compacts its heap between two opens of that path |
| Then | the second open reads the file as the first did |

## `MT-017` Inodes given in Ruby bound what the guest creates

| Attribute | Value |
| --- | --- |
| refines | `FS-030` |
| relates | `MT-013` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox mounting a Tmpfs given a count of inodes |
| When | the script creates empty files past that count |
| Then | the script raises `Errno::ENOSPC` |

## `MT-018` A directory beneath a mount with a block does not move

| Attribute | Value |
| --- | --- |
| refines | `MT-007` |
| relates | `RT-094` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose mount's block refuses one file inside a directory |
| When | the script renames that directory and reads the file beneath the new name |
| Then | the rename raises `Errno::EXDEV`, and the file is not there |

## `MT-019` Sandboxes on several Threads share an Overlay with a Ruby Layer

| Attribute | Value |
| --- | --- |
| refines | `FS-039` |

| Step | Statement |
| --- | --- |
| Given | two Threads, each with a Sandbox mounting one Overlay of an upper Tmpfs over a Ruby Layer |
| When | both evaluate scripts reaching the Overlay at once, whichever GVL mode each takes |
| Then | both finish |

## `MT-020` A Sandbox reaching an Overlay from inside its own read reads, and its change raises EDEADLK

| Attribute | Value |
| --- | --- |
| refines | `FS-038` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Ruby Layer, asked during a read, evaluates a script through that Overlay |
| When | the inner script reads one file there and writes another |
| Then | the read answers, and the write raises `Errno::EDEADLK` |

## `MT-021` A Filesystem a Rust Host App writes mounts like the kinds kobako ships

| Attribute | Value |
| --- | --- |
| relates | `MT-001`, `RF-001` |

| Step | Statement |
| --- | --- |
| Given | a Filesystem a Host App writes against the Rust SDK alone |
| When | it is mounted and the script reads a file it serves |
| Then | the script reads that file's content |

## `MT-022` What is no Filesystem is refused as the wrong type

| Attribute | Value |
| --- | --- |
| relates | `MT-003`, `MT-011` |

| Step | Statement |
| --- | --- |
| Given | an object that is no kind kobako ships and answers neither `open` nor `stat` |
| When | it is mounted on a Sandbox, or added to an Overlay as a Layer |
| Then | each raises `TypeError` |

## `MT-023` What a mount's block raises beyond StandardError ends the run

| Attribute | Value |
| --- | --- |
| relates | `MT-008`, `RF-014`, `T-282` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose mount's block raises `Interrupt` |
| When | the script opens a path beneath the mount and rescues every failure |
| Then | the run raises `Interrupt` in the Host App |

## `MT-024` A Tmpfs given files it cannot hold raises ArgumentError

| Attribute | Value |
| --- | --- |
| relates | `FS-062`, `FS-067`, `MT-015` |

| Step | Statement |
| --- | --- |
| Given | files naming the root, or a file where another path needs a directory |
| When | a Tmpfs is created with them |
| Then | the creation raises `ArgumentError` naming the path |

## `MT-025` A mount's block is asked once for a read, as a read

| Attribute | Value |
| --- | --- |
| refines | `MT-007` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose mount's block records each access it is asked |
| When | the script reads a file beneath the mount |
| Then | the block was asked once, for `:read` |

## `MT-026` A Sandbox waiting on a directory another Thread changes lets the change finish

| Attribute | Value |
| --- | --- |
| refines | `RT-166` |
| relates | `MT-019` |

| Step | Statement |
| --- | --- |
| Given | one Overlay over a Ruby Layer that sleeps while asked, shared by two Threads |
| When | one Sandbox creates a file while the other, holding the GVL, looks in that directory |
| Then | both finish |

## `MT-027` A rename from one mount into another raises EXDEV

| Attribute | Value |
| --- | --- |
| refines | `FS-109` |
| relates | `MT-005` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a writable Tmpfs holding `inner/` at `/data`, and another nested at `/data/inner` |
| When | the script renames `/data/inner/note` to `/data/note` |
| Then | it raises `Errno::EXDEV`, and the note stays where it was |

## `MT-028` A mount's block cannot make a read-only mount writable

| Attribute | Value |
| --- | --- |
| refines | `RT-081` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose read-only mount has a block answering truthy for everything |
| When | the script writes a file beneath it |
| Then | it raises `Errno::EROFS`, and the block is not asked about the change |

## `MT-029` A Sandbox waiting on a directory a mount's block holds lets the block finish

| Attribute | Value |
| --- | --- |
| refines | `MT-026` |

| Step | Statement |
| --- | --- |
| Given | one Tmpfs shared by two Threads, with a mount's block that sleeps while asked about a change |
| When | one Sandbox creates a file while the other, holding the GVL, looks in that directory |
| Then | both finish |

## `MT-030` A Sandbox interrupted while it waits on a directory leaves the directory to the next

| Attribute | Value |
| --- | --- |
| refines | `MT-029` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding the GVL that waits on a directory a mount's block holds |
| When | the Host App interrupts its Thread |
| Then | a later Sandbox changes that directory |

## `MT-031` A Sandbox waiting on a directory stops at its own timeout

| Attribute | Value |
| --- | --- |
| refines | `MT-029` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a timeout that waits on a directory a mount's block holds |
| When | its timeout passes while the block still holds the directory |
| Then | the Sandbox raises its timeout then, without waiting for the block |

## `MT-032` A Sandbox interrupted while it waits on a directory stops waiting

| Attribute | Value |
| --- | --- |
| refines | `MT-030` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox that waits on a directory a mount's block holds |
| When | the Host App interrupts its Thread |
| Then | the interrupt is raised while the block still holds the directory |

## `MT-033` A nested mount is reached however the path is spelled

| Attribute | Value |
| --- | --- |
| refines | `MT-005` |

| Step | Statement |
| --- | --- |
| Given | a Bind at `/data` holding `inner/note` and a link to it, and a Tmpfs holding `note` at `/data/inner` |
| When | the script reads the note through `/data/./inner/note`, `/data/./inner/../inner/note`, and `/data/link` |
| Then | each reads the inner Filesystem's note |

## `MT-035` A read-only nested mount refuses a change however the path is spelled

| Attribute | Value |
| --- | --- |
| refines | `RT-078` |
| relates | `MT-033` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a writable Tmpfs holding `inner` at `/data`, and a read-only Tmpfs at `/data/inner` |
| When | the script writes `/data/./inner/new` |
| Then | it raises `Errno::EROFS`, and the outer Tmpfs holds no `inner/new` |

## `MT-036` A mount point neither moves nor goes

| Attribute | Value |
| --- | --- |
| relates | `MT-027`, `MT-033` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a writable Tmpfs holding `inner` at `/data`, and another at `/data/inner` |
| When | the script removes `/data/./inner`, and renames it to `/data/moved` |
| Then | each raises `Errno::EBUSY`, and both Filesystems keep what they held |

## `MT-037` A nested mount is reached however the directories above it are spelled

| Attribute | Value |
| --- | --- |
| refines | `MT-033` |

| Step | Statement |
| --- | --- |
| Given | a Bind at `/data` holding `a/b/note` and a link `x` to `a`, and a Tmpfs holding `note` at `/data/a/b` |
| When | the script reads the note through `/data/./x/b/note`, and through `/data/./A/b/note` where the host folds case |
| Then | each reads the inner Filesystem's note |

## `MT-038` A directory above a nested mount refuses to move

| Attribute | Value |
| --- | --- |
| relates | `MT-036` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a writable Tmpfs holding `a/b/note` at `/data`, and a Tmpfs holding `note` at `/data/a/b` |
| When | the script renames `/data/a` to `/data/c`, then reads `/data/a/b/note` |
| Then | the rename raises `Errno::EBUSY`, and the read reaches the inner note. Linux moves the mount with the directory; kobako refuses, as the next run places the mount by its path again |

## `MT-039` A Policy refuses a change at a mount point before it is busy

| Attribute | Value |
| --- | --- |
| relates | `MT-036` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a writable Tmpfs holding `inner` at `/data` under a Policy refusing `/data/inner`, and another at `/data/inner` |
| When | the script removes `/data/./inner` |
| Then | it raises `Errno::EACCES`, as Linux asks the security hook before it finds the mount point busy |

## `MT-040` A mount point renamed to its own name stays

| Attribute | Value |
| --- | --- |
| relates | `MT-036` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a writable Tmpfs holding `inner` at `/data`, and a Tmpfs holding `note` at `/data/inner` |
| When | the script renames `/data/./inner` to the same name and reads `/data/inner/note` |
| Then | the rename returns 0 and the read finds the inner note. Linux changes nothing on a rename to the same name |

## `MT-041` A mount whose path passes a link fails the run

| Attribute | Value |
| --- | --- |
| refines | `MT-005` |
| relates | `MT-051`, `MT-056` |

| Step | Statement |
| --- | --- |
| Given | a Bind at `/data`, alone or beneath an Overlay, holds `real/x/` and a link `inner` to `real`. A Tmpfs stands at `/data/inner` or at `/data/inner/x` |
| When | the Sandbox runs a script |
| Then | the run fails naming the mount and `ELOOP`. Ruby raises `Kobako::SandboxError`. Linux's `mount` follows the link. kobako refuses it, as each run places the mount again by its path. A link changed between runs would move it |

## `MT-042` Two mounts landing on one directory show the later

| Attribute | Value |
| --- | --- |
| relates | `MT-033` |

| Step | Statement |
| --- | --- |
| Given | a Bind at `/data` holding `real/` on a host folding case, a Tmpfs at `/data/real`, then another at `/data/REAL` |
| When | the script reads `note` through `/data/real` and `/data/./REAL` |
| Then | each reads the later Tmpfs's note, as a later Linux mount on a directory hides the earlier |

## `MT-043` A mount beneath a hidden one stands in the mount over it

| Attribute | Value |
| --- | --- |
| relates | `MT-042` |

| Step | Statement |
| --- | --- |
| Given | the Sandbox of MT-042, then a third Tmpfs holding `note` at `/data/real/x` |
| When | the script reads `x/note` through `/data/real` and `/data/./REAL` |
| Then | each reads the third Tmpfs's note, as Linux walks a mount's path through the mounts before it |

## `MT-044` A nested mount made before its parent stands beneath it

| Attribute | Value |
| --- | --- |
| relates | `MT-033` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox mounting a Tmpfs holding `note` at `/data/a/b`, one holding `b/` at `/data/a`, then one holding `a/` at `/data` |
| When | the script reads `/data/./a/b/note` |
| Then | it reads the inner Tmpfs's note, as a container runtime mounts a parent before its children |

## `MT-051` A mount whose path its parent lacks as a directory fails the run

| Attribute | Value |
| --- | --- |
| refines | `MT-005` |

| Step | Statement |
| --- | --- |
| Given | a Bind at `/data` holding a file `f` and no `x`. A Tmpfs stands at `/data/x`, at `/data/x/y`, or at `/data/f` |
| When | the Sandbox runs a script |
| Then | the run fails naming the mount and `ENOENT`, or `ENOTDIR` at the file. Ruby raises `Kobako::SandboxError`, and Rust answers `Error::Setup` |

## `MT-053` A `..` out of a nested mount climbs into its parent

| Attribute | Value |
| --- | --- |
| relates | `MT-033` |

| Step | Statement |
| --- | --- |
| Given | a Bind at `/data` holding `note` and `inner/`, and a Tmpfs at `/data/inner` |
| When | the script reads `/data/inner/../note` |
| Then | it reads the Bind's note, as Linux's `..` climbs from a mount's root to where it stands |

## `MT-054` A removal of a directory above a nested mount raises EBUSY

| Attribute | Value |
| --- | --- |
| refines | `MT-038` |

| Step | Statement |
| --- | --- |
| Given | a writable Tmpfs holding `repo/hooks/` at `/data`, and a read-only Tmpfs at `/data/repo/hooks` |
| When | the script removes `/data/repo`, then writes `/data/repo/hooks/x` |
| Then | the removal raises `Errno::EBUSY`, and the write raises `Errno::EROFS`. Linux raises `Errno::ENOTEMPTY` |

## `MT-055` A rename onto a directory above a nested mount raises EBUSY

| Attribute | Value |
| --- | --- |
| refines | `MT-038` |

| Step | Statement |
| --- | --- |
| Given | a writable Tmpfs holding `repo/hooks/` and `q/.keep` at `/data`, and a Tmpfs at `/data/repo/hooks` |
| When | the script deletes `/data/q/.keep`, then renames `/data/q` to `/data/repo` |
| Then | it raises `Errno::EBUSY`. Linux raises `Errno::ENOTEMPTY` |

## `MT-056` A nested mount hides what its parent holds in every later run

| Attribute | Value |
| --- | --- |
| refines | `MT-038` |

| Step | Statement |
| --- | --- |
| Given | a writable Bind at `/data` holding `repo/secret/key`, and a Tmpfs at `/data/repo/secret` |
| When | one run renames `/data/repo` to `/data/r2`, and the next reads `/data/r2/secret/key` |
| Then | the rename raises `Errno::EBUSY`, and the read raises `Errno::ENOENT` |

## `MT-060` The root holds only the way to each mount

| Attribute | Value |
| --- | --- |
| refines | `MT-005` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with Tmpfs mounts at `/data` and `/opt/app`, and none at `/` |
| When | the script lists `/` and `/opt`, and writes `/x` |
| Then | it lists `data` and `opt`, then `app`, and the write raises `Errno::EROFS` |

## `MT-061` A `..` out of a mount at the root climbs into the root

| Attribute | Value |
| --- | --- |
| refines | `MT-053` |
| relates | `MT-060` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Tmpfs at `/data`, and one holding `y` at `/tmp` |
| When | the script reads `/data/../tmp/y`, and `../tmp/y` after changing into `/data` |
| Then | each reads `/tmp`'s `y`, as Linux's `..` climbs from a mount's root to where it stands |

## `MT-062` A mount at `/` is the root

| Attribute | Value |
| --- | --- |
| relates | `MT-060` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a writable Tmpfs holding `data/` and `etc/` at `/`, and a Tmpfs at `/data` |
| When | the script lists `/` and writes `/x` |
| Then | it lists `data` and `etc`, and the write lands in the Tmpfs at `/` |

## `MT-063` Invocations at once each reach only the mount their own Context gave

| Attribute | Value |
| --- | --- |
| refines | `MT-009` |
| relates | `RT-002` |

| Step | Statement |
| --- | --- |
| Given | several Threads sharing one Sandbox with a Tmpfs at `/data`, each Context mounting a Tmpfs of its own there |
| When | their invocations write and read beneath `/data` at once |
| Then | each reaches only its own Tmpfs, and the Sandbox's own is left as it was |

## `MT-064` A run beside others hammering a shared Filesystem finishes its own calls

| Attribute | Value |
| --- | --- |
| relates | `RT-421` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs, a Bind, or an Overlay mounted in four runs that create, move, list, and write there |
| Given | either `gvl:` mode |
| When | another run looks up and creates names there 10 times |
| Then | it answers each call while each neighbour goes on. How long it takes is the host's, as each slice of the GVL is |

## `MT-065` A Tmpfs created in Ruby without a size holds 4 MiB

| Attribute | Value |
| --- | --- |
| refines | `FS-023` |
| relates | `MT-013` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox mounting a Tmpfs created without a size |
| When | the script writes 4 MiB, and then one byte more |
| Then | the 4 MiB land and the byte more raises `Errno::ENOSPC` |

## `MT-066` A Tmpfs the Host App lets go is collected without being asked

| Attribute | Value |
| --- | --- |
| relates | `MT-013`, `FS-227` |

| Step | Statement |
| --- | --- |
| Given | a Host App that mounts a fresh Tmpfs for each run and keeps none |
| Given | the guest's thread holding the GVL or not |
| When | forty runs each fill theirs and end, and nothing calls `GC.start` |
| Then | fewer than half of the forty are still alive |

## `MT-067` A Tmpfs that fills collects no garbage

| Attribute | Value |
| --- | --- |
| relates | `MT-013`, `MT-066` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox mounting a Tmpfs |
| Given | a process whose thresholds for collecting garbage no run reaches |
| When | the script writes until it raises `Errno::ENOSPC` |
| Then | Ruby has collected garbage no more times than before the run |

## `MT-068` A `..` at the root stays at the root

| Attribute | Value |
| --- | --- |
| refines | `MT-061` |
| relates | `RT-079` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Tmpfs holding `y` at `/data` |
| When | the script reads `/../data/y` and `/data/../../data/y`, then `../data/y` after changing into `/` |
| Then | each reads `y`, as Linux's `..` at a process's root stays there |

## `MT-069` A link reaches only what its target's path reaches

| Attribute | Value |
| --- | --- |
| relates | `RT-101`, `RT-143`, `FS-007` |

| Step | Statement |
| --- | --- |
| Given | a Bind at `/a` holding absolute links to `/b` behind a block, to a read-only `/ro`, and to the host |
| When | the script reads and writes through each link |
| Then | each answers as its target's path does in the guest. The block refuses, `/ro` raises `Errno::EROFS`, and a host path raises `Errno::ENOENT` |

## `MT-070` A file a Ruby Layer opened answers only the Sandbox that opened it

| Attribute | Value |
| --- | --- |
| relates | `MT-019`, `RF-034` |

| Step | Statement |
| --- | --- |
| Given | two Threads, each with a Sandbox mounting one Overlay over a Ruby Layer |
| When | both hold one path of it open at once, and each asks its file's size |
| Then | each is answered by the file the Layer opened for it. The other's may close, and be freed, whenever its own run says |

## `MT-071` A mount path is UTF-8 text the Mount keeps

| Attribute | Value |
| --- | --- |
| relates | `MT-003` |

| Step | Statement |
| --- | --- |
| Given | a Filesystem mounted at a binary String whose bytes are UTF-8 |
| When | the Host App changes that String, then a script reads a file at the first path |
| Then | the file reads. A path whose bytes are not UTF-8 is refused at the mount |

## `MT-072` A script writes far past a Tmpfs's size where it leaves a hole

| Attribute | Value |
| --- | --- |
| refines | `FS-256` |
| relates | `MT-065` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox mounting a Tmpfs given no size, which holds 4 MiB |
| When | the script writes one byte 1 GiB into a new file |
| Then | the byte lands, and what the script reads before it is zeros |
