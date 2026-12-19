# frozen_string_literal: true

require "fileutils"
require "tmpdir"

# Repository-root-anchored path resolver for the test suite. Test files sit
# at varying depths under +test/+, so reaching a fixture or a build artifact
# by +__dir__+-relative traversal is brittle — moving a file silently breaks
# every path it computes. TestPaths anchors on the repository root (this
# file's own +test/support/+ location is fixed), so a resolved path stays
# correct wherever the caller lives.
module TestPaths
  ROOT = File.expand_path("../..", __dir__)

  module_function

  # A path relative to the repository root — the escape hatch for crate
  # manifests and source trees (+crates/+, +wasm/+).
  def source(*segments)
    File.expand_path(File.join(ROOT, *segments))
  end

  # Where the Guest Binaries the suite drives stand: +data/+, or the build
  # under +data/<KOBAKO_TEST_GUEST>/+ one run of the suite drives in their
  # place, as +rake test:wasip2+ drives the WASI 0.2 components.
  GUEST_DIR = ["data", ENV.fetch("KOBAKO_TEST_GUEST", nil)].compact.freeze

  # A built Guest Binary under the directory the suite drives.
  def data(name)
    source(*GUEST_DIR, name)
  end

  # Whether the suite drives the Guest Binaries built for WASI 0.2, which
  # answer as WASI 0.2 lets them where a preview1 build answers otherwise.
  def wasip2?
    GUEST_DIR.last == "wasip2"
  end

  # The class a script rescues for an open past its open-file cap: EMFILE,
  # which a WASI 0.2 build reads as EIO, as WASI 0.2 names no code for it.
  def open_file_cap_refusal
    wasip2? ? Errno::EIO : Errno::EMFILE
  end

  # A test fixture under +test/fixtures/+.
  def fixture(name)
    source("test", "fixtures", name)
  end

  # A host directory a test mounts, removed once the block returns.
  def host_directory
    dir = Dir.mktmpdir("kobako")
    yield dir
  ensure
    remove_host_directory(dir) if dir
  end

  # Remove +dir+ once nothing mounts it. A Bind holds the directories it
  # opened until its Filesystem is collected, and Windows refuses to remove
  # a directory still open, so the collector runs first. One collection need
  # not reach it, as Ruby's collector keeps whatever the machine stack still
  # appears to point at, and the frames of a running test can keep it there
  # however often it asks, so a refusal waits for the run to end.
  def remove_host_directory(dir)
    GC.start
    FileUtils.remove_entry(dir)
  rescue Errno::EACCES
    Minitest.after_run { remove_refused_directories } unless @refused
    (@refused ||= []) << dir
  end

  # Remove what refused with every test's frames gone. A refusal now fails the
  # run and says what Ruby still keeps: none of these alive while a directory
  # stays open means something beneath Ruby holds it.
  def remove_refused_directories
    GC.start
    refusals = @refused.filter_map { |dir| refusal_of(dir) }
    return if refusals.empty?

    warn "#{refusals.join("\n")}\nalive: #{host_directory_holders}"
    exit!
  end

  # Why +dir+ cannot be removed, or nil once it is gone.
  def refusal_of(dir)
    FileUtils.remove_entry(dir)
    nil
  rescue Errno::EACCES => e
    e.message
  end

  # How many of each object that can keep a host directory open are alive.
  def host_directory_holders
    [Kobako::Filesystem::Bind, Kobako::Filesystem::Overlay, Kobako::Sandbox, Kobako::Runtime]
      .map { |holder| "#{holder.name.split("::").last}=#{ObjectSpace.each_object(holder).count}" }
      .join(" ")
  end
end
