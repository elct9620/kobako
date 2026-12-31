# frozen_string_literal: true

require "test_helper"

# E2E — an Overlay shared by Sandboxes on two Threads, its lower Layer a
# Filesystem written in Ruby whose file one of them holds open.
class TestE2EOverlayRubyLayer < Minitest::Test
  include E2eGuestHelper

  # A Ruby Layer holding only +f+, which tells +entered+ once it is read, then
  # waits for +release+, so another run can come amid the copy up.
  class ReadsWhenLetGo
    attr_reader :entered, :release

    def initialize(exclusive)
      @exclusive = exclusive
      @entered = Thread::Queue.new
      @release = Thread::Queue.new
    end

    def exclusive? = @exclusive
    def open(_path, _flags) = self
    def size = "original".bytesize
    def close = nil

    def pread(length, offset)
      (entered << true) && release.pop(timeout: 30) unless release.closed?
      "original".byteslice(offset, length)
    end

    def stat(path)
      raise Errno::ENOENT, path unless ["", "f"].include?(path)

      FilesystemStat.new(directory: path.empty?, size:, ino: path.empty? ? 1 : 2)
    end
  end

  APPENDS = 'File.open("/data/f", "a") { |f| f.write("+added") }; File.read("/data/f")'

  # What +script+ answers in a Sandbox of its own over +overlay+.
  def run_over(overlay, script)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", overlay, access: :read_write).eval(script).value
  end

  # What the run appending reads back, and what a run after it reads, another
  # run having asked about the file amid the copy up of +layer+'s.
  def append_met_by_a_stat(layer)
    overlay = Kobako::Filesystem::Overlay.new(lower: [layer], upper: Kobako::Filesystem::Tmpfs.new)
    appending = Thread.new { run_over(overlay, APPENDS) }
    layer.entered.pop(timeout: 30)
    run_over(overlay, 'File.exist?("/data/f")')
    layer.release.close
    [appending.value, run_over(overlay, 'File.read("/data/f")')]
  end

  # @behavior FS-254
  def test_an_append_stands_when_another_run_asks_about_the_file
    [true, false].each do |exclusive|
      assert_equal ["original+added"] * 2, append_met_by_a_stat(ReadsWhenLetGo.new(exclusive)),
                   "a File append through an Overlay copying its Ruby Layer's file up must be read back by its run " \
                   "and the next, whatever run asked File.exist? meanwhile, exclusive? answering #{exclusive}"
    end
  end
end
