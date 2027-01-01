# frozen_string_literal: true

require "test_helper"
require "support/holds_one_file"

# E2E — what a guest reads of an entry a Filesystem written in Ruby reports.
# The real Guest Binary reads no time and no inode number from a listing, so a
# fixture guest answers each number preview1 hands it.
class TestE2ERubyFilesystemStat < Minitest::Test
  include E2eGuestHelper

  FIXTURE = TestPaths.fixture("minimal_stat_fields.wat")
  # 1,000 seconds and 500 nanoseconds past the epoch, as preview1 counts them.
  # Windows keeps a time to 100 nanoseconds, so the literal holds there too.
  TIMESTAMP = 1_000_000_000_500
  # The one file each Filesystem here holds.
  FILE_STAT = FilesystemStat.new(directory: false, size: 5, ino: 42)

  Fields = Data.define(:errnos, :path, :open, :listed) do
    def self.from(answer) = new(errnos: answer[0, 4], path: answer[4, 5], open: answer[9, 5], listed: answer[14])
  end

  # A stat recording all a +File::Stat+ does beyond what a Filesystem must.
  RecordingStat = Data.define(:directory, :size, :ino, :nlink, :atime, :mtime, :ctime) do
    def directory? = directory
  end

  def recording_stat(nlink:)
    time = Time.at(1000, 500, :nsec)
    RecordingStat.new(directory: false, size: 5, ino: 42, nlink:, atime: time, mtime: time, ctime: time)
  end

  def setup
    super
    require_fixture(FIXTURE)
  end

  def fields(filesystem, profile:)
    Fields.from(Kobako::Sandbox.new(wasm_path: FIXTURE, profile:).mount("/", filesystem).eval("").value)
  end

  def bare_file = StringIO.new(+"hello")

  # A file open answers for itself rather than asking its path's stat, so its
  # inode number comes from what its lookup recorded.
  # @behavior RF-028
  def test_an_open_file_keeps_the_identity_its_lookup_recorded
    result = fields(HoldsOneFile.new(FILE_STAT, bare_file), profile: :permissive)

    assert_equal [0, 0, 0, 0], result.errnos, "each preview1 call the fixture makes must succeed"
    refute_equal 0, result.open[0],
                 "fd_filestat_get of a file a Ruby Filesystem opened, through a permissive guest, must name an inode " \
                 "number"
    assert_equal result.path[0], result.open[0],
                 "fd_filestat_get and path_filestat_get of one file a Ruby Filesystem holds must answer one inode " \
                 "number"
  end

  # A +::File+ answers +stat+, so a Filesystem handing one on reports all of it.
  # @behavior RF-029
  def test_an_open_file_answering_stat_reports_its_times_and_names
    file = bare_file
    opened_stat = recording_stat(nlink: 3)
    file.define_singleton_method(:stat) { opened_stat }
    result = fields(HoldsOneFile.new(FILE_STAT, file), profile: :permissive)

    assert_equal [3, TIMESTAMP, TIMESTAMP, TIMESTAMP], result.open[1, 4],
                 "fd_filestat_get of a file answering stat, through a Ruby Filesystem, must report the count of " \
                 "names and the three times it records"
  end

  # @behavior RF-029
  def test_an_open_file_without_stat_reports_one_name_and_no_time
    result = fields(HoldsOneFile.new(recording_stat(nlink: 3), bare_file), profile: :permissive)

    assert_equal [1, 0, 0, 0], result.open[1, 4],
                 "fd_filestat_get of a file with no stat, through a Ruby Filesystem, must report one name and time " \
                 "zero rather than what its path's stat says"
  end

  # The hash is drawn per process, so only agreement and its absence are
  # literal: a Ruby Filesystem names a listed entry as a stat of it does.
  # @behavior RT-183
  def test_a_permissive_guest_reads_one_inode_number_in_a_stat_and_a_listing
    result = fields(HoldsOneFile.new(FILE_STAT, bare_file), profile: :permissive)

    refute_equal 0, result.listed,
                 "fd_readdir of a Ruby Filesystem's directory through a permissive guest must name an inode number"
    assert_equal result.path[0], result.listed,
                 "fd_readdir and path_filestat_get of one file a Ruby Filesystem holds must answer one inode number"
  end

  # @behavior RT-183
  def test_a_hermetic_guest_reads_one_number_of_its_own_for_a_ruby_filesystems_file
    result = fields(HoldsOneFile.new(FILE_STAT, bare_file), profile: :hermetic)
    numbers = [result.path[0], result.open[0], result.listed]

    assert_equal 1, numbers.uniq.size,
                 "path_filestat_get, fd_filestat_get, and fd_readdir of a Ruby Filesystem's file through a hermetic " \
                 "guest must answer one inode number"
    refute_includes [0, 42], numbers.first,
                    "a hermetic guest's inode number of a Ruby Filesystem's file must be its Invocation's own, " \
                    "neither none nor the number the Ruby object reports"
  end

  # @behavior RF-031
  def test_a_stat_reports_the_times_and_names_it_records
    filesystem = -> { HoldsOneFile.new(recording_stat(nlink: 3), bare_file) }

    assert_equal [3, TIMESTAMP, TIMESTAMP, TIMESTAMP], fields(filesystem.call, profile: :permissive).path[1, 4],
                 "path_filestat_get through a permissive guest must read the count of names and the times a Ruby " \
                 "Filesystem's stat records"
    assert_equal [3, 0, 0, 0], fields(filesystem.call, profile: :hermetic).path[1, 4],
                 "path_filestat_get through a hermetic guest must read the count of names a Ruby Filesystem's stat " \
                 "records, and every time at the epoch"
  end

  # @behavior RF-031
  def test_a_stat_recording_neither_reports_one_name_and_time_zero
    result = fields(HoldsOneFile.new(FILE_STAT, bare_file), profile: :permissive)

    assert_equal [1, 0, 0, 0], result.path[1, 4],
                 "path_filestat_get of a Ruby Filesystem's stat answering no nlink and no time must read one name " \
                 "and time zero"
  end

  # The file +f+, a listing naming +names+ too, and the paths asked about.
  class ListsNames < HoldsOneFile
    attr_reader :stat_paths

    def initialize(names)
      super(FILE_STAT, StringIO.new(+"hello"))
      @names = names
      @stat_paths = []
    end

    def children(_path) = @names

    def stat(path)
      @stat_paths << path
      super
    end
  end

  # Preview1's code for an I/O error, as a guest reads it.
  EIO = 29

  # @behavior RF-037
  def test_a_listed_name_gone_by_its_stat_leaves_the_listing
    result = fields(ListsNames.new(%w[f gone]), profile: :permissive)

    assert_equal 0, result.errnos[3],
                 "fd_readdir of a Ruby Filesystem listing a name its stat no longer finds must succeed"
    refute_equal 0, result.listed, "fd_readdir of a Ruby Filesystem must still list the file its stat finds"
  end

  # The object may resolve what it is asked, so a listed path it was asked about
  # would tell the guest whether that path exists for the object.
  # @behavior RF-038
  def test_a_name_no_directory_can_hold_is_not_asked_about
    ["../../etc/passwd", "a\0b"].each do |name|
      filesystem = ListsNames.new(["f", name])
      result = fields(filesystem, profile: :permissive)

      assert_equal EIO, result.errnos[3], "fd_readdir of a Ruby Filesystem listing #{name.inspect} must answer EIO"
      refute_includes filesystem.stat_paths, name,
                      "fd_readdir of a Ruby Filesystem listing #{name.inspect} must not ask its stat about it"
    end
  end
end
