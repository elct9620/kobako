# frozen_string_literal: true

# One note held in a String, its file opened as +file_class+.
class OpensNote
  attr_reader :note

  def initialize(file_class, note: "hello")
    @note = +note
    @file_class = file_class
  end

  def open(_path, _flags) = @file_class.new(@note)
  def stat(path) = FilesystemStat.new(directory: path.empty?, size: @note.bytesize, ino: path.empty? ? 1 : 2)
end
