# Mounts

A script has no files until you mount some.

This guide shows how to give it files, how to let it change them safely, and
what stays yours to protect.

## Give Files

`mount` puts a filesystem at a path of the guest. `Tmpfs` holds files in memory,
so your disk stays out of it:

```ruby
files = Kobako::Filesystem::Tmpfs.new("app.yml" => yaml)
sandbox.mount("/config", files)
sandbox.eval('File.read("/config/app.yml")').value
```

A mount is read-only unless you pass `access: :read_write`. The script uses
`File`, `Dir`, and `IO` as in Ruby. A mount may stand inside another, on a
directory the outer one holds.

## Separate Each Run

Every run shares what `sandbox.mount` holds, so one script would read or fill
another's files. Declare the path once, and give each run its own `Tmpfs` there:

```ruby
sandbox.mount("/tmp", Kobako::Filesystem::Tmpfs.new)
sandbox.eval(script) do |ctx|
  ctx.mount("/tmp", Kobako::Filesystem::Tmpfs.new, access: :read_write)
end
```

You cannot read a `Tmpfs` from Ruby. Have the script return what you need as its
value.

A `Tmpfs` holds 4 MiB in 1025 entries by default, and the script gets
`Errno::ENOSPC` past either. `size:` and `nr_inodes:` change them. The memory is
outside `memory_limit`: at most `size` and 2% more, and 1.4 KiB for each entry.

## Share a Directory

`Bind` shows a directory of your disk, and nothing outside it:

```ruby
sandbox.mount("/data", Kobako::Filesystem::Bind.new("var/data"))
```

The script sees the live directory, so check what it holds before you mount it:

- A symbolic link works only inside the directory. A hard link or a mount point
  in it reaches whatever it leads to.
- With `:read_write`, the script changes your disk, and only the disk's own quota
  stops it.
- Never make kobako's compile cache writable. The host runs what it holds, in
  `$XDG_CACHE_HOME/kobako` or `~/.cache/kobako`, and `%LOCALAPPDATA%\kobako` on
  Windows.

When only scripts change the directory, `Bind.new(path, exclusive: true)` finds
files faster. A change of yours may then go unseen.

## Protect the Original

`Overlay` lets a script [change files while the originals stay as they were](../../examples/vfs/).
Every change lands in a `Tmpfs`:

```ruby
app = Kobako::Filesystem::Bind.new("app")
sandbox.mount("/app", app)
sandbox.eval(script) do |ctx|
  overlay = Kobako::Filesystem::Overlay.new(lower: [app], upper: Kobako::Filesystem::Tmpfs.new)
  ctx.mount("/app", overlay, access: :read_write)
end
```

Give each overlay a `Tmpfs` of its own, and mount that `Tmpfs` nowhere else.
Changing a file copies it first, so the `Tmpfs` needs room for the whole file.
Several `lower` layers stack, the first on top.

## Refuse Some Paths

A block on `mount` [decides each open and each change](../../examples/policy-as-code/) by its path:

```ruby
sandbox.mount("/data", files) { |path, _access| path.start_with?("/data/public/") }
```

A falsy answer refuses the call with `Errno::EACCES`. The block only narrows what
`access:` allows. Name what the script may reach, as a list of refusals misses
the path you did not think of.

A refused file still shows that it exists, its size, and its kind. Leave out of
the mount what must stay unknown.

## Write Your Own

Any object with `open` and `stat` mounts, so files can come from a database or a
bucket. `open` returns an object with `pread` and `size`:

```ruby
Stat = Struct.new(:size, :ino) { def directory? = size.nil? }

class Notes
  def stat(path) = path.empty? ? Stat.new(nil, 1) : Stat.new(find(path).bytesize, path.hash.abs)
  def open(path, _flags) = StringIO.new(find(path))
  def find(path) = NOTES.fetch(path) { raise Errno::ENOENT }
end
sandbox.mount("/notes", Notes.new)
```

The [`Kobako::Filesystem`](../../lib/kobako/filesystem.rb) comment lists the
optional methods, for listings and changes. Your methods run on the host, so
their time counts toward `timeout`, which cannot stop them. An error that is no
`Errno` reaches the script as `Errno::EIO`.

Names come from the script. If you join one to a host path, refuse a link, and on
Windows a `\` too.

## Errors

The script sees these and may rescue them:

| Raised | When | Do |
|---|---|---|
| `NotImplementedError` | nothing is mounted | mount something |
| `Errno::EROFS` | it writes to a read-only mount | pass `access: :read_write` |
| `Errno::EACCES` | your block refused, or a `Bind` holds a device, FIFO, or socket there | allow the path |
| `Errno::ENOSPC` | a `Tmpfs` is full | raise `size:` or `nr_inodes:` |
| `Errno::EXDEV` | it renames a directory beneath a block | copy the entries |
| `Errno::EIO` | it holds too many files, or your filesystem raised | see [Limit Files](limits.md#limit-files) |

A mount at a path its outer mount lacks fails the whole run, as does one reached
through a link.

## Known Limits

Some calls differ from Ruby's own, and some hosts from Linux.

| Where | What happens |
|---|---|
| `File::Stat` | has no times, owners, or permissions |
| more than 32,768 entries in a run | `Errno::EOVERFLOW`, unless `profile: :permissive` |
| a network share that hangs | the call into it hangs, past any `timeout` |
| Windows, an odd name on a `Bind` | `Errno::EINVAL` for a `\`, a device, or a trailing dot |
| Windows, a directory you want to remove | a `Bind` holds it until Ruby collects it; mount it with `ctx.mount` |

## Your Own Guest

A guest binary of your own stays beneath its mounts too, but can learn more than
the bundled one:

| It can | So |
|---|---|
| list a directory it opened, after you move it out of the mount | end its run before you put private files there |
| time a lookup on `:permissive`, and tell which names another run just used | give each run a filesystem of its own |

## Rust SDK

Mount an `Arc<Filesystem>` built from a kind in `kobako::filesystem`. One of your
own implements `FileSystemType` and the VFS traits of `kobako-runtime`. Build one
`Filesystem` from each `Tmpfs`, since two would not share their locks.

| Ruby | Rust |
|---|---|
| `Tmpfs.new("a.yml" => yaml)` | `[("a.yml", yaml)].into_iter().collect::<Tmpfs>()` |
| `size:`, `nr_inodes:` | `Tmpfs::with_size`, `Tmpfs::with_nr_inodes` |
| `Bind.new(path)` | `Bind::new(path)` |
| `Overlay.new(lower:, upper:)` | `Overlay::new(lower, Some(upper))` |
| `mount(at, fs, access:)` | `mount(at, fs, Access::Read)` |
| `mount(at, fs, access:) { \|path, access\| ... }` | `mount_with_policy(at, fs, Access::Read, policy)` |
| `ctx.mount` | `Context::mount` in `eval_with` |

```rust
let tmpfs = [("app.yml", yaml)].into_iter().collect::<Tmpfs>();
let fs = Filesystem::new(tmpfs).expect("a seeded Tmpfs stands");
sandbox.mount("/config", fs, Access::Read)?;
```

A policy is a closure, or a type implementing `Policy<MountRequest>`, answering `false` to refuse.
