# frozen_string_literal: true

require "test_helper"

# E2E — one Overlay holding a Filesystem written in Ruby, shared by
# Sandboxes on several Threads, through the real Guest Binary's File.
#
# A Thread holding the Overlay's lock asks the Ruby Layer, which needs the
# GVL; a Thread holding the GVL and waiting for the lock would keep it from
# ever finishing. A deadlock leaves no Thread of the process able to run a
# timeout, so each run is a child process the test kills past its lifetime.
class TestE2EOverlayThreads < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  # Two Sandboxes, one per GVL mode in ARGV, each checking a path many
  # times through one Overlay whose Ruby Layer sleeps, handing the GVL to
  # the other Thread, while it answers.
  CHILD = <<~RUBY
    require "kobako"
    Stat = Data.define(:directory, :size, :ino) { def directory? = directory }
    layer = Object.new
    def layer.open(path, _flags) = raise(Errno::ENOENT, path)
    def layer.stat(path)
      sleep 0.001
      path == "note" || path.empty? ? Stat.new(path.empty?, 0, path.empty? ? 1 : 2) : raise(Errno::ENOENT, path)
    end
    overlay = Kobako::Filesystem::Overlay.new(lower: [layer], upper: Kobako::Filesystem::Tmpfs.new)
    threads = ARGV.map do |gvl|
      Thread.new do
        sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: gvl.to_sym).mount("/data", overlay)
        sandbox.eval('(1..100).all? { File.exist?("/data/note") }').value
      end
    end
    print threads.map(&:value).inspect
  RUBY

  # What the child prints.
  def run_child(*modes)
    run_ruby(CHILD, *modes.map(&:to_s))
  end

  # @behavior MT-019
  def test_sandboxes_holding_the_gvl_share_an_overlay_with_a_ruby_layer
    assert_equal "[true, true]", run_child(:hold, :hold),
                 "two Sandbox#eval holding the GVL on two Threads through one Overlay with a Ruby Layer " \
                 "must both finish"
  end

  # A Ruby Layer holding only +x+, whose first +stat+ runs +nested_run+,
  # recording what it answers.
  def reentering_layer(answers, &nested_run)
    layer = Object.new
    layer.define_singleton_method(:open) { |path, _flags| raise Errno::ENOENT, path }
    layer.define_singleton_method(:stat) do |path|
      answers[0] = (answers << :running) && nested_run.call if answers.empty?
      raise Errno::ENOENT, path unless ["", "x"].include?(path)

      FilesystemStat.new(directory: path.empty?, size: 0, ino: path.empty? ? 1 : 2)
    end
    layer
  end

  READ_X = 'begin; File.read("/data/x"); rescue Errno::EDEADLK; :deadlock; rescue Errno::ENOENT; :none; end'

  # Read +/data/x+, then write +/data/y+, answering how each went.
  READ_THEN_WRITE = <<~RUBY
    read = begin; File.read("/data/x"); :read; rescue Errno::ENOENT; :read; rescue Errno::EDEADLK; :deadlock; end
    written = begin; File.write("/data/y", "z"); :written; rescue Errno::EDEADLK; :deadlock; end
    [read, written]
  RUBY

  # What +script+ answers through +overlay+.
  def read_through(overlay, script = READ_X)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", overlay, access: :read_write).eval(script).value
  end

  # The nested Sandbox runs on the Thread already holding the directory
  # shared for the outer read, so a read beside it shares the hold, and a
  # change waiting for it to be let go would wait forever.
  # @behavior MT-020
  def test_a_sandbox_reaching_an_overlay_from_inside_its_own_read_reads_and_its_change_raises_edeadlk
    answers = []
    overlay = nil
    overlay = Kobako::Filesystem::Overlay.new(
      lower: [reentering_layer(answers) { read_through(overlay, READ_THEN_WRITE) }],
      upper: Kobako::Filesystem::Tmpfs.new
    )
    read_through(overlay)

    assert_equal [%i[read deadlock]], answers,
                 "a Sandbox#eval reaching an Overlay from inside one of that Overlay's own Ruby Layer reads " \
                 "must read, and its write must raise Errno::EDEADLK in its guest"
  end

  # A file as many bytes long as its opener's name.
  OwnedFile = Struct.new(:owner) do
    def size = owner.size
    def close = nil
  end

  # A Ruby Layer holding only +f+, opened as the calling Thread's name. The
  # Thread named "late" is told it found the file, then opens it once let go.
  class OwningLayer
    attr_reader :found, :release

    def initialize
      @found = Thread::Queue.new
      @release = Thread::Queue.new
    end

    def open(_path, _flags)
      owner = Thread.current.name.to_s
      (found << true) && release.pop(timeout: 30) if owner == "late"
      OwnedFile.new(owner)
    end

    def stat(path)
      raise Errno::ENOENT, path unless ["", "f"].include?(path)

      FilesystemStat.new(directory: path.empty?, size: 0, ino: path.empty? ? 1 : 2)
    end
  end

  # What a Sandbox on a Thread named +name+ answers for +script+ through
  # +overlay+, once it called +service+ from inside.
  def start_named(name, overlay, script, service)
    Thread.new do
      Thread.current.name = name
      Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", overlay).bind("Wait", service).eval(script).value
    end
  end

  # The size the Thread "first" and then the Thread "late" reads of the file
  # it opened through +layer+, "late" opening its own once "first" has.
  def sizes_of_files_open_at_once(layer)
    overlay = Kobako::Filesystem::Overlay.new(lower: [layer], upper: Kobako::Filesystem::Tmpfs.new)
    opened = Thread::Queue.new
    asked = Thread::Queue.new
    script = 'File.open("/data/f") { |f| Wait.call; f.size }'
    late = start_named("late", overlay, script, tell_then_wait(opened, asked))
    layer.found.pop(timeout: 30)
    first = start_named("first", overlay, script, tell_then_wait(layer.release, opened))
    [first.value.tap { asked << true }, late.value]
  end

  # A Service that tells +signal+ it was called, then waits for +release+.
  def tell_then_wait(signal, release) = -> { (signal << true) && release.pop(timeout: 30) }

  # @behavior MT-070
  def test_a_file_a_ruby_layer_opened_answers_only_the_sandbox_that_opened_it
    assert_equal ["first".size, "late".size], sizes_of_files_open_at_once(OwningLayer.new),
                 "two Sandbox#eval holding one path of an Overlay's Ruby Layer open at once must each read the " \
                 "size of the file the Layer opened for it, never the other's"
  end

  # @behavior MT-019
  def test_sandboxes_holding_and_releasing_the_gvl_share_an_overlay_with_a_ruby_layer
    assert_equal "[true, true]", run_child(:hold, :release),
                 "a Sandbox#eval holding the GVL and one releasing it, on two Threads through one Overlay " \
                 "with a Ruby Layer, must both finish"
  end
end
