# frozen_string_literal: true

# Files a host directory holds, each opened as a real ::File.
class OpensHostFiles
  def initialize(root) = @root = root
  def open(path, flags) = File.open(File.join(@root, path), flags)
  def stat(path) = File.stat(File.join(@root, path))
end
