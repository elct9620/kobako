# frozen_string_literal: true

require_relative "workloads"

module Kobako
  module Bench
    # The Filesystems the filesystem rows mount, each holding the same page
    # the other file rows read, so a row differs from its neighbour only in
    # the part it varies.
    module Filesystem
      # A Filesystem written in Ruby, as a Host App writes one: files held
      # in a Hash, flat beneath the root and read-only.
      class HashFiles
        # What +stat+ answers for an entry.
        Stat = Data.define(:directory, :size, :ino) do
          def directory? = directory
        end

        # One open file, answering the reads a file needs.
        Entry = Data.define(:content) do
          def pread(length, offset) = content.byteslice(offset, length)

          def size = content.bytesize
        end

        def initialize(files)
          @files = files.transform_values(&:b)
          @inos = @files.keys.each_with_index.to_h { |path, index| [path, index + 2] }
        end

        def open(path, _flags) = Entry.new(@files.fetch(path) { raise Errno::ENOENT, path })

        def stat(path)
          return Stat.new(directory: true, size: 0, ino: 1) if path.empty?

          Stat.new(directory: false, size: @files.fetch(path) { raise Errno::ENOENT, path }.bytesize,
                   ino: @inos.fetch(path))
        end
      end

      module_function

      # A Tmpfs holding the page at +path+ beneath its root.
      def tmpfs(path = "page.txt") = Kobako::Filesystem::Tmpfs.new(path => Workloads::WebFetch::PAGE)

      # An Overlay of +layers+ read-only Tmpfs Layers under an upper Tmpfs,
      # the page in the bottom Layer and every other Layer empty.
      def overlay(layers)
        lower = Array.new(layers - 1) { Kobako::Filesystem::Tmpfs.new } << tmpfs
        Kobako::Filesystem::Overlay.new(lower: lower, upper: Kobako::Filesystem::Tmpfs.new)
      end

      # A Tmpfs holding +count+ empty files in its root.
      def directory(count) = Kobako::Filesystem::Tmpfs.new(Array.new(count) { |i| ["entry-#{i}", ""] }.to_h)
    end
  end
end
