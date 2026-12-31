# frozen_string_literal: true

require "test_helper"

# E2E — which Errno a script sees for the Errno a Ruby Filesystem raises,
# through the real Guest Binary's File.
class TestE2ERubyFilesystemErrno < Minitest::Test
  include E2eGuestHelper

  # A Ruby Filesystem whose open raises the Errno it is handed.
  class RaisesOnOpen
    def initialize(error) = @error = error
    def open(_path, _flags) = raise(@error)
    def stat(_path) = File.stat(__FILE__)
  end

  # EPERM once folded into EACCES, so a script told the two apart wrongly.
  # @behavior RF-015
  def test_an_errno_the_guest_names_reaches_the_script_as_itself
    assert_equal "Errno::EPERM", rescued_class(Errno::EPERM),
                 "an open whose Ruby Filesystem raises Errno::EPERM through Sandbox#eval must raise Errno::EPERM " \
                 "in the script"
  end

  # A walk a move landed in answers EAGAIN, so a script must be able to name it.
  # @behavior RF-015
  def test_a_script_names_eagain_as_linux_numbers_it
    number = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval("Errno::EAGAIN.new.errno").value
    assert_equal ["Errno::EAGAIN", 11], [rescued_class(Errno::EAGAIN), number],
                 "an open whose Ruby Filesystem raises Errno::EAGAIN through Sandbox#eval must raise Errno::EAGAIN " \
                 "in the script, numbered 11"
  end

  # An allocation on a device answers ENODEV, so a script must be able to name it.
  # @behavior RF-015
  def test_a_script_names_enodev_as_linux_numbers_it
    number = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval("Errno::ENODEV.new.errno").value
    assert_equal ["Errno::ENODEV", 19], [rescued_class(Errno::ENODEV), number],
                 "an open whose Ruby Filesystem raises Errno::ENODEV through Sandbox#eval must raise Errno::ENODEV " \
                 "in the script, numbered 19"
  end

  # A file with no data past a position answers ENXIO, so a script must be able to name it.
  # @behavior RF-015
  def test_a_script_names_enxio_as_linux_numbers_it
    number = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval("Errno::ENXIO.new.errno").value
    assert_equal ["Errno::ENXIO", 6], [rescued_class(Errno::ENXIO), number],
                 "an open whose Ruby Filesystem raises Errno::ENXIO through Sandbox#eval must raise Errno::ENXIO " \
                 "in the script, numbered 6"
  end

  # A script names each socket state as Linux numbers it; a file's code in
  # WASI 0.2 names no connected socket.
  # @behavior RF-015
  def test_a_script_names_einprogress_and_eisconn_as_linux_numbers_them
    numbers = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval("[Errno::EINPROGRESS::Errno, Errno::EISCONN::Errno]").value
    assert_equal [%w[Errno::EINPROGRESS Errno::EIO], [115, 106]],
                 [[rescued_class(Errno::EINPROGRESS), rescued_class(Errno::EISCONN)], numbers],
                 "an open whose Ruby Filesystem raises Errno::EINPROGRESS or Errno::EISCONN through Sandbox#eval " \
                 "must raise Errno::EINPROGRESS and Errno::EIO in the script, with the script's own " \
                 "Errno::EINPROGRESS and Errno::EISCONN numbered 115 and 106"
  end

  # @behavior RF-016
  def test_an_errno_kobako_names_no_failure_for_reaches_the_script_as_eio
    assert_equal "Errno::EIO", rescued_class(Errno::ENOMSG),
                 "an open whose Ruby Filesystem raises Errno::ENOMSG through Sandbox#eval must raise Errno::EIO " \
                 "in the script"
  end

  # A Ruby Filesystem whose stat names no identity.
  class StatsNoIdentity
    Stat = Data.define(:directory?, :size)

    def open(path, _flags) = raise(Errno::ENOENT, path)
    def stat(path) = Stat.new(path.empty?, 0)
  end

  # A stat must answer +ino+, zero being how it names no identity, so one
  # lacking the method fails the call.
  # @behavior RF-017
  def test_a_ruby_filesystems_stat_names_an_identity
    assert_equal "Errno::EIO", read_class(StatsNoIdentity.new),
                 "a read through Sandbox#eval of a Ruby Filesystem whose stat answers no ino must raise " \
                 "Errno::EIO in the script"
  end

  # A Ruby Filesystem whose root lists +names+.
  class ListsNames
    Stat = Data.define(:directory?, :size, :ino)

    def initialize(names) = @names = names
    def open(path, _flags) = raise(Errno::ENOENT, path)
    def children(_path) = @names
    def stat(path) = Stat.new(path.empty?, 0, path.empty? ? 1 : 2)
  end

  # Dir.children answers a Linux host's name as its bytes, whatever they spell.
  # @behavior RF-044
  def test_a_name_that_is_not_utf8_fails_the_listing_as_an_illegal_sequence
    filesystem = ListsNames.new(["f", "b\xFF".b.force_encoding(Encoding::UTF_8)])
    listed = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", filesystem)
                            .eval('begin; Dir.children("/data"); rescue SystemCallError => e; e.class.to_s; end').value

    assert_equal "Errno::EILSEQ", listed,
                 "Dir.children through Sandbox#eval of a Ruby Filesystem whose children answers a name no UTF-8 " \
                 "spells must raise Errno::EILSEQ in the script"
  end

  # A Ruby Filesystem whose open and children raise Errno::EIO, each call kept.
  class FailsEachCall
    Stat = Data.define(:directory?, :size, :ino)

    attr_reader :asked

    def initialize = @asked = []
    def open(*) = refuse(:open)
    def children(*) = refuse(:children)
    def stat(path) = Stat.new(path.empty?, 0, path.empty? ? 1 : 2)

    private

    def refuse(call)
      @asked << call
      raise Errno::EIO
    end
  end

  HOLDS_ONE_OPEN = 'file = File.open("/held/a"); begin; %s; rescue Errno::EIO; file.closed?; end'

  # A failure for want of a descriptor reads as EIO too, which the guest asks
  # past once a file it let go of closed.
  # @behavior RF-049
  def test_a_ruby_filesystem_that_fails_a_call_is_asked_once
    { 'File.open("/data/note")' => :open, 'Dir.children("/data")' => :children }.each do |script, call|
      filesystem = FailsEachCall.new
      box = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", filesystem)
                           .mount("/held", Kobako::Filesystem::Tmpfs.new("a" => ""))
      rescued = box.eval(format(HOLDS_ONE_OPEN, script)).value

      assert_equal [false, [call]], [rescued, filesystem.asked],
                   "#{script} on a Ruby Filesystem whose #{call} raises Errno::EIO must raise it, asking that once"
    end
  end

  private

  def rescued_class(error) = read_class(RaisesOnOpen.new(error))

  def read_class(filesystem)
    Kobako::Sandbox.new(wasm_path: REAL_WASM)
                   .mount("/data", filesystem)
                   .eval('begin; File.read("/data/note.txt"); rescue SystemCallError => e; e.class.to_s; end')
                   .value
  end
end
