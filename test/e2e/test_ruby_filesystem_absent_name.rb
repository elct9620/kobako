# frozen_string_literal: true

require "test_helper"

# E2E — what a script finds at a name an exclusive Filesystem written in Ruby
# made something at but failed to report.
class TestE2ERubyFilesystemAbsentName < Minitest::Test
  include E2eGuestHelper

  # Makes each entry it is asked to, then fails the +stat+ that follows, once.
  class FailsStatAfterMaking
    def initialize
      @entries = { "" => true }
      @is_failing = false
    end

    def exclusive? = true

    def stat(path)
      if @is_failing
        @is_failing = false
        raise IOError, "backend hiccup"
      end

      directory = @entries.fetch(path) { raise Errno::ENOENT, path }
      FilesystemStat.new(directory:, size: 0, ino: @entries.keys.index(path) + 1)
    end

    def mkdir(path) = make(path, true)

    def open(path, flags)
      make(path, false) if flags.anybits?(File::CREAT)
      StringIO.new(+"")
    end

    private

    def make(path, directory)
      @entries[path] = directory
      @is_failing = true
    end
  end

  MAKES_THEN_ASKS = <<~RUBY
    File.exist?("/data/made")
    begin
      %s
    rescue Errno::EIO
      nil
    end
    File.exist?("/data/made")
  RUBY

  # @behavior RF-048
  def test_an_entry_an_exclusive_filesystem_failed_to_report_still_stands
    { "Dir.mkdir" => 'Dir.mkdir("/data/made")',
      "File.open" => 'File.open("/data/made", "w") { nil }' }.each do |call, script|
      answer = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                              .mount("/data", FailsStatAfterMaking.new, access: :read_write)
                              .eval(format(MAKES_THEN_ASKS, script)).value

      assert answer, "what #{call} made on a Ruby Filesystem whose exclusive? answers true, whose stat then fails " \
                     "once, must stand for File.exist?"
    end
  end
end
