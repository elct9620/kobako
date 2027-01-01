# frozen_string_literal: true

require_relative "../filesystem"
require_relative "../registry"
require_relative "../workloads"

# The filesystem rows: each varies one part of a guest's file work beneath a
# mount, on the same Sandbox and under the same grants, so the cost of a
# file's size, a Filesystem's kind, an Overlay's depth, and a path's depth
# can be followed from release to release. A row repeating a call K times is
# read against the same run without it, and K is in its id.
workloads = Kobako::Bench::Workloads
filesystem = Kobako::Bench::Filesystem
code_mode = ->(script) { ->(sandbox) { workloads.code_mode_eval(sandbox, script) } }
empty = { step: code_mode.call("nil") }
mounted_sandbox = lambda { |fs, **options|
  ->(rate) { workloads.code_mode_sandbox(rate).mount("/data", fs.call, **options) }
}
reads = ->(path) { code_mode.call("20.times { File.read(#{path.inspect}) }") }

# Reading and writing a whole file in memory, from a page up to just under
# the 1 MiB a guest String may hold, so the part each byte adds shows apart
# from the part each call adds.
{ "4kib" => [4 * 1024, "4 KiB"], "64kib" => [64 * 1024, "64 KiB"],
  "1mib-less-1kib" => [(1024 * 1024) - 1024, "1 MiB less 1 KiB"] }.each do |size, (bytes, label)|
  Kobako::Bench.row(
    id: "micro/file-read-tmpfs-#{size}-k20", title: "Reading a #{label} file from a Tmpfs", unit: "time per read",
    sandbox: mounted_sandbox.call(-> { Kobako::Filesystem::Tmpfs.new("file.bin" => "x" * bytes) }),
    step: reads.call("/data/file.bin"), minus: empty, per: 20
  )

  # The content is built in both steps and answered by neither, so only the
  # writes are measured.
  content = "data = \"x\" * #{bytes}; nil"
  Kobako::Bench.row(
    id: "micro/file-write-tmpfs-#{size}-k20", title: "Writing a #{label} file to a Tmpfs", unit: "time per write",
    sandbox: mounted_sandbox.call(-> { Kobako::Filesystem::Tmpfs.new }, access: :read_write),
    step: code_mode.call("#{content}; 20.times { File.write(\"/data/file.bin\", data) }"),
    minus: { step: code_mode.call(content) }, per: 20
  )
end

# The same page read from a Filesystem written in Ruby, each call
# re-entering the host's Ruby.
Kobako::Bench.row(
  id: "micro/file-read-ruby-k20", title: "Reading a 4 KiB file from a Ruby Filesystem", unit: "time per read",
  sandbox: mounted_sandbox.call(-> { filesystem::HashFiles.new("page.txt" => workloads::WebFetch::PAGE) }),
  step: reads.call("/data/page.txt"), minus: empty, per: 20
)

# The same page read through an Overlay, from its bottom Layer, so each
# Layer above it is passed on every walk.
{ 1 => "1-layer", 4 => "4-layers", 16 => "16-layers" }.each do |layers, name|
  Kobako::Bench.row(
    id: "micro/file-read-overlay-#{name}-k20", title: "Reading a 4 KiB file through #{layers} Overlay Layers",
    unit: "time per read", sandbox: mounted_sandbox.call(-> { filesystem.overlay(layers) }),
    step: reads.call("/data/page.txt"), minus: empty, per: 20
  )
end

# The same page read from a Tmpfs at a path of more directories, each one a
# step of the walk.
[1, 8, 32].each do |depth|
  path = "#{"d/" * depth}page.txt"
  Kobako::Bench.row(
    id: "micro/file-read-depth-#{depth}-k20", title: "Reading a 4 KiB file #{depth} directories deep",
    unit: "time per read", sandbox: mounted_sandbox.call(-> { filesystem.tmpfs(path) }),
    step: reads.call("/data/#{path}"), minus: empty, per: 20
  )
end

# Asking what stands at a path, and opening a file without reading it: the
# parts of a read that are not its bytes.
Kobako::Bench.row(
  id: "micro/file-stat-k20", title: "Reading a file's status", unit: "time per stat",
  sandbox: mounted_sandbox.call(-> { filesystem.tmpfs }),
  step: code_mode.call('20.times { File.stat("/data/page.txt") }'), minus: empty, per: 20
)

Kobako::Bench.row(
  id: "micro/file-open-close-k20", title: "Opening and closing a file", unit: "time per open",
  sandbox: mounted_sandbox.call(-> { filesystem.tmpfs }),
  step: code_mode.call('20.times { File.open("/data/page.txt").close }'), minus: empty, per: 20
)

# Listing a directory, as a script looks over a workspace before it reads.
{ 100 => 20, 1000 => 5 }.each do |entries, repeats|
  Kobako::Bench.row(
    id: "micro/dir-children-#{entries}-k#{repeats}", title: "Listing a directory of #{entries} entries",
    unit: "time per listing", sandbox: mounted_sandbox.call(-> { filesystem.directory(entries) }),
    step: code_mode.call("#{repeats}.times { Dir.children(\"/data\") }"), minus: empty, per: repeats
  )
end
