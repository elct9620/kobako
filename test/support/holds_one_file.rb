# frozen_string_literal: true

# A Ruby filesystem holding one file, +f+, whose stat is +file_stat+ and
# whose open answers +opened+. Without +opened+, opening it fails the test.
class HoldsOneFile
  def initialize(file_stat, opened = nil)
    @file_stat = file_stat
    @opened = opened
  end

  def open(_path, _flags) = @opened || raise("the object's open must not be asked")

  def children(_path) = ["f"]

  def stat(path)
    return FilesystemStat.new(directory: true, size: 0, ino: 1) if path.empty?
    raise Errno::ENOENT, path unless path == "f"

    @file_stat
  end
end
