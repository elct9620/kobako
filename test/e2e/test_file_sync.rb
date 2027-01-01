# frozen_string_literal: true

require "test_helper"

# E2E — a script syncing a file it opened, and a captured stream. Each literal
# is what CRuby 3.4 on Linux answers for the same calls.
class TestE2EFileSync < Minitest::Test
  include E2eGuestHelper

  # One note, its file counting each sync it is asked for.
  class CountsSyncs
    attr_reader :syncs

    def initialize = @syncs = 0

    def open(_path, _flags) = ReportsSyncs.new(self)
    def stat(path) = FilesystemStat.new(directory: path.empty?, size: 5, ino: path.empty? ? 1 : 2)
    def count_sync = @syncs += 1
  end

  # A file answering the read subset and counting its syncs on its Filesystem.
  class ReportsSyncs
    def initialize(filesystem) = @filesystem = filesystem

    def pread(length, offset) = "hello".byteslice(offset, length)
    def size = 5
    def fsync = @filesystem.count_sync
  end

  SYNCS = 'File.open("/data/note") { |file| [file.fsync, file.fdatasync] }'

  CAPTURE_SYNCS = <<~RUBY
    %i[fsync fdatasync].map { |call| begin; $stdout.public_send(call); rescue SystemCallError => e; e.class.to_s; end }
  RUBY

  # @behavior FL-059
  def test_a_sync_reaches_the_files_filesystem
    filesystem = CountsSyncs.new
    answer = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", filesystem).eval(SYNCS).value

    assert_equal [[0, 0], 2], [answer, filesystem.syncs],
                 "File#fsync and File#fdatasync through the bundled guest must each answer 0 and ask the " \
                 "Ruby Filesystem's file to sync"
  end

  # @behavior FL-060
  def test_a_sync_of_a_captured_stream_raises_einval
    assert_equal %w[Errno::EINVAL Errno::EINVAL], Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(CAPTURE_SYNCS).value,
                 "$stdout.fsync and $stdout.fdatasync through the bundled guest must raise Errno::EINVAL, " \
                 "as CRuby does on a pipe"
  end
end
