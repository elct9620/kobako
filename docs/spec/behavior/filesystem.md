# Filesystem

What each Filesystem kobako ships holds, and how long what a guest writes there lasts.

```
guest ─ system interface ─> runtime (descriptors, access, paths) ─> Filesystem
                                                                     these scenarios
```

### Why these scenarios

A Filesystem answers only for files and directories. The runtime in front of it owns descriptors, access, and path resolution. So these scenarios read each kind directly, without a guest. The guest's view through a Mount belongs to the runtime's own scenarios.

Two properties set the kinds apart: where the content lives, and how long it lasts. Each kind is witnessed on both. The Bind kind adds a third property, that nothing outside its directory is reachable.

```
kind       content lives       lasts
Tmpfs     in memory           as long as the Host App's object
Bind  in a host directory as long as the directory
Overlay    in its layers       as long as its upper Tmpfs
```

An Overlay follows Linux overlayfs, with the upper restricted as gVisor restricts it. Its lower Layers are read-only, and its upper Layer is a Tmpfs, so the host stays as it was. A Host App that wants a change on the host mounts a Bind beside it.

```
lower Layers, topmost first; an upper Tmpfs on top of them, or none
read     the topmost layer holding the path answers, unless a whiteout hides it
change   a file in the upper changes in place; a lower file is copied up first
create   lands in the upper, as a rename's target does
remove   leaves the upper; a whiteout hides what a lower layer keeps
no upper every change is refused as read-only, and two lowers are needed

upper Tmpfs   upper/ holds the changes; work/ builds each before it lands
whiteout      a device 0:0 at the hidden name, as Linux's
opaque        trusted.overlay.opaque on a directory made again where one was removed
both live in the upper and never show, so no name is reserved
```

## Includes

- `crates/kobako-runtime/src/filesystem/*.rs`
- `crates/kobako-runtime/src/filesystem/bind/fid.rs`
- `crates/kobako-runtime/src/filesystem/bind/lookup.rs`
- `crates/kobako-runtime/src/filesystem/bind/walk.rs`
- `crates/kobako-runtime/src/filesystem/overlay/stack.rs`
- `crates/kobako-runtime/src/filesystem/overlay/stack/dir.rs`
- `test/e2e/test_host_descriptors.rb`
- `test/e2e/test_bind_made_out_of_descriptors.rb`
- `test/e2e/test_overlay_ruby_layer.rb`
- `crates/kobako-runtime/tests/out_of_memory.rs`

## `FS-001` A Tmpfs serves the files it was seeded with

| Step | Statement |
| --- | --- |
| Given | a Tmpfs seeded with a file |
| When | the file is opened and read |
| Then | it reads the seeded content |

## `FS-002` A Tmpfs keeps what was written for as long as it lives

| Attribute | Value |
| --- | --- |
| relates | `FS-001` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs a file was written to |
| When | the file is opened again from the same Tmpfs |
| Then | it reads what was written |

## `FS-005` A Bind serves the files of its host directory

| Step | Statement |
| --- | --- |
| Given | a host directory holding a file |
| When | a Bind over it opens and reads that file |
| Then | it reads the host file's content |

## `FS-006` A Bind writes into its host directory

| Attribute | Value |
| --- | --- |
| relates | `FS-005` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a host directory |
| When | a file is created and written through it |
| Then | the host directory holds that file with that content |

## `FS-007` A Bind reaches nothing outside its host directory

| Attribute | Value |
| --- | --- |
| relates | `FS-005` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a host directory holding a link to a file outside it |
| When | the link's path is opened |
| Then | the open is refused |

## `FS-008` An Overlay reads through to a lower Layer

| Step | Statement |
| --- | --- |
| Given | an Overlay whose top Layer lacks a file a lower Layer holds |
| When | the file is read through the Overlay |
| Then | it reads the lower file's content |

## `FS-009` A write to a lower Layer's file lands in the upper

| Attribute | Value |
| --- | --- |
| relates | `FS-008` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a file |
| When | the file is written through the Overlay |
| Then | the upper holds what was written |

## `FS-010` An Overlay leaves a lower Layer as it was

| Attribute | Value |
| --- | --- |
| relates | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a file |
| When | the file is written and then removed through the Overlay |
| Then | the lower Layer still holds the file as it was |

## `FS-011` A file removed through an Overlay is gone from its view

| Attribute | Value |
| --- | --- |
| relates | `FS-010` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a file |
| When | the file is removed through the Overlay |
| Then | the Overlay finds no file at that path |

## `FS-013` An upper Layer hides the same path in a lower one

| Attribute | Value |
| --- | --- |
| relates | `FS-008` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose two Layers both hold a file at one path |
| When | the file is read through the Overlay |
| Then | it reads the upper Layer's content |

## `FS-014` A write to the upper's file changes it in place

| Attribute | Value |
| --- | --- |
| refines | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper holds a file |
| When | the file is written through the Overlay |
| Then | the upper's file holds what was written |

## `FS-015` A new file lands in the upper

| Attribute | Value |
| --- | --- |
| relates | `FS-014` |

| Step | Statement |
| --- | --- |
| Given | an Overlay over a lower Layer |
| When | a new file is created through the Overlay |
| Then | the upper holds it, and the lower Layer does not |

## `FS-016` A removal leaves a whiteout in the upper

| Attribute | Value |
| --- | --- |
| refines | `FS-011` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a file |
| When | the file is removed through the Overlay |
| Then | the upper holds a whiteout at the file's name |

## `FS-017` A whiteout lasts as long as the upper

| Attribute | Value |
| --- | --- |
| relates | `FS-002`, `FS-016` |

| Step | Statement |
| --- | --- |
| Given | a lower file removed through an Overlay |
| When | a new Overlay is built over the same Layers |
| Then | the new Overlay finds no file at that path |

## `FS-018` A directory made again where one was removed shows nothing from below

| Attribute | Value |
| --- | --- |
| relates | `FS-016` |

| Step | Statement |
| --- | --- |
| Given | a lower Layer's directory removed through an Overlay with every file in it |
| When | the directory is created again through the Overlay |
| Then | listing it finds no entry |

## `FS-019` An Overlay lists none of its whiteouts

| Attribute | Value |
| --- | --- |
| relates | `FS-016` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper holds a whiteout |
| When | the whiteout's directory is listed through the Overlay |
| Then | the whited-out name is not listed |

## `FS-020` A name starting with `.wh.` is an ordinary name

| Attribute | Value |
| --- | --- |
| relates | `FS-019` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds `dir/file` |
| When | a file named `dir/.wh.file` is created through the Overlay |
| Then | it is made, and `dir/file` still reads |

## `FS-021` An Overlay with no upper refuses every change as read-only

| Attribute | Value |
| --- | --- |
| relates | `FS-015` |

| Step | Statement |
| --- | --- |
| Given | an Overlay of two lower Layers and no upper |
| When | a file is written through the Overlay |
| Then | the write is refused as read-only |

## `FS-022` A write past a Tmpfs's size is refused as out of space

| Attribute | Value |
| --- | --- |
| relates | `FS-002` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs given a size its file already nears |
| When | a write would make its files hold more than that size |
| Then | the write is refused as out of space, and the file holds what it held |

## `FS-023` A Tmpfs given no size of its own holds 4 MiB

| Attribute | Value |
| --- | --- |
| refines | `FS-022` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs created without a size |
| When | 4 MiB is written to a file, and then one byte past it |
| Then | the first write lands and the second is refused as out of space |

## `FS-024` A Tmpfs whose size is set to none is not bounded by it

| Attribute | Value |
| --- | --- |
| refines | `FS-022` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs whose size is set to none |
| When | a file is written one byte past 4 MiB |
| Then | the write lands |

## `FS-025` A removed file gives its space back

| Attribute | Value |
| --- | --- |
| relates | `FS-022` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs whose one file fills its size |
| When | the file is removed and another file is written as large |
| Then | the second write lands |

## `FS-026` A write the host has no memory for is refused as out of space

| Attribute | Value |
| --- | --- |
| refines | `FS-024` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs whose size is set to none, on a host that can allocate no more |
| When | a write needs memory for a file |
| Then | the write is refused as out of space, and the file holds what it held. The host process goes on |

## `FS-028` A Bind refuses to remove a directory as a file

| Attribute | Value |
| --- | --- |
| relates | `FS-006` |

| Step | Statement |
| --- | --- |
| Given | a Bind whose host directory holds a directory |
| When | that directory is removed as a file |
| Then | the removal answers that it is a directory, on every host |

## `FS-029` A Bind on Windows refuses a name holding a backslash

| Attribute | Value |
| --- | --- |
| relates | `FS-007`, `RT-080` |

| Step | Statement |
| --- | --- |
| Given | a Bind on a Windows host |
| When | a path holding a backslash is opened there |
| Then | the open is refused as invalid, and the host is not asked |

## `FS-030` A Tmpfs holds at most its inodes

| Attribute | Value |
| --- | --- |
| relates | `FS-022` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs given a count of inodes, its root counted among them |
| When | a file or a directory is created past that count |
| Then | the creation is refused as out of space |

## `FS-031` A Tmpfs given only a size holds an inode for each 4 KiB of it

| Attribute | Value |
| --- | --- |
| refines | `FS-030` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs given a size of 8 KiB and no inodes of its own |
| When | three files are created |
| Then | the first two land and the third is refused as out of space |

## `FS-032` A removed file gives its inode back once no handle holds it

| Attribute | Value |
| --- | --- |
| relates | `FS-025`, `FS-030` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs whose inodes are all taken, one by a file the guest holds open |
| When | the file is removed, and a file is created before and after its handle closes |
| Then | the creation before is refused as out of space and the one after lands |

## `FS-034` A removed directory gives its inode back

| Attribute | Value |
| --- | --- |
| relates | `FS-032` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs whose inodes are all taken, some by directories |
| When | a directory is removed, or replaced by renaming another onto it |
| Then | a directory created afterwards lands |

## `FS-036` A Tmpfs appends at its file's end as it stands

| Attribute | Value |
| --- | --- |
| relates | `FS-002` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs file open through two handles |
| When | each handle appends in turn |
| Then | each append lands after the one before, and answers where it landed |

## `FS-037` A change through an Overlay waits for the one in progress

| Attribute | Value |
| --- | --- |
| relates | `FS-011` |

| Step | Statement |
| --- | --- |
| Given | an Overlay removing an empty directory |
| When | another thread creates a file in it before the removal returns |
| Then | the creation waits, and the removal finds the directory empty |

## `FS-038` A change through an Overlay from inside one of its reads answers a deadlock

| Attribute | Value |
| --- | --- |
| refines | `FS-037` |
| relates | `RT-166` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose Layer, asked during a read, reads and then changes that Overlay on the same thread |
| When | the Layer's calls back are made |
| Then | the read answers, and the change answers a deadlock rather than waiting |

## `FS-039` A contended copy up sleeps through the registered Parker

| Attribute | Value |
| --- | --- |
| refines | `FS-037` |

| Step | Statement |
| --- | --- |
| Given | a Parker registered, one thread copying a lower file up through an Overlay |
| When | another thread writes the same file |
| Then | it sleeps through the Parker, then lands |

## `FS-040` A removal through an Overlay that cannot leave its whiteout removes nothing

| Attribute | Value |
| --- | --- |
| relates | `FS-016`, `FS-030` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose full upper holds a copy of a lower file |
| When | the file is removed |
| Then | the removal is refused as out of space, and the copy still reads |

## `FS-041` A directory made over a whiteout without room is not made

| Attribute | Value |
| --- | --- |
| relates | `FS-018`, `FS-030` |

| Step | Statement |
| --- | --- |
| Given | an Overlay hiding a removed lower directory, its upper with no room left |
| When | the directory is made again |
| Then | the creation is refused as out of space, and the directory stays hidden |

## `FS-042` A rename through an Overlay that cannot leave its whiteout moves nothing

| Attribute | Value |
| --- | --- |
| relates | `FS-016`, `FS-030` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper has room only to copy a lower file up |
| When | the file is renamed |
| Then | the rename is refused as out of space, and the file stays where it was |

## `FS-043` A directory a lower Layer holds does not move through an Overlay

| Attribute | Value |
| --- | --- |
| relates | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a directory |
| When | the directory is renamed |
| Then | the rename is refused as crossing devices, and nothing moves |

## `FS-044` A rename onto what an Overlay shows is checked against the view

| Attribute | Value |
| --- | --- |
| relates | `FS-043` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer alone shows a directory holding a file |
| When | a file, then an empty directory, is renamed onto that directory |
| Then | each is refused as rename(2) refuses it, and the directory stays as it was |

## `FS-045` A directory moved over a lower one is marked opaque

| Attribute | Value |
| --- | --- |
| refines | `FS-044` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds an empty directory |
| When | a directory the upper holds is renamed onto it, and the lower Layer gains a file there |
| Then | the moved directory lists nothing |

## `FS-046` A copy up that fails part way leaves nothing behind

| Attribute | Value |
| --- | --- |
| relates | `FS-009`, `FS-022` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper has less room than a lower file holds |
| When | the lower file is written, copying it up |
| Then | the write is refused as out of space, and the lower file still reads |

## `FS-047` A Bind opens no link

| Attribute | Value |
| --- | --- |
| relates | `FS-007` |

| Step | Statement |
| --- | --- |
| Given | a Bind whose host directory holds a link to a file beside it |
| When | the link is opened |
| Then | the open is refused as a link, and the file is not reached |

## `FS-048` A Bind reports a link a lookup does not follow as a link

| Attribute | Value |
| --- | --- |
| relates | `FS-047` |

| Step | Statement |
| --- | --- |
| Given | a Bind whose host directory holds a link to a file beside it |
| When | the link is looked up, and its directory is listed |
| Then | both report a link |

## `FS-049` An Overlay reports a link its Layer holds as a link

| Attribute | Value |
| --- | --- |
| refines | `FS-048` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer is a Bind holding a link to a file and one to nothing |
| When | each link is looked up through the Overlay, following none |
| Then | each is reported as a link |

## `FS-050` An Overlay removes a link its lower Layer holds as itself

| Attribute | Value |
| --- | --- |
| refines | `FS-010` |
| relates | `FS-049` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Bind Layer holds a link to a directory and one to nothing |
| When | each link is removed as a directory and then as a file |
| Then | the first is refused as no directory, the rest leave the view, and the Layer stays as it was |

## `FS-051` An Overlay refuses to move a link its lower Layer holds

| Attribute | Value |
| --- | --- |
| refines | `FS-009` |
| relates | `FS-049` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Bind Layer holds a link to a file |
| When | the guest renames the link |
| Then | the move is refused as crossing devices, and the target stays |

## `FS-052` An Overlay finds a dangling link where a new entry would go

| Attribute | Value |
| --- | --- |
| relates | `FS-049` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Bind Layer holds a link to nothing |
| When | a file is created there exclusively, or a directory is made there |
| Then | each is refused as already existing |

## `FS-053` A link a Layer holds hides what the Layers below hold there

| Attribute | Value |
| --- | --- |
| refines | `FS-008` |
| relates | `FS-049` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper Bind Layer holds a link to nothing where a lower Layer holds a file |
| When | the path is opened to read through the Overlay |
| Then | the open is refused as a link, and the lower file is not reached |

## `FS-057` A link a Layer holds hides what the Layers below hold beneath it

| Attribute | Value |
| --- | --- |
| refines | `FS-053` |
| relates | `FS-013` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose higher Bind Layer holds `dirlink` as a link to a directory, over a Layer holding `dirlink/x` |
| When | `dirlink` is looked up and opened as a directory through the Overlay |
| Then | it stands as the link, so nothing of the lower `dirlink` shows |

## `FS-058` Removing a file over a lower directory leaves the directory hidden

| Attribute | Value |
| --- | --- |
| refines | `FS-011` |
| relates | `FS-013`, `FS-016` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper holds file `f` over a lower Layer's directory `f` |
| When | `f` is removed through the Overlay |
| Then | `f` is gone from the view, and the lower directory is as it was |

## `FS-059` A directory moves onto one whose upper copy holds only markers

| Attribute | Value |
| --- | --- |
| relates | `FS-016`, `FS-018` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose directory `dir` shows empty, its upper copy holding only the whiteout of a removed lower file |
| When | another directory is renamed onto `dir` through the Overlay |
| Then | the rename succeeds, and `dir` shows only the moved directory's entries |

## `FS-060` A directory made again moves as the upper's own

| Attribute | Value |
| --- | --- |
| refines | `FS-018` |

| Step | Statement |
| --- | --- |
| Given | an Overlay where a lower Layer's directory was removed and made again |
| When | the directory is renamed through the Overlay |
| Then | it moves, and nothing of the lower Layer's directory shows at either path |

## `FS-061` An Overlay refuses a file moved beneath itself as no directory

| Attribute | Value |
| --- | --- |
| relates | `RT-105` |

| Step | Statement |
| --- | --- |
| Given | an Overlay showing the file `dir/file` |
| When | `dir/file` is renamed to `dir/file/x` through the Overlay |
| Then | the rename is refused as no directory |

## `FS-062` A Tmpfs seeded with a list it cannot hold panics

| Attribute | Value |
| --- | --- |
| refines | `FS-001` |

| Step | Statement |
| --- | --- |
| Given | a list naming the root, a file twice, or a file where another path needs a directory |
| When | a Tmpfs is seeded with it |
| Then | the seeding panics |

## `FS-064` A Bind opens a file already there without writing to create it

| Attribute | Value |
| --- | --- |
| relates | `RT-103`, `FS-006` |

| Step | Statement |
| --- | --- |
| Given | a Bind whose host directory holds a file only reading is allowed on |
| When | the file is opened asking to create it but not to write, and so is a missing one |
| Then | the file opens, and the missing one is created |

## `FS-065` A Bind answers a host failure as the error naming it

| Attribute | Value |
| --- | --- |
| relates | `RF-015`, `FS-005` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a host directory |
| When | a file is created under a name longer than the host allows |
| Then | the creation fails as a name too long, not as an unnamed failure |

## `FS-066` A Bind refuses to list a host name that is not UTF-8

| Attribute | Value |
| --- | --- |
| relates | `FS-065`, `FL-018` |

| Step | Statement |
| --- | --- |
| Given | a Bind whose host directory holds a name no UTF-8 spells, as Linux and Windows hosts keep one |
| When | the directory is listed |
| Then | the listing fails as an illegal byte sequence, not as an unnamed failure |

## `FS-067` A Tmpfs tried with a list it cannot hold answers why

| Attribute | Value |
| --- | --- |
| relates | `FS-062` |

| Step | Statement |
| --- | --- |
| Given | a list naming the root, a file twice, or a file where another path needs a directory |
| When | a Tmpfs is tried with it |
| Then | the trial answers the error naming what the list holds wrong |

## `FS-068` A Bind answers a host file too large as too large

| Attribute | Value |
| --- | --- |
| refines | `FS-065` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a host directory |
| When | the host refuses a write because the file would grow too large |
| Then | the write fails as a file too large, not as an unnamed failure |

## `FS-069` A Bind appends at its host file's end in one step

| Attribute | Value |
| --- | --- |
| relates | `FS-036`, `RT-095` |

| Step | Statement |
| --- | --- |
| Given | a Bind file open through two handles |
| When | both handles append at the same time |
| Then | every append keeps its bytes, and none lands over another |

## `FS-070` A Tmpfs gives each directory it makes an identity of its own

| Attribute | Value |
| --- | --- |
| relates | `RT-117` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs holding a directory |
| When | the directory moves, and another is made at its old path |
| Then | the moved directory keeps its identity, and the new one has another |

## `FS-071` A Bind reports the identity its host gives a path

| Attribute | Value |
| --- | --- |
| relates | `RT-117` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a host directory |
| When | a path beneath it is asked for its metadata |
| Then | the metadata carries the device and inode numbers the host reports |

## `FS-072` An Overlay keeps a directory's identity when a write copies it up

| Attribute | Value |
| --- | --- |
| relates | `RT-117` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose directory stands only in a lower Layer |
| When | a file is made inside it, copying the directory up |
| Then | the directory keeps the identity it had before |

## `FS-073` An Overlay names a directory alike whether a link at its end is followed

| Attribute | Value |
| --- | --- |
| refines | `FS-072` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose directory stands in two Layers |
| When | the directory is looked up following a link at its end, and without |
| Then | both lookups report the same identity |

## `FS-078` An Overlay shows a directory over a lower Layer's file on its path

| Attribute | Value |
| --- | --- |
| relates | `FS-057` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper Layer holds `dir/sub`, over a Layer holding a file `dir` |
| When | `dir/sub` is looked up through the Overlay |
| Then | it reads as a directory, as its files open |

## `FS-080` An Overlay rename answers not found for a file its Layer loses

| Attribute | Value |
| --- | --- |
| relates | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay over a Layer whose file is gone after its first lookup |
| When | the file is renamed through the Overlay |
| Then | the rename answers not found |

## `FS-081` A Bind spells a name it matches exactly as given

| Step | Statement |
| --- | --- |
| Given | a Bind over a host directory holding `dir/file` |
| When | `file`, and a name `dir` lacks, are looked up in `dir` |
| Then | each comes back as given |

## `FS-082` A Bind spells a name as a folding host stores it

| Attribute | Value |
| --- | --- |
| refines | `FS-081` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a macOS host directory folding case and Unicode form |
| When | names are looked up in another case and form |
| Then | each name it holds comes back as the host stores it |

## `FS-083` An Overlay spells a name as the Layer showing it stores it

| Attribute | Value |
| --- | --- |
| refines | `FS-081` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer folds case and stores names in lower case |
| When | names it shows, and a new name beside them, are looked up in upper case |
| Then | the names it holds come back in lower case, and the new name as given |

## `FS-084` A Bind spells a name as a folding Linux filesystem lists it

| Attribute | Value |
| --- | --- |
| refines | `FS-081` |
| unverifiable | a Linux filesystem that folds names, such as vfat, needs root to mount |

| Step | Statement |
| --- | --- |
| Given | a Bind over a Linux host directory whose filesystem folds names |
| When | a name is looked up in another case |
| Then | the name comes back as the directory's listing names it |

## `FS-085` A Filesystem without a device of its own takes one no other names

| Attribute | Value |
| --- | --- |
| relates | `FS-070`, `FS-071` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs, and two device numbers taken for Filesystems without one |
| When | their device numbers are compared, with each other and with a host's |
| Then | each differs from the others, and none is one a host reports |

## `FS-086` A directory opened from a Bind keeps its inode from the next one made

| Attribute | Value |
| --- | --- |
| relates | `FS-071` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a Linux host reusing inode numbers, with a directory opened from it |
| When | the directory is removed and another made at its path |
| Then | the new directory takes another inode number |

## `FS-087` A Tmpfs tried with a path through `..` answers why

| Attribute | Value |
| --- | --- |
| refines | `FS-067` |

| Step | Statement |
| --- | --- |
| Given | a list naming a path through `..` |
| When | a Tmpfs is tried with it |
| Then | the trial answers the error naming that path |

## `FS-090` A Bind opens only a file or a directory

| Attribute | Value |
| --- | --- |
| relates | `FS-028` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a FIFO, and one over a host directory holding a device |
| When | the FIFO and the device are opened |
| Then | each open is refused as permission denied, without waiting |

## `FS-091` A Bind reports a FIFO as one

| Attribute | Value |
| --- | --- |
| refines | `FS-090` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a FIFO |
| When | the FIFO is looked up and listed |
| Then | each answers a FIFO |

## `FS-092` An Overlay neither copies up nor moves a FIFO below it

| Attribute | Value |
| --- | --- |
| refines | `FS-090` |
| relates | `FS-051` |

| Step | Statement |
| --- | --- |
| Given | an Overlay over a lower Bind holding a FIFO |
| When | the FIFO is written or renamed through the Overlay |
| Then | the write is refused as permission denied, the rename as crossing devices |

## `FS-094` A Tmpfs holds each entry under its own name

| Attribute | Value |
| --- | --- |
| refines | `FS-030` |
| relates | `FS-022` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs holding a file in a directory |
| When | the directory is moved into a new directory of its name, many times over |
| Then | each entry still holds only its own name, however deep it lies |

## `FS-095` An Overlay replaces neither a FIFO nor a directory with the other

| Attribute | Value |
| --- | --- |
| refines | `FS-092` |
| relates | `FS-133` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a FIFO and a directory, its upper a directory |
| When | the FIFO is renamed onto the lower directory, and the upper directory onto the FIFO |
| Then | the first is refused as a directory, the second as no directory, and both stay |

## `FS-096` A write of no bytes leaves a Tmpfs file as it was

| Attribute | Value |
| --- | --- |
| relates | `FS-022` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs holding an empty file |
| When | no bytes are written at an offset past its end |
| Then | the write answers zero, and the file stays empty, as Linux pwrite does |

## `FS-099` A Bind opens no link as a directory

| Attribute | Value |
| --- | --- |
| relates | `FS-047` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a link to a directory |
| When | the link is opened as a directory |
| Then | the open is a link loop, since the runtime follows a link itself |

## `FS-100` An Overlay opens no link as a directory

| Attribute | Value |
| --- | --- |
| relates | `FS-099` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose Bind Layer holds a link to a directory |
| When | the link is opened as a directory, and read |
| Then | the open is a link loop, and the read answers where it points |

## `FS-101` A file opened to read before a copy up reads the copy

| Attribute | Value |
| --- | --- |
| refines | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer's file is open to read |
| When | another open writes the file, copying it up |
| Then | the open file reads what the copy holds |

## `FS-102` A file opened to read before a rename reads the moved copy

| Attribute | Value |
| --- | --- |
| relates | `FS-101` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer's file is open to read |
| When | the file is renamed and the moved copy is written |
| Then | the open file reads what the moved copy holds |

## `FS-103` A file open to read keeps what it held once removed

| Attribute | Value |
| --- | --- |
| relates | `FS-101` |

| Step | Statement |
| --- | --- |
| Given | an Overlay file open to read after a write copied it up |
| When | the file is removed, and a new file at its path is renamed away |
| Then | the open file still reads what it held |

## `FS-105` A directory opened from a Tmpfs follows it when it moves

| Attribute | Value |
| --- | --- |
| relates | `FS-070` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs directory opened as an Inode |
| When | the directory is renamed, and a file is made through the opened one |
| Then | the file stands beneath the directory's new path |

## `FS-106` A Tmpfs directory removed while opened makes nothing more

| Attribute | Value |
| --- | --- |
| relates | `FS-105` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs directory opened as an Inode |
| When | the directory is removed, then made into, listed, and looked up through the opened one |
| Then | the make is not found, the listing is empty, and the lookup finds a directory |

## `FS-107` A Tmpfs directory never moves beneath itself

| Attribute | Value |
| --- | --- |
| relates | `FS-094` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs directory, and a directory beneath it opened as an Inode |
| When | the outer directory is renamed into the opened one |
| Then | the rename answers invalid input, and both stay where they were |

## `FS-108` A directory opened from a Bind follows it when the host moves it

| Attribute | Value |
| --- | --- |
| relates | `FS-105` |

| Step | Statement |
| --- | --- |
| Given | a Bind's host directory opened as an Inode |
| When | the host renames the directory, and a file is made through the opened one |
| Then | the file stands beneath the directory's new host path |

## `FS-109` A rename into a directory of another Filesystem crosses devices

| Attribute | Value |
| --- | --- |
| relates | `FS-133` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs holding a file, and a directory of another Tmpfs |
| When | the file is renamed into that directory |
| Then | the rename answers crossing devices, and the file stays |

## `FS-110` A directory opened from an Overlay follows it when it moves

| Attribute | Value |
| --- | --- |
| relates | `FS-105` |

| Step | Statement |
| --- | --- |
| Given | an Overlay directory, and one beneath it, each opened as an Inode |
| When | the outer directory is renamed through the Overlay, and files are made through both |
| Then | each file stands beneath the outer directory's new path |

## `FS-111` An Overlay directory removed while opened makes nothing more

| Attribute | Value |
| --- | --- |
| relates | `FS-106` |

| Step | Statement |
| --- | --- |
| Given | an Overlay directory opened as an Inode |
| When | the directory is removed and another made at its path, then made into and listed |
| Then | the make is not found, the listing is empty, and the new directory stays empty |

## `FS-112` An Overlay directory keeps its Layer's directory through a change outside the Overlay

| Attribute | Value |
| --- | --- |
| relates | `FS-110` |

| Step | Statement |
| --- | --- |
| Given | an Overlay directory opened as an Inode |
| When | its Layer moves the directory away and makes another in its place, outside the Overlay |
| Then | a read through the opened directory reads the directory it opened |

## `FS-113` A lower Layer's link beneath an upper directory is not merged

| Attribute | Value |
| --- | --- |
| relates | `FS-100` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper Layer holds a directory where a lower Layer holds a link to a directory |
| When | a name the link's target holds is looked up beneath the directory, which is also listed |
| Then | the lookup answers not found, and the listing is empty |

## `FS-114` A Bind reads where a link points

| Attribute | Value |
| --- | --- |
| relates | `FS-047` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a link and a directory |
| When | each is read as a link |
| Then | the link answers where it points as stored, and the directory is invalid input |

## `FS-115` A Tmpfs keeps a file's times as a tmpfs mounted noatime does

| Attribute | Value |
| --- | --- |
| relates | `FS-001` |

| Step | Statement |
| --- | --- |
| Given | a file made in a Tmpfs |
| When | it is read, and later written |
| Then | its access time stays, and its other two times move to the write |

## `FS-116` A Tmpfs counts a directory's names as a tmpfs does

| Attribute | Value |
| --- | --- |
| relates | `FS-070` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs directory holding a file and two directories |
| When | the directory and the file are read |
| Then | the directory counts four names, and the file one |

## `FS-117` An Overlay reports a merged directory as overlayfs does

| Attribute | Value |
| --- | --- |
| refines | `FS-072` |

| Step | Statement |
| --- | --- |
| Given | a directory two Layers of an Overlay hold, written last in the upper |
| When | the Overlay reads it |
| Then | it counts one name and reports the upper Layer's times |

## `FS-119` A copy up through one Overlay directory is seen through another

| Attribute | Value |
| --- | --- |
| relates | `FS-072` |

| Step | Statement |
| --- | --- |
| Given | a directory only a lower Layer holds, opened twice beneath an Overlay |
| When | a file is written through the first, copying the directory up |
| Then | a read through the second reads the file |

## `FS-120` A write through a moved Overlay directory lands where it went

| Attribute | Value |
| --- | --- |
| refines | `FS-110` |

| Step | Statement |
| --- | --- |
| Given | a directory opened beneath an Overlay, only the upper holding it |
| When | the directory is moved through the Overlay, then written into through the one opened |
| Then | the file lands where the directory moved |

## `FS-122` An Overlay walks a directory one Layer shows without its stat

| Attribute | Value |
| --- | --- |
| refines | `FS-008` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer alone holds `top/dir/file`, yet answers no stat of `dir` |
| When | `top/dir/file` is read through the Overlay |
| Then | it reads the file's content |

## `FS-123` An Overlay refuses an upper that is no Tmpfs

| Attribute | Value |
| --- | --- |
| refines | `FS-015` |

| Step | Statement |
| --- | --- |
| Given | a Bind and a Tmpfs |
| When | an Overlay is built with the Bind as its upper over the Tmpfs |
| Then | it is refused as invalid input |

## `FS-124` An Overlay without an upper needs two lower Layers

| Attribute | Value |
| --- | --- |
| refines | `FS-021` |

| Step | Statement |
| --- | --- |
| Given | one Tmpfs |
| When | an Overlay is built with it as its only Layer |
| Then | it is refused as invalid input |

## `FS-125` An Overlay needs a lower Layer

| Attribute | Value |
| --- | --- |
| refines | `FS-008` |

| Step | Statement |
| --- | --- |
| Given | one Tmpfs |
| When | an Overlay is built with it as its upper and no lower Layer |
| Then | it is refused as invalid input |

## `FS-126` An Overlay stacks at most two deep

| Attribute | Value |
| --- | --- |
| refines | `FS-008` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer is an Overlay |
| When | another Overlay is built over it |
| Then | it is refused as invalid input |

## `FS-127` An Overlay takes at most 500 lower Layers

| Attribute | Value |
| --- | --- |
| refines | `FS-008` |

| Step | Statement |
| --- | --- |
| Given | 501 Tmpfs |
| When | an Overlay is built over all of them |
| Then | it is refused as invalid input |

## `FS-128` An Overlay keeps its changes in its Tmpfs's `upper`

| Attribute | Value |
| --- | --- |
| refines | `FS-015` |

| Step | Statement |
| --- | --- |
| Given | an Overlay over a Tmpfs |
| When | a lower file is changed and then removed through the Overlay |
| Then | the Tmpfs holds only `upper` and an empty `work` |

## `FS-129` A copy up keeps the lower file's times

| Attribute | Value |
| --- | --- |
| refines | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a file |
| When | the file is opened to write through the Overlay, and nothing is written |
| Then | it reports the lower file's modified time |

## `FS-130` A copy up leaves its directory's times as they were

| Attribute | Value |
| --- | --- |
| refines | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper holds a directory a lower Layer fills |
| When | another lower file there is copied up |
| Then | the directory reports the modified time it had |

## `FS-131` An Overlay and a Mount of its upper never wait on each other

| Attribute | Value |
| --- | --- |
| relates | `FS-037` |

| Step | Statement |
| --- | --- |
| Given | an Overlay, and its upper Tmpfs mounted on its own |
| When | a file moves up one directory through the Overlay, and that directory is removed through the other Mount |
| Then | each call returns |

## `FS-132` A removal through an Overlay waits for a change in that directory

| Attribute | Value |
| --- | --- |
| refines | `FS-037` |

| Step | Statement |
| --- | --- |
| Given | an Overlay, and its upper Tmpfs mounted on its own |
| When | an empty directory is removed through the Overlay, and a directory is made in it through the other Mount |
| Then | a directory made stays |

## `FS-133` A Tmpfs replaces only what rename(2) lets a move replace

| Attribute | Value |
| --- | --- |
| relates | `RT-093` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs holding a file, an empty directory, and a directory holding a file |
| When | the file moves onto each directory, and each directory onto the file and onto the other |
| Then | each is refused as EISDIR, ENOTDIR, or ENOTEMPTY, and nothing moves |

## `FS-134` A directory removed through an Overlay leaves nothing in `work`

| Attribute | Value |
| --- | --- |
| refines | `FS-128` |

| Step | Statement |
| --- | --- |
| Given | an Overlay over a Tmpfs, its lower Layer holding a directory with one file |
| When | the file and then the directory are removed through the Overlay |
| Then | the directory is gone, and the Tmpfs's `work` is empty |

## `FS-135` A directory a Bind's host remakes leaves the moved one's descriptor alive

| Attribute | Value |
| --- | --- |
| relates | `RT-149`, `RT-159` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a directory it opened beneath a Bind Mount |
| When | the host moves it away and makes another at its path, and the guest removes the new one |
| Then | a make through the descriptor lands in the moved directory |

## `FS-136` A walk through a directory a Bind's host moved reaches nothing a Policy refuses

| Attribute | Value |
| --- | --- |
| relates | `FS-135`, `RT-150` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a directory beneath another, beneath a Bind Mount with a Policy |
| When | the host moves the outer one beneath a refused path, and the guest opens a file at the old path |
| Then | the open answers ENOENT |

## `FS-137` A Tmpfs sizes a directory as a tmpfs does

| Attribute | Value |
| --- | --- |
| relates | `FS-116` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs directory holding two entries, and an empty one |
| When | the two directories are read |
| Then | the first reports a size of 80, and the empty one 40 |

## `FS-138` A Bind reports the size its host gives a directory

| Attribute | Value |
| --- | --- |
| relates | `FS-005` |

| Step | Statement |
| --- | --- |
| Given | a host directory beneath a Bind |
| When | the directory is read through the Bind |
| Then | it reports the size the host's own stat reports |

## `FS-139` An Overlay takes afresh a name its Layer no longer holds

| Attribute | Value |
| --- | --- |
| relates | `FS-136` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a directory open through an Overlay over a Bind |
| When | the host replaces the directory with another holding a file, and the guest reads that file |
| Then | the read answers what the host wrote |

## `FS-140` A file with nothing to flush syncs

| Step | Statement |
| --- | --- |
| Given | a Tmpfs file, and an Overlay's file open to read from a Tmpfs Layer |
| When | each file is synced |
| Then | each sync succeeds |

## `FS-141` A file removed while open still reports itself

| Step | Statement |
| --- | --- |
| Given | a guest holding a five byte file open on a Tmpfs, a Bind, and an Overlay |
| When | the guest removes each file's name and asks the size of what it holds |
| Then | each answers 5, and each still reads its bytes |

## `FS-142` A file removed while open can still be sized

| Step | Statement |
| --- | --- |
| Given | a guest holding a five byte file open to write on a Tmpfs, a Bind, and an Overlay |
| When | the guest removes each file's name and sets what it holds to two bytes |
| Then | each answers that it holds two bytes |

## `FS-143` A file on the same name as one removed while open is its own

| Attribute | Value |
| --- | --- |
| relates | `FS-141` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a file open on a Bind, whose host then replaces it with a longer one |
| When | the guest asks the size of the path, and of what it holds |
| Then | the path answers the longer size, and what it holds its own |

## `FS-144` A Bind reports the kind its host gives a special file

| Attribute | Value |
| --- | --- |
| relates | `FS-091` |

| Step | Statement |
| --- | --- |
| Given | a Bind on a unix host holding a socket, and one over a directory holding a device |
| When | each is looked up |
| Then | the socket answers a socket, and the device a character device |

## `FS-145` A Tmpfs goes however deep its directories stand

| Attribute | Value |
| --- | --- |
| relates | `FS-091` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs whose directories stand far deeper than a path reaches, as moves can stack them |
| When | nothing holds it any more, on a thread with a small stack |
| Then | it goes, and the thread still runs |

## `FS-146` A change copies up however deep it lands

| Attribute | Value |
| --- | --- |
| relates | `FS-145` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a directory as deep as a path reaches |
| When | the guest makes an entry in it, on a thread with a small stack |
| Then | every directory above is copied up, and the thread still runs |

## `FS-147` A time set through an Overlay leaves its lower Layer as it was

| Attribute | Value |
| --- | --- |
| refines | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer would keep a time it is asked to |
| When | the guest sets a time on a file only that Layer holds |
| Then | the file is copied up, and the lower Layer is not asked |

## `FS-148` An Overlay refuses one instance as two Layers

| Attribute | Value |
| --- | --- |
| refines | `FS-015` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs instance |
| When | an Overlay is built with it as two of its Layers |
| Then | it is refused as invalid input, as overlayfs refuses overlapping layers |

## `FS-149` A Tmpfs file cut short lets go of what it held

| Attribute | Value |
| --- | --- |
| refines | `FS-022` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs file holding many bytes |
| When | it is truncated |
| Then | the host's memory for what was cut goes with it, so repeating this stays within the Tmpfs's size |

## `FS-150` A Tmpfs file past its limit can still shrink

| Attribute | Value |
| --- | --- |
| relates | `FS-149` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs seeded past its size |
| When | a file in it is truncated to a smaller size |
| Then | it succeeds, as only what takes more room is refused |

## `FS-151` The Binds of a process keep a bounded number of host directories open for walks

| Attribute | Value |
| --- | --- |
| relates | `FS-122` |

| Step | Statement |
| --- | --- |
| Given | several Binds, each over directories nested or listed far past the bound |
| When | a guest reads a file in each of them |
| Then | every read lands, and the process keeps at most 64 of those directories open, whatever invocation walked to them |

## `FS-152` A directory held open keeps its host directory past the bound

| Attribute | Value |
| --- | --- |
| refines | `FS-151` |
| relates | `RT-121` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a Bind's directory open to read, and walks past the bound since |
| When | the host moves that directory |
| Then | a call through the descriptor still reaches the directory it opened |

## `FS-153` A Bind on Windows refuses a name Windows reads as another

| Attribute | Value |
| --- | --- |
| refines | `FS-029` |
| relates | `RT-120` |

| Step | Statement |
| --- | --- |
| Given | a Bind on Windows |
| When | a guest names a stream, a device, a wildcard, or a name ending in a dot or a space |
| Then | the call is refused as invalid input, and a Policy judges no other spelling of an entry |

## `FS-154` A Tmpfs answers a name past `NAME_MAX` as too long

| Attribute | Value |
| --- | --- |
| relates | `FL-013` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs |
| When | a name of `NAME_MAX` bytes is made, and one past it looked up |
| Then | the first lands, and the second answers ENAMETOOLONG |

## `FS-155` A truncating open through an Overlay copies up none of the bytes

| Attribute | Value |
| --- | --- |
| refines | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a file bigger than its upper holds |
| When | the guest opens the file with `O_TRUNC` |
| Then | the open lands on an empty file, and the lower Layer keeps its bytes |

## `FS-156` A Bind opens only the entry a call judged

| Attribute | Value |
| --- | --- |
| relates | `RT-120`, `RT-211` |

| Step | Statement |
| --- | --- |
| Given | a Mount with a Policy, and another writer replacing a file after the Policy judged it |
| When | the open reaches the Filesystem |
| Then | it answers ENOENT rather than open what stands there now |

## `FS-157` A file opened as a copy up lands reads the copy

| Attribute | Value |
| --- | --- |
| refines | `FS-009` |

| Step | Statement |
| --- | --- |
| Given | an Overlay file being opened to read from a lower Layer |
| When | a write copies it up before the open returns |
| Then | a read through that file reads the copy |

## `FS-158` A time set on a file whose name was taken leaves its lower Layer

| Attribute | Value |
| --- | --- |
| refines | `FS-147` |

| Step | Statement |
| --- | --- |
| Given | a held file of a lower Layer, removed through an Overlay, whose name another file took |
| When | a time is set through the held file |
| Then | the call answers EEXIST, and the lower Layer is not asked |

## `FS-159` A whiteout in a directory one Layer shows names nothing

| Attribute | Value |
| --- | --- |
| refines | `FS-019` |

| Step | Statement |
| --- | --- |
| Given | an Overlay holding, as a lower Layer, an earlier Overlay's upper with a whiteout in it |
| When | the guest stats that name, in a directory only that Layer shows |
| Then | it answers ENOENT, as the listing shows nothing there |

## `FS-160` A lower directory answers that it cannot move before its target is read

| Attribute | Value |
| --- | --- |
| refines | `FS-043` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a directory, and another holding entries |
| When | the first is renamed onto the second |
| Then | the rename answers EXDEV rather than ENOTEMPTY |

## `FS-161` A name kept for the next walk reaches nothing a host moved out

| Attribute | Value |
| --- | --- |
| relates | `FS-136`, `RT-216` |

| Step | Statement |
| --- | --- |
| Given | a Bind whose walk left a name kept, with nothing holding it |
| When | the host moves that directory out of the Mount, and the guest opens a file through the name |
| Then | the open answers ENOENT |

## `FS-162` A time set on a special file below an Overlay opens nothing

| Attribute | Value |
| --- | --- |
| refines | `FS-092` |
| relates | `FS-147` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a FIFO |
| When | a time is set on the FIFO through the Overlay |
| Then | the call answers EACCES, and the lower Layer opens nothing |

## `FS-163` A Filesystem taking no rename flag refuses one

| Attribute | Value |
| --- | --- |
| relates | `RT-175` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a file |
| When | a rename of the file asks for a flag |
| Then | the call answers EINVAL and the file stays |

## `FS-164` A directory emptied for its removal stays empty should the removal fail

| Attribute | Value |
| --- | --- |
| refines | `FS-016` |

| Step | Statement |
| --- | --- |
| Given | an Overlay directory holding only whiteouts over what a lower Layer shows |
| When | the upper's directory is replaced by an empty one and nothing further lands |
| Then | the next walk finds it, and lists it empty |

## `FS-165` A directory found stands for the Layers it was found in

| Attribute | Value |
| --- | --- |
| relates | `FS-136` |

| Step | Statement |
| --- | --- |
| Given | an Overlay directory the runtime found, not yet entered |
| When | the lower Layer's directory is replaced behind the view, and the directory is listed |
| Then | the listing shows the Layer's directory it was found in |

## `FS-166` A directory that cannot open answers why

| Attribute | Value |
| --- | --- |
| relates | `RT-218` |

| Step | Statement |
| --- | --- |
| Given | a directory the runtime found, which its Filesystem or an Overlay's Layer then cannot open |
| When | the directory is opened |
| Then | the open answers what that open answered, as Linux's opens answer what `f_op->open` answered |

## `FS-167` A directory the host replaced is not walked to in its place

| Attribute | Value |
| --- | --- |
| relates | `FS-136`, `FS-156` |

| Step | Statement |
| --- | --- |
| Given | a Bind directory the runtime found, not yet opened on the host |
| When | the host moves it away and makes another at its name, and the runtime asks about it |
| Then | the call answers ENOENT rather than what stands there now |

## `FS-168` A Tmpfs exchange leaves both files named

| Attribute | Value |
| --- | --- |
| relates | `FS-163` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs holding two files |
| When | a rename exchanges them |
| Then | each stands at the other's name and reports one name |

## `FS-169` An Overlay with no upper refuses a change before what stands answers

| Attribute | Value |
| --- | --- |
| refines | `FS-021` |

| Step | Statement |
| --- | --- |
| Given | an Overlay of two lower Layers and no upper, on a Mount allowing writes |
| When | a call renames a file onto itself or removes any name |
| Then | each call answers EROFS |

## `FS-170` A lower Layer's hard links are two entries beneath an upper

| Attribute | Value |
| --- | --- |
| relates | `FS-162` |

| Step | Statement |
| --- | --- |
| Given | an Overlay over a Bind holding one file at two names, under an upper |
| When | one name is written and then moved onto the other |
| Then | only the new name stands, holding what was written |

## `FS-171` A Bind's root syncs

| Attribute | Value |
| --- | --- |
| relates | `RF-036` |

| Step | Statement |
| --- | --- |
| Given | a Bind of a host directory |
| When | its root is synced |
| Then | the sync succeeds |

## `FS-172` A directory a host lets be searched reports itself

| Attribute | Value |
| --- | --- |
| relates | `FS-151` |

| Step | Statement |
| --- | --- |
| Given | a Bind on Linux holding a directory the process may only search |
| When | the directory's path is stated |
| Then | the stat reports a directory |

## `FS-173` A removed directory something holds keeps its inode

| Attribute | Value |
| --- | --- |
| refines | `FS-034` |
| relates | `FS-032` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs with no inode left, and a directory open that was removed |
| When | a directory is made, while it is open and once it closes |
| Then | the first answers ENOSPC and the second succeeds |

## `FS-174` A name too long for a lower Layer lands in the upper

| Attribute | Value |
| --- | --- |
| relates | `FS-165` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer answers ENAMETOOLONG for a name |
| When | a directory is made at the name |
| Then | the directory stands in the upper |

## `FS-175` A rename onto an empty upper directory builds no replacement

| Attribute | Value |
| --- | --- |
| relates | `FS-164` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper has no inode left, holding two empty directories |
| When | one is renamed onto the other |
| Then | the rename lands |

## `FS-176` A merged directory reports its topmost Layer under the lower's identity

| Attribute | Value |
| --- | --- |
| refines | `FS-117` |
| relates | `FS-073` |

| Step | Statement |
| --- | --- |
| Given | a directory an Overlay's upper and lower Layer both show |
| When | the directory is stated through the Overlay |
| Then | it reports the lower's identity, one name, and the upper directory's size |

## `FS-177` A moved file moves only its changed time

| Attribute | Value |
| --- | --- |
| relates | `FS-168` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs holding a file |
| When | the file is renamed |
| Then | its changed time moves and its modified time stays |

## `FS-178` A removed directory something holds counts no name

| Attribute | Value |
| --- | --- |
| refines | `FS-116` |
| relates | `FS-173` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs directory held open that was removed or replaced by a move |
| When | the directory is stated |
| Then | it counts no name |

## `FS-179` A held file of a directory made again stays out of it

| Attribute | Value |
| --- | --- |
| refines | `FS-158` |

| Step | Statement |
| --- | --- |
| Given | a held file of a lower Layer, whose directory an Overlay removed and made again |
| When | a time is set through the held file |
| Then | the call answers ENOENT, and the view shows no file at that name |

## `FS-180` A file copied up as its name is removed stays a file

| Attribute | Value |
| --- | --- |
| relates | `FS-162` |

| Step | Statement |
| --- | --- |
| Given | a file of a lower Layer |
| When | a Thread opens it to write through an Overlay as another removes it |
| Then | a descriptor the open makes reports a file |

## `FS-181` A directory two files copy up at once takes both

| Attribute | Value |
| --- | --- |
| relates | `FS-162` |

| Step | Statement |
| --- | --- |
| Given | two files of one directory only a lower Layer holds |
| When | two Threads open them to write through an Overlay at once |
| Then | both opens succeed |

## `FS-182` A file removed as it is copied up goes

| Attribute | Value |
| --- | --- |
| relates | `FS-180` |

| Step | Statement |
| --- | --- |
| Given | a file of a lower Layer |
| When | a Thread removes it through an Overlay as another opens it to write |
| Then | the removal succeeds |

## `FS-183` An Overlay answers a name past `NAME_MAX` before it copies anything up

| Attribute | Value |
| --- | --- |
| relates | `FS-154` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer holds a directory |
| When | a caller looks up or makes a name past `NAME_MAX` in that directory |
| Then | each call answers ENAMETOOLONG, and the directory is not copied up |

## `FS-184` An Overlay asks each Layer once for a name

| Attribute | Value |
| --- | --- |
| relates | `RT-223` |

| Step | Statement |
| --- | --- |
| Given | an Overlay over a lower Layer |
| When | a caller looks up a name, whether or not that Layer holds it |
| Then | that Layer is asked about the name once |

## `FS-185` A built-in Filesystem keeps the times a caller sets

| Attribute | Value |
| --- | --- |
| relates | `RT-186` |

| Step | Statement |
| --- | --- |
| Given | a file and a directory of a Tmpfs, a Bind, and an Overlay |
| When | a caller sets the modified time of each |
| Then | a stat reports that time, and a Bind's host entry holds it |

## `FS-186` A directory time set through an Overlay leaves its lower Layer

| Attribute | Value |
| --- | --- |
| refines | `FS-147` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer alone holds a directory |
| When | a caller sets the directory's modified time |
| Then | a stat reports that time, and the lower Layer's directory stays as it was |

## `FS-187` A link keeps its own times

| Attribute | Value |
| --- | --- |
| relates | `FS-185` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a link |
| When | a caller sets the link's times, following no link |
| Then | the call answers ENOTSUP |

## `FS-188` A time set through a descriptor reaches the file it holds

| Attribute | Value |
| --- | --- |
| refines | `FS-185` |

| Step | Statement |
| --- | --- |
| Given | a Bind's file held open, whose name another host file took |
| When | a caller sets the modified time through the descriptor |
| Then | the held file takes the time, and the other stays as it was |

## `FS-189` A directory the host lets no one read refuses an open to read

| Attribute | Value |
| --- | --- |
| relates | `FS-172`, `RT-235` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a directory beneath its root that the host lets no one read |
| When | a caller opens the directory to read |
| Then | the open answers EACCES |

## `FS-190` A Bind reaches a directory past what the host takes in one call

| Attribute | Value |
| --- | --- |
| relates | `FS-151` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a directory farther beneath a held one than the host's path limit |
| When | a walk reaches that directory, none between them held |
| Then | the walk reaches it |

## `FS-191` A name a move carries out as it is opened answers ENOENT

| Attribute | Value |
| --- | --- |
| relates | `FS-190` |

| Step | Statement |
| --- | --- |
| Given | a Bind opening a name in a directory while a move carries that name out of it |
| When | the host refuses the open as leading out of the directory |
| Then | the call answers ENOENT, as nothing stands at the name |

## `FS-192` A Tmpfs keeps no name nothing holds

| Attribute | Value |
| --- | --- |
| relates | `RT-216` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs holding a file, with nothing holding its name between two calls |
| When | both calls name it |
| Then | it is looked up each time |

## `FS-193` A name a Bind kept as absent shows what its host made there

| Attribute | Value |
| --- | --- |
| relates | `FS-161`, `RT-245` |

| Step | Statement |
| --- | --- |
| Given | a Bind whose walk found nothing at a name, with nothing holding the name |
| When | the host makes a file there, and the guest stats the name |
| Then | the stat finds the file |

## `FS-194` A directory a Bind made at a name kept as absent is found

| Attribute | Value |
| --- | --- |
| relates | `RT-245` |

| Step | Statement |
| --- | --- |
| Given | a Bind whose walk found nothing at a name |
| When | the guest makes a directory there, and stats the name |
| Then | the stat finds the directory |

## `FS-195` A Tmpfs listing goes on from a position each name keeps

| Attribute | Value |
| --- | --- |
| relates | `RT-182` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs directory a caller began to list, stopping after one name |
| When | that name and one it has not reached are removed, another is made, and the caller lists on |
| Then | the listing repeats nothing, skips nothing that still stands, and holds the new name |

## `FS-196` A directory of each built-in Filesystem answers its read as a directory

| Step | Statement |
| --- | --- |
| Given | a directory of a Tmpfs, a Bind, or an Overlay, opened to read |
| When | a caller reads from it |
| Then | the read answers EISDIR |

## `FS-197` An Overlay with no upper changes none of its lower Layers

| Attribute | Value |
| --- | --- |
| relates | `FS-169` |

| Step | Statement |
| --- | --- |
| Given | an Overlay with lower Layers and no upper |
| When | a change reaches it past the read-only answer of its super block |
| Then | the change answers EROFS, and the Layers hold what they held |

## `FS-198` A call through an Overlay asks a security module of the view alone

| Attribute | Value |
| --- | --- |
| relates | `RT-255` |

| Step | Statement |
| --- | --- |
| Given | an Overlay, and a security module recording the directories it is asked to let change |
| When | a call makes a name through the Overlay |
| Then | the module is asked of the view's directory, and of no directory of a Layer |

## `FS-199` Times set to now read the one moment the change lands

| Attribute | Value |
| --- | --- |
| refines | `FS-185` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs file |
| When | a caller sets both its times to now |
| Then | a stat reports both, and its changed time, as one moment |

## `FS-200` A Bind of a directory the host lets no one read is refused

| Attribute | Value |
| --- | --- |
| refines | `FS-189` |

| Step | Statement |
| --- | --- |
| Given | a host directory the host lets no one read |
| When | a caller makes a Bind of it |
| Then | the Bind is refused as permission denied, on every host alike |

## `FS-201` A moved Tmpfs entry keeps its names through the move

| Attribute | Value |
| --- | --- |
| refines | `FS-177` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs file a caller holds open, which another thread keeps moving |
| When | the caller stats the file it holds |
| Then | every stat reports the file with a name, as a move removes none |

## `FS-202` A name beneath a directory the host lets only be searched is refused

| Attribute | Value |
| --- | --- |
| refines | `FS-172` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a directory the process may only search, and a file in it |
| When | the file's path is stated, run as a user the host holds to the mode |
| Then | the stat answers EACCES, as a Bind reads the directory to learn how the name is spelled |

## `FS-203` An Overlay reads a whiteout only from a Tmpfs

| Attribute | Value |
| --- | --- |
| refines | `FS-019` |
| relates | `FS-123` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer is no Tmpfs and reports a character device at a name |
| When | the directory holding it is listed through the Overlay |
| Then | the name is listed, as only the Overlay writes whiteouts, and only into a Tmpfs |

## `FS-204` An upper changed beside its Overlay still answers

| Attribute | Value |
| --- | --- |
| relates | `FS-123` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose upper another Mount also holds |
| When | that Mount moves a directory of the upper, and a rename through the Overlay follows |
| Then | the rename answers, whatever it finds, as the view is undefined once its upper changes beside it |

## `FS-205` A rename to another spelling of one name changes nothing

| Attribute | Value |
| --- | --- |
| relates | `FS-084` |

| Step | Statement |
| --- | --- |
| Given | a Bind of a host that folds case, holding `a` |
| When | a caller renames `a` to `A` |
| Then | the rename succeeds and `a` keeps its spelling, as `vfs_rename` finds one entry |

## `FS-206` An Overlay asks a Layer's permission where overlayfs does

| Attribute | Value |
| --- | --- |
| relates | `RT-242`, `FS-198` |

| Step | Statement |
| --- | --- |
| Given | an Overlay over a Layer whose `permission` refuses |
| When | a call through the Overlay finds a name in that Layer, opens or lists its entry, or copies it up |
| Then | the call answers that refusal, as overlayfs asks `inode_permission` of the real inode |

## `FS-207` An exclusive Bind keeps the directory it found

| Attribute | Value |
| --- | --- |
| relates | `RF-040` |

| Step | Statement |
| --- | --- |
| Given | a Bind made exclusive, so only the guest changes its directory, and a directory a walk went through |
| When | the host moves another directory into that name |
| Then | a walk through the name still reaches the directory it found, as gVisor's exclusive mount skips revalidation |

## `FS-208` A Bind never opens an entry it refuses

| Attribute | Value |
| --- | --- |
| refines | `FS-090` |

| Step | Statement |
| --- | --- |
| Given | a Bind on a Linux host holding a FIFO, and a watch on its host directory |
| When | the FIFO is opened through the Bind |
| Then | it is refused as permission denied, and the watch reports no open. gVisor's directfs holds an entry by `O_PATH` |

## `FS-209` A Bind answers a host out of descriptors as too many open files

| Attribute | Value |
| --- | --- |
| refines | `FS-065` |
| relates | `NW-074` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a host directory |
| When | the host refuses an open because its process holds as many files as it may |
| Then | the open fails as too many open files, as a host socket's does, not as an unnamed failure |

## `FS-210` A Bind answers a host refusal by the errno it holds

| Attribute | Value |
| --- | --- |
| refines | `FS-065` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a Unix host directory |
| When | the host refuses a call with an errno that Rust's kind loses, as EPERM for a sticky directory |
| Then | the call fails under that errno's own name, as Linux answers it, not as permission denied or an unnamed failure |

## `FS-211` A Bind answers a Windows host file held without sharing as permission denied

| Attribute | Value |
| --- | --- |
| refines | `FS-065` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a Windows host directory |
| When | the host refuses a call because another process holds the file open without sharing it |
| Then | the call fails as permission denied, as wasmtime-wasi answers it, not as an unnamed failure |

## `FS-212` A Bind answers a host out of quota, links, or a busy program by name

| Attribute | Value |
| --- | --- |
| refines | `FS-065` |
| relates | `FL-080` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a Unix host directory |
| When | the host refuses a write past its quota, a link past a file's most, or a running program's write |
| Then | the call fails as EDQUOT, EMLINK, or ETXTBSY, as Linux answers it, not as an unnamed failure |

## `FS-213` A copy up stops between chunks once its run is to stop

| Attribute | Value |
| --- | --- |
| refines | `FS-046` |
| relates | `RT-267` |

| Step | Statement |
| --- | --- |
| Given | an Overlay over a lower file, in a run past its deadline or interrupted |
| When | the file is opened to write through the Overlay |
| Then | the copy up answers EINTR before its next chunk. The lower file still shows, as `ovl_copy_up_file` checks a fatal signal |

## `FS-214` A copy up takes the size the lower file reported

| Attribute | Value |
| --- | --- |
| refines | `FS-046` |

| Step | Statement |
| --- | --- |
| Given | a lower file that reads past the size its stat reported, or ends before it |
| When | the file is copied up |
| Then | the copy is that size, reading zeros past where the lower file ended, as `ovl_set_size` sets `stat.size` |

## `FS-215` A cleanup a run's end cuts short is finished by the Overlay's next change

| Attribute | Value |
| --- | --- |
| refines | `FS-128` |
| relates | `RT-267` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose workdir another call holds as a run's deadline passes during a cleanup |
| When | the Overlay builds its next change |
| Then | the cut-short entry is gone first, so it never keeps the upper's room past that change |

## `FS-216` A whiteout answers as an inode of its own

| Attribute | Value |
| --- | --- |
| refines | `FS-016` |
| relates | `FS-131` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs holding an Overlay's whiteout, mounted on its own |
| When | the whiteout is listed, stated, and given new times |
| Then | it is a character device 0:0 with one link and an inode number its listing shares. It keeps the times set on it, as `shmem_mknod` makes it |

## `FS-217` A host out of descriptors makes the directories Binds keep give way

| Attribute | Value |
| --- | --- |
| refines | `FS-151` |
| relates | `FS-209` |

| Step | Statement |
| --- | --- |
| Given | the directories Binds keep for walks, and a host process holding as many files as it may |
| When | a Bind opens a host file or directory, and the host refuses it as too many open files |
| Then | every kept directory is let go, and the open is tried once more and lands |

## `FS-218` An open refused again after the kept directories gave way answers the refusal

| Attribute | Value |
| --- | --- |
| refines | `FS-217` |

| Step | Statement |
| --- | --- |
| Given | a host process out of descriptors with nothing a Bind keeps to let go |
| When | a Bind opens a host file and the host refuses it again |
| Then | the open fails with the host's own refusal after that one more try, and nothing waits for room |

## `FS-219` Nothing is kept while a Bind gives way

| Attribute | Value |
| --- | --- |
| refines | `FS-217` |

| Step | Statement |
| --- | --- |
| Given | a Bind letting the kept directories go for an open the host refused |
| When | a walk keeps the directory it reached before that open is tried again |
| Then | the directory is not kept, so the room let go stays free for the open |

## `FS-220` A directory held open answers after the kept directories gave way

| Attribute | Value |
| --- | --- |
| refines | `FS-217` |
| relates | `FS-152` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a Bind's directory open, and reads in other directories that leave the host out of descriptors |
| When | the guest lists the directory it holds |
| Then | the listing answers, since a directory in use closes only once its last user lets it go |

## `FS-221` A Bind let go closes the directories its walks kept

| Attribute | Value |
| --- | --- |
| refines | `FS-151` |

| Step | Statement |
| --- | --- |
| Given | a Bind whose walks kept directories for the process |
| When | every holder of the Bind lets it go |
| Then | its root closes, and then each directory it kept, so none outlives the Bind |

## `FS-222` A forked child keeps none of the directories its parent's Binds kept

| Attribute | Value |
| --- | --- |
| refines | `FS-151` |

| Step | Statement |
| --- | --- |
| Given | directories a process's Binds kept, and a child that process forked |
| When | a Bind in the child asks for a kept directory |
| Then | the child finds none kept, and takes no lock or count of its parent's |

## `FS-223` A walk beneath a Bind needs the same host descriptors at any depth

| Attribute | Value |
| --- | --- |
| refines | `FS-217` |

| Step | Statement |
| --- | --- |
| Given | a host process with three descriptors free, and a Bind over a file 32 directories deep |
| When | a guest reads, creates, stats, lists, renames, or removes there |
| Then | each call lands |

## `FS-225` A Bind reaches the host directory standing where it was made

| Attribute | Value |
| --- | --- |
| relates | `FS-135` |

| Step | Statement |
| --- | --- |
| Given | a Bind made over a host directory, which the host then moves away and replaces with another |
| When | a guest reads a file through the Bind |
| Then | it reads the directory the Bind was made over, as the Bind opened it when made |

## `FS-226` A Bind made while the host is out of descriptors makes the kept directories give way

| Attribute | Value |
| --- | --- |
| refines | `FS-217` |

| Step | Statement |
| --- | --- |
| Given | directories other Binds keep, and a host process holding as many files as it may |
| When | the Host App makes a Bind |
| Then | the Bind is made, as the kept directories give way before its directory opens again |

## `FS-227` A Bind made while the host is out of descriptors collects garbage once

| Attribute | Value |
| --- | --- |
| refines | `FS-226` |

| Step | Statement |
| --- | --- |
| Given | a host process whose descriptors the Binds a Host App let go of still hold, garbage collection disabled or not |
| When | the Host App makes another Bind |
| Then | Ruby collects garbage once and the open is tried again, as `Dir.new` has it. Where Ruby collects nothing while disabled, as 3.3 does, it raises as `Dir.new` does |

## `FS-228` A Bind made in a callback while the host is out of descriptors completes

| Attribute | Value |
| --- | --- |
| refines | `FS-227` |

| Step | Statement |
| --- | --- |
| Given | a host process out of descriptors, and a Ruby Filesystem whose callback makes a Bind while a directory is locked |
| When | a guest call reaches that callback |
| Then | the call completes within its deadline, as collecting garbage takes no lock the call holds |

## `FS-229` A Bind made while the host is out of descriptors raises the host's refusal

| Attribute | Value |
| --- | --- |
| refines | `FS-226` |
| relates | `FS-209` |

| Step | Statement |
| --- | --- |
| Given | a host process holding as many files as it may, each still in use |
| When | the Host App makes a Bind |
| Then | it raises `Errno::EMFILE`, not an `ArgumentError`, since nothing is wrong with the path |

## `FS-231` A process about to fork lets go of the directories its Binds keep

| Attribute | Value |
| --- | --- |
| refines | `FS-222` |

| Step | Statement |
| --- | --- |
| Given | a process whose Binds keep directories for walks, and no run in progress |
| When | the process forks |
| Then | the child holds none of those directories, as the process lets them go once it holds new runs back |

## `FS-232` A listing stops before its next entry once its run is to stop

| Attribute | Value |
| --- | --- |
| relates | `FS-213` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs, a Bind, and an Overlay, each with a directory of three files, in a run past its deadline |
| When | each directory is listed |
| Then | the listing answers EINTR, as a filesystem's readdir looks at a fatal signal between entries |

## `FS-234` A copy up of a directory's ancestors stops between two once its run is to stop

| Attribute | Value |
| --- | --- |
| relates | `FS-213` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer alone holds `a/b`, in a run past its deadline |
| When | a file is made in `a/b` through the Overlay |
| Then | the call answers EINTR, and the upper holds no `a` |

## `FS-236` A Bind's walk stops between two names once its run is to stop

| Attribute | Value |
| --- | --- |
| relates | `FS-232` |

| Step | Statement |
| --- | --- |
| Given | a host directory `a/b/c`, in a run past its deadline |
| When | a Bind walks it a name at a time |
| Then | the walk answers EINTR before it opens `b` |

## `FS-237` A Bind's search for a spelling stops between entries once its run is to stop

| Attribute | Value |
| --- | --- |
| relates | `FS-232` |

| Step | Statement |
| --- | --- |
| Given | a host directory holding `a`, in a run past its deadline |
| When | a Bind lists it for how it spells `a` |
| Then | the search answers EINTR |

## `FS-238` A Tmpfs given neither a size nor inodes holds 1025 entries

| Attribute | Value |
| --- | --- |
| refines | `FS-031` |
| relates | `FS-023` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs created without a size or a count of inodes |
| When | 1025 files are created |
| Then | the first 1024 land beside the root and the last is refused as out of space |

## `FS-239` A Bind reads a Windows host link as a guest path

| Attribute | Value |
| --- | --- |
| refines | `FS-114` |

| Step | Statement |
| --- | --- |
| Given | a Bind over a Windows host directory holding a link whose target separates names with `\` |
| When | the link is read, with a relative target and with a target on a drive |
| Then | each `\` reads as `/`, and the drive's target reads as a path from `/` |

## `FS-240` A Bind removes a link to a directory as itself

| Attribute | Value |
| --- | --- |
| relates | `FS-050` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a link to a directory it also holds |
| When | the link is removed as a file |
| Then | the link is gone, and the directory and what it holds stay |

## `FS-241` A Bind moves a file onto a link to a directory in the link's place

| Attribute | Value |
| --- | --- |
| relates | `FS-240` |

| Step | Statement |
| --- | --- |
| Given | a Bind holding a file and a link to a directory it also holds |
| When | the file is renamed onto the link |
| Then | the file stands at the link's name, and the directory and what it holds stay |

## `FS-242` A Bind names no identity for a file its host gives no index

| Attribute | Value |
| --- | --- |
| relates | `FS-167`, `RT-434` |

| Step | Statement |
| --- | --- |
| Given | a Bind on a Windows volume naming a file by more than 64 bits, as ReFS may |
| When | the host answers every bit set for the file's index, a value Windows says to ignore |
| Then | the file reports no identity, rather than one every such file shares |

## `FS-243` A Bind keeps a directory it removes open no longer

| Attribute | Value |
| --- | --- |
| relates | `FS-221` |

| Step | Statement |
| --- | --- |
| Given | a Bind keeping a directory open for walks, on a host that removes none held open, as Windows |
| When | the guest removes the directory |
| Then | the Bind lets it go first, so the host removes it |

## `FS-244` Every open of a Bind's directory holds one host directory

| Attribute | Value |
| --- | --- |
| relates | `FS-220`, `FS-243` |

| Step | Statement |
| --- | --- |
| Given | a guest holding one directory of a Bind open twice, and the directory since removed |
| When | the guest closes either open and stats the other |
| Then | the stat answers, since both opens hold the one host directory |

## `FS-246` An exclusive Bind reaches a directory the guest made

| Attribute | Value |
| --- | --- |
| refines | `FS-207` |

| Step | Statement |
| --- | --- |
| Given | a Bind made exclusive, and a name a walk found nothing at |
| When | the guest makes a directory at that name |
| Then | the next walk reaches it, as Linux's `->mkdir` records the directory it made |

## `FS-247` An exclusive Bind on a folding host finds a name made in another case

| Attribute | Value |
| --- | --- |
| refines | `FS-082` |
| relates | `FS-207` |

| Step | Statement |
| --- | --- |
| Given | a Bind made exclusive over a macOS host directory, where a lookup of `FOO` found nothing |
| When | the guest makes `foo` |
| Then | a lookup of `FOO` finds it, as a Linux filesystem folding case keeps no name it found nothing at |

## `FS-248` A directory copied up as its run stops still takes changes

| Attribute | Value |
| --- | --- |
| refines | `FS-128` |
| relates | `FS-215`, `FS-234` |

| Step | Statement |
| --- | --- |
| Given | an Overlay copying a lower Layer's directory up, in a run that can wait no more once the copy stands |
| When | that run, then another, makes a file in the directory |
| Then | the view records the copy with no wait left to fail, so every change there lands |

## `FS-249` A move through an Overlay answers as it landed

| Attribute | Value |
| --- | --- |
| relates | `FS-248` |

| Step | Statement |
| --- | --- |
| Given | an upper directory moved over a whiteout, whose run can wait no more once it moved |
| When | the whiteout left at its old name cannot be taken away |
| Then | the move answers that it landed, as Linux's `ovl_rename` ignores that cleanup. The old name shows nothing |

## `FS-250` A removal cut short leaves nothing in the workdir

| Attribute | Value |
| --- | --- |
| refines | `FS-215` |

| Step | Statement |
| --- | --- |
| Given | a removal through an Overlay that built its whiteout, and can wait no more to ask what it hides |
| When | it fails |
| Then | the whiteout goes with it, so it keeps none of the upper's room |

## `FS-251` A change through an Overlay stands for every case of its name

| Attribute | Value |
| --- | --- |
| refines | `FS-083` |
| relates | `FS-011` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer folds case, and files removed, written, and moved through it |
| When | another Overlay on the same Layers names them in another case |
| Then | the removed and the moved are gone, the written reads back, and a removed name can be made again |

## `FS-252` A directory removed through an Overlay is made again empty

| Attribute | Value |
| --- | --- |
| refines | `FS-251` |

| Step | Statement |
| --- | --- |
| Given | an Overlay whose lower Layer folds case, and a directory emptied and removed through it |
| When | the directory is made again in another case |
| Then | it is empty, through any Overlay on the same Layers |

## `FS-253` An Overlay lists a name held in two spellings as it opens it

| Attribute | Value |
| --- | --- |
| relates | `FS-251` |

| Step | Statement |
| --- | --- |
| Given | an Overlay with a lower Layer that folds names, above one spelling a name of it another way |
| When | the directory is listed |
| Then | it shows only the name the Overlay opens. Once that is removed it shows neither |

## `FS-254` A file open from a lower Layer keeps one entry for every run

| Attribute | Value |
| --- | --- |
| refines | `FS-101` |
| relates | `MT-070` |

| Step | Statement |
| --- | --- |
| Given | an Overlay of a Layer written in Ruby, and a run copying its file up to append |
| When | another run asks about the file while the copy goes on |
| Then | the append lands, and every run through the Overlay reads it back |

## `FS-255` Directories an exact and a folding Layer spell apart stay apart

| Attribute | Value |
| --- | --- |
| refines | `FS-251` |
| relates | `FS-253` |

| Step | Statement |
| --- | --- |
| Given | an Overlay with a lower Layer holding `Config`, above one that folds case and holds `config` |
| When | a guest lists both names, and writes and removes files in `config` |
| Then | each shows its own Layer's files, and the changes made in `config` stand |

## `FS-256` A hole in a Tmpfs file takes none of its size

| Attribute | Value |
| --- | --- |
| refines | `FS-022` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs given a size |
| When | an empty file in it is extended past that size, or written far past its end |
| Then | it lands, and reads zeros where nothing was written. Only the 4 KiB pages written to take from the size |

## `FS-257` A write into a hole takes the room of its page

| Attribute | Value |
| --- | --- |
| refines | `FS-256` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs whose size is spent, holding a file with a hole |
| When | one byte is written into the hole |
| Then | the write is refused as out of space, and the file reads as it did |

## `FS-258` A Tmpfs file outgrowing its last page takes the rest of that page

| Attribute | Value |
| --- | --- |
| refines | `FS-256` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs whose size is spent on a file ending part way through a 4 KiB page |
| When | the file is extended |
| Then | it is refused as out of space, and the file keeps its size. Linux counts the whole page from its first byte |

## `FS-259` A Tmpfs file cut short and extended again reads zeros

| Attribute | Value |
| --- | --- |
| refines | `FS-149` |
| relates | `FS-256` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs file holding bytes |
| When | it is truncated part way and then extended to its old size |
| Then | what was cut reads as zeros |

## `FS-260` A copy up leaves a lower file's holes behind

| Attribute | Value |
| --- | --- |
| refines | `FS-214` |
| relates | `FS-256`, `FS-213` |

| Step | Statement |
| --- | --- |
| Given | a lower Tmpfs, or an Overlay over one, holding a mostly empty file larger than the upper has room for |
| When | the file is written, copying it up |
| Then | the copy lands at the lower file's size and reads as the lower file did, as `ovl_copy_up_file` skips a hole |

## `FS-261` A Tmpfs file past its limit still takes a write over what it holds

| Attribute | Value |
| --- | --- |
| refines | `FS-022` |
| relates | `FS-150` |

| Step | Statement |
| --- | --- |
| Given | a Tmpfs seeded past its size |
| When | a file in it is written over bytes it holds, and then past its end |
| Then | the first write lands, as it takes no more room, and the second is refused as out of space |
