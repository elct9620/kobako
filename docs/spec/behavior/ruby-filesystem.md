# Ruby Filesystem

What a Host App reaches when it writes a Filesystem in Ruby and mounts it like the kinds kobako ships.

```
guest File ─> runtime ─> Mount ─> Ruby object: open / stat / children / mkdir / rmdir / unlink / rename
                                     └─ open answers a file: pread / pwrite / append / size / truncate / fsync / close / stat
```

### Why these scenarios

A Filesystem in Ruby is any object answering `open` and `stat`. Its methods take the names of Ruby's own `File`, `Dir`, and `IO`. A Host App can hand a call on to a real `::File`. Every call the guest makes reaches Ruby, and what Ruby answers or raises reaches the guest.

```
a change method missing   -> Errno::EROFS in the script
a file's append missing   -> Errno::ENOTSUP in the script
EOFError raised by pread  -> the end of the file
an Errno the guest names  -> that Errno in the script
another StandardError     -> Errno::EIO in the script, which goes on
anything else raised      -> the run ends, and it raises in the Host App
```

A StandardError belongs to the guest, which may raise it further. Anything else, such as `Interrupt` or a `Timeout`, belongs to the host. The guest cannot rescue it.

## Includes

- `test/e2e/test_ruby_filesystem.rb`
- `test/e2e/test_ruby_filesystem_host_file.rb`
- `test/e2e/test_host_exception.rb`
- `test/e2e/test_ruby_filesystem_errno.rb`
- `test/e2e/test_ruby_filesystem_append.rb`
- `test/e2e/test_ruby_filesystem_replies.rb`
- `test/e2e/test_ruby_filesystem_truncate.rb`
- `test/e2e/test_ruby_filesystem_sync.rb`
- `test/e2e/test_ruby_filesystem_walk.rb`
- `test/e2e/test_ruby_filesystem_absent_name.rb`
- `test/e2e/test_ruby_filesystem_moved_directory.rb`
- `test/e2e/test_ruby_filesystem_stat.rb`
- `test/e2e/test_ruby_filesystem_stat_answers.rb`

## `RF-001` A Ruby object answering open and stat mounts as a Filesystem

| Attribute | Value |
| --- | --- |
| relates | `MT-001` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox mounting a Ruby object that answers `open` and `stat` over a file |
| When | the script reads that file |
| Then | it reads the content the object holds |

## `RF-002` A script writes through a Ruby Filesystem

| Attribute | Value |
| --- | --- |
| relates | `RF-001`, `FL-002` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem mounted for reading and writing |
| When | the script writes a file |
| Then | the Ruby object holds what was written |

## `RF-003` A change a Ruby Filesystem does not answer is refused as read-only

| Attribute | Value |
| --- | --- |
| relates | `FL-006` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem with no `unlink`, mounted for reading and writing |
| When | the script deletes a file |
| Then | the delete raises `Errno::EROFS` |

## `RF-004` An Errno a Ruby Filesystem raises reaches the script

| Attribute | Value |
| --- | --- |
| relates | `RF-001` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `open` raises `Errno::EACCES` |
| When | the script opens a file |
| Then | the open raises `Errno::EACCES` |

## `RF-005` Any other StandardError a Ruby Filesystem raises reaches the script as EIO

| Attribute | Value |
| --- | --- |
| relates | `RF-004`, `MT-008` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `open` raises a `RuntimeError` |
| When | the script opens a file |
| Then | the open raises `Errno::EIO` and the script goes on |

## `RF-006` A close a Ruby Filesystem's file refuses still closes the script's file

| Attribute | Value |
| --- | --- |
| refines | `FL-010` |

| Step | Statement |
| --- | --- |
| Given | a script holding a file whose Ruby `close` raises `Errno::EACCES` |
| When | the script closes that file |
| Then | the close succeeds, as WASI 0.2 drops a file with no result |

## `RF-007` A file the script holds open outlives the host's garbage collection

| Attribute | Value |
| --- | --- |
| relates | `RF-001` |

| Step | Statement |
| --- | --- |
| Given | a script holding a Ruby Filesystem's file open under a collection at every allocation |
| When | the script reads that file again |
| Then | it reads the file's content |

## `RF-008` A Ruby Filesystem lives as long as the Overlay holding it as a Layer

| Attribute | Value |
| --- | --- |
| relates | `MT-011`, `FS-008` |

| Step | Statement |
| --- | --- |
| Given | an Overlay holding the only reference to a Ruby Filesystem, after a full collection |
| When | the script reads a file through a mount of that Overlay |
| Then | it reads the Ruby Filesystem's content |

## `RF-009` A mounted Ruby Filesystem answers after the host compacts its heap

| Attribute | Value |
| --- | --- |
| relates | `RF-001`, `MT-016` |
| unverifiable | the invocation's own frames pin the object, so no staged compaction moves it |

| Step | Statement |
| --- | --- |
| Given | a Sandbox mounting a Ruby Filesystem that only the mount refers to |
| When | the host compacts its heap between two reads of a file there |
| Then | the second read answers as the first did |

## `RF-010` A Ruby Filesystem's rename is told the two paths alone

| Attribute | Value |
| --- | --- |
| relates | `MT-018` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem answering `rename`, mounted with a block |
| When | the script renames a file beneath the mount |
| Then | `rename` is told the file's old and new paths, and nothing else |

## `RF-011` A Ruby Filesystem's open is told to follow no link

| Attribute | Value |
| --- | --- |
| relates | `FS-047` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem opening real host files, beside a link to one, where Ruby defines `File::NOFOLLOW` |
| When | the guest reads the link |
| Then | `open` is handed `File::NOFOLLOW`, so the read raises ELOOP and the file is not reached |

## `RF-012` A write a Ruby Filesystem overclaims raises EIO

| Attribute | Value |
| --- | --- |
| refines | `RF-005` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose file answers more bytes written than it was handed |
| When | the script writes to that file |
| Then | the write raises `Errno::EIO` |

## `RF-013` A real File a Ruby Filesystem opens reads to its end

| Attribute | Value |
| --- | --- |
| refines | `RF-001` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `open` answers a real `::File` |
| When | the script reads the whole file |
| Then | the read answers the file's content |

## `RF-014` What a Ruby Filesystem raises beyond StandardError ends the run

| Attribute | Value |
| --- | --- |
| relates | `RF-005`, `MT-023`, `T-282` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `open` raises `Interrupt` |
| When | the script opens a file and rescues every failure |
| Then | the run raises `Interrupt` in the Host App |

## `RF-015` An Errno the guest names reaches the script as itself

| Attribute | Value |
| --- | --- |
| refines | `RF-004` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `open` raises `Errno::EPERM` |
| When | the script opens a file |
| Then | the open raises `Errno::EPERM`, not `Errno::EACCES`. An Errno WASI 0.2 has no file code for, as `Errno::EISCONN`, raises as `RF-016` sets |

## `RF-016` An Errno kobako names no failure for reaches the script as EIO

| Attribute | Value |
| --- | --- |
| refines | `RF-004` |
| relates | `RF-005` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `open` raises `Errno::ENOMSG` |
| When | the script opens a file |
| Then | the open raises `Errno::EIO` |

## `RF-017` A Ruby Filesystem's stat names an identity

| Attribute | Value |
| --- | --- |
| refines | `RF-005` |
| relates | `RT-117` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `stat` answers `directory?` and `size` but no `ino` |
| When | the script reads a file |
| Then | the read raises `Errno::EIO` |

## `RF-018` A script appends through a Ruby Filesystem's file

| Attribute | Value |
| --- | --- |
| refines | `RF-002` |
| relates | `RT-095` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose file answers `append` with where the file then ends |
| When | the script writes to that file opened to append |
| Then | the bytes land at the file's end through `append` |

## `RF-019` A Ruby Filesystem's file without append refuses an append

| Attribute | Value |
| --- | --- |
| refines | `RF-018` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose file answers `pwrite` and `size` but no `append` |
| When | the script writes to that file opened to append |
| Then | the write raises `Errno::ENOTSUP`, and the file stays as it was |

## `RF-020` A close a Ruby file refuses as unsupported still closes the script's file

| Attribute | Value |
| --- | --- |
| refines | `RF-006` |

| Step | Statement |
| --- | --- |
| Given | a script holding a file whose Ruby `close` raises `Errno::ENOTSUP` |
| When | the script closes that file |
| Then | the close succeeds, as `RF-006` sets |

## `RF-021` A sync a Ruby file refuses fails, while one it lacks succeeds

| Attribute | Value |
| --- | --- |
| relates | `RF-020` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a Ruby file whose `fsync` raises `Errno::ENOTSUP`, and one lacking `fsync` |
| When | the guest syncs each file |
| Then | the first sync answers ENOTSUP, and the second succeeds |

## `RF-022` A path through a Ruby Filesystem's directories asks stat about each name

| Attribute | Value |
| --- | --- |
| refines | `RF-001` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem holding a file three directories deep |
| When | the script reads that file |
| Then | `stat` is asked once about each name by its whole path, and again about the file once open |

## `RF-023` A Ruby Filesystem opens without a no-follow flag where its host's Ruby has none

| Attribute | Value |
| --- | --- |
| refines | `RF-011` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem holding a file, on a host whose Ruby defines no `File::NOFOLLOW`, as on Windows |
| When | the script reads the file |
| Then | `open` is handed no such flag, and the read answers the file's contents |

## `RF-024` A directory opened from a Ruby Filesystem follows it when it moves

| Attribute | Value |
| --- | --- |
| refines | `RT-149` |
| relates | `FS-105`, `RT-117` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a directory it opened from a Ruby Filesystem |
| When | the guest renames the directory, and makes another at its path |
| Then | a lookup through the descriptor asks the object about the new path |

## `RF-025` A directory a Ruby Filesystem's backend moved reaches nothing a Policy refuses

| Attribute | Value |
| --- | --- |
| relates | `FS-136`, `RF-024` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a directory it opened from a Ruby Filesystem, beneath a Mount with a Policy |
| When | the backend moves the directory beneath a refused path, and the guest opens a file through the descriptor |
| Then | the object is asked only about the paths the Policy judged |

## `RF-026` A Ruby Filesystem's directory reports the size its stat answers

| Attribute | Value |
| --- | --- |
| refines | `RF-001` |
| relates | `FS-138` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `stat` answers a size for a directory |
| When | the script reads the directory's size |
| Then | it reads the size the `stat` answers |

## `RF-027` A Ruby file open keeps its answers apart from its path's

| Attribute | Value |
| --- | --- |
| refines | `RF-022` |
| relates | `FS-141`, `FS-143` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `stat` and open file answer different sizes |
| When | the script asks the size of the file and its path, removes the name, and asks the file again |
| Then | the open file answers its `size` each time, and the path answers the `stat` |

## `RF-028` A Ruby file open keeps the identity its lookup recorded

| Attribute | Value |
| --- | --- |
| refines | `RF-027` |
| relates | `RT-183` |

| Step | Statement |
| --- | --- |
| Given | a permissive guest holding open a file of a Ruby Filesystem |
| When | the guest reads the inode number of the path and of what it holds |
| Then | both read one number, and it is not zero |

## `RF-029` A Ruby file open reports what its own stat records

| Attribute | Value |
| --- | --- |
| refines | `RF-027` |
| relates | `RT-156`, `RT-193` |

| Step | Statement |
| --- | --- |
| Given | a permissive guest holding open a file of a Ruby Filesystem |
| When | the file answers `stat`, and when it does not |
| Then | the guest reads that `stat`'s times and names, and otherwise one name and time zero |

## `RF-030` A stat naming a special file keeps its open from reaching Ruby

| Attribute | Value |
| --- | --- |
| relates | `RF-001`, `RT-197` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `stat` answers the `ftype` of a FIFO, a socket, or a device |
| When | the script opens the file |
| Then | the open raises `Errno::EACCES`, and the object is not asked to open it |

## `RF-031` A Ruby Filesystem's stat reports the times and names it records

| Attribute | Value |
| --- | --- |
| relates | `RF-001`, `RT-156`, `RT-157`, `RT-193` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `stat` answers `nlink` and three times, and one whose `stat` answers neither |
| When | a permissive guest and a hermetic guest read what the path reports |
| Then | each reads the count and one name without one; only the hermetic guest reads each time at the epoch |

## `RF-032` A stat naming a device tells Filesystems apart by it

| Attribute | Value |
| --- | --- |
| refines | `RF-017` |
| relates | `RT-183` |

| Step | Statement |
| --- | --- |
| Given | two Ruby Filesystems whose `stat` answers one `ino` |
| When | a permissive guest reads that entry's inode number through each |
| Then | the numbers match only where both `stat`s answer one `dev` |

## `RF-033` A truncating open is answered by a Ruby object's `open`

| Attribute | Value |
| --- | --- |
| relates | `RT-215` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose file answers no `truncate` |
| When | the guest opens a file to write over it |
| Then | its `open` is handed `TRUNC`, and nothing more is asked |

## `RF-034` A Ruby Filesystem opens only the entry a call judged

| Attribute | Value |
| --- | --- |
| relates | `FS-156` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `stat` answers an `ino`, and a mount block replacing the file as it judges |
| When | the guest reads that file |
| Then | the read raises `Errno::ENOENT` |

## `RF-035` A name whose kind changed is found afresh

| Attribute | Value |
| --- | --- |
| relates | `RF-027` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a file open in a directory of a Ruby Filesystem |
| When | the directory's `stat` answers the same `ino` for a file, and the guest walks through its path |
| Then | the walk answers that the path is no directory |

## `RF-036` A Ruby directory syncs

| Attribute | Value |
| --- | --- |
| relates | `RF-021`, `FS-171` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a Mount of a Ruby Filesystem |
| When | the guest syncs the directory |
| Then | the sync succeeds |

## `RF-037` A listed name gone by its `stat` leaves the listing

| Attribute | Value |
| --- | --- |
| relates | `RF-005` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `children` names a file its `stat` no longer finds |
| When | the guest lists the directory |
| Then | the listing succeeds and holds the rest |

## `RF-038` A name no directory can hold is not asked about

| Attribute | Value |
| --- | --- |
| refines | `RT-212` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `children` names a path holding a `/`, or a name holding a NUL |
| When | the guest lists the directory |
| Then | the call answers EIO, and the object's `stat` is not asked about either |

## `RF-039` A link a `stat` reports shows as a link

| Attribute | Value |
| --- | --- |
| relates | `RF-021`, `RT-173` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `stat` answers the `ftype` of a link with a size |
| When | the guest stats it without following, and reads it |
| Then | the stat reports a link of no size, and the read raises `Errno::ELOOP` |

## `RF-040` An exclusive Ruby Filesystem is asked about a name once

| Attribute | Value |
| --- | --- |
| refines | `RF-022` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `exclusive?` answers true, so only the guest changes it |
| When | the guest reads a file three directories deep twice |
| Then | the second read asks `stat` about no directory on the way, as gVisor's exclusive mount keeps the names it found |
## `RF-041` What an object's `exclusive?` raises reaches the mount

| Attribute | Value |
| --- | --- |
| refines | `RF-040` |

| Step | Statement |
| --- | --- |
| Given | an object answering `open` and `stat` whose `exclusive?` raises |
| When | the Host App mounts it |
| Then | the mount raises what `exclusive?` raised, rather than taking the object as not exclusive |

## `RF-042` A read a Ruby Filesystem overanswers raises EIO

| Attribute | Value |
| --- | --- |
| refines | `RF-005` |
| relates | `RF-012` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose file answers `pread` with more bytes than it was asked for |
| When | the script reads that file |
| Then | the read raises `Errno::EIO`, as a FUSE reply longer than its request fails the read |

## `RF-043` A Ruby Filesystem's stat names an identity of any width

| Attribute | Value |
| --- | --- |
| refines | `RF-017` |
| relates | `RT-434` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `stat` answers an `ino` past 64 bits or below zero, as a `File::Stat` on Windows does |
| When | a permissive guest stats two such files |
| Then | each reports one inode number that is not zero and not the other's |

## `RF-044` A Ruby Filesystem refuses to list a name that is not UTF-8

| Attribute | Value |
| --- | --- |
| refines | `RF-005` |
| relates | `FS-066` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `children` answers a name no UTF-8 spells, as `Dir.children` on Linux does |
| When | the guest lists the directory |
| Then | the listing raises `Errno::EILSEQ`, as a Bind's does |

## `RF-045` A stat naming no kind keeps its open from reaching Ruby

| Attribute | Value |
| --- | --- |
| refines | `RF-030` |
| relates | `RT-197` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `stat` answers the `ftype` `unknown`, as a `File::Stat` names an entry of no kind |
| When | the script opens the file |
| Then | the open raises `Errno::EACCES`, and the object is not asked to open it |

## `RF-046` An exclusive Ruby Filesystem reaches a directory the guest made

| Attribute | Value |
| --- | --- |
| refines | `RF-040` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `exclusive?` answers true |
| When | the script makes a directory and writes a file into it |
| Then | the directory stands and the write lands, as Linux's `->mkdir` records the directory it made |

## `RF-047` A close a Ruby file refuses still lets a whole-file read or write answer

| Attribute | Value |
| --- | --- |
| refines | `RF-006` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose file's `close` raises `Errno::EACCES` |
| When | the script calls `File.write` or `File.read` on it |
| Then | the call answers, as `RF-006` sets |

## `RF-048` An exclusive Ruby Filesystem keeps no name it found nothing at

| Attribute | Value |
| --- | --- |
| refines | `RF-040` |
| relates | `RF-046`, `FS-247` |

| Step | Statement |
| --- | --- |
| Given | an exclusive Ruby Filesystem that makes an entry, then fails the one `stat` that would find it |
| When | the script makes a directory or a file and asks after it again |
| Then | the entry stands from then on, whether or not making it raised |

## `RF-049` A Ruby Filesystem that fails a call is asked once

| Attribute | Value |
| --- | --- |
| relates | `S-340`, `RF-040` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Filesystem whose `open` or `children` raises `Errno::EIO`, and a script that let go of no file |
| When | the script opens a file there, or lists a directory |
| Then | the call raises `Errno::EIO`, and the Filesystem was asked that once |
