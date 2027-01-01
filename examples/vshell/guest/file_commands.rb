# frozen_string_literal: true

module Vshell
  # The commands that walk and change the filesystem. Each takes its words
  # after the name and its Streams, and answers its exit status. Paths are
  # the guest's own, so nothing reaches past what the host mounted.
  module FileCommands
    HOME = "/workspace"

    def self.pwd(_args, io)
      io.out.puts(Dir.pwd)
      0
    end

    def self.cd(args, io)
      Dir.chdir(args.first || HOME)
      0
    rescue SystemCallError
      io.fail("cd", "#{args.first}: No such file or directory")
    end

    def self.ls(args, io)
      flags, paths = Options.parse(args)
      paths = ["."] if paths.empty?
      paths.inject(0) do |status, path|
        io.out.puts("#{path}:") if paths.size > 1 && File.directory?(path)
        list(path, flags, io) || status
      end
    end

    def self.list(path, flags, io)
      return io.fail("ls", "#{path}: No such file or directory", 2) unless File.exist?(path)

      entries(path, flags["a"]).each do |full, name|
        io.out.puts(flags["l"] ? entry(full, name) : name)
      end
      nil
    end

    # [full path, shown name] for what ls lists at +path+: the file itself,
    # or a directory's children, the hidden ones only with +all+.
    def self.entries(path, all)
      return [[path, path]] unless File.directory?(path)

      names = Dir.children(path).sort
      names = names.reject { |name| name.start_with?(".") } unless all
      names.map { |name| [File.join(path, name), name] }
    end

    # One line of ls -l: the kind, the size, and the name, a directory's
    # with a trailing slash.
    def self.entry(full, name)
      return "d #{"0".rjust(8)} #{name}/" if File.directory?(full)

      "- #{File.size(full).to_s.rjust(8)} #{name}"
    end

    def self.cat(args, io)
      flags, paths = Options.parse(args)
      io.each_source("cat", paths) do |_name, text|
        io.out << (flags["n"] ? number_lines(text) : text)
      end
    end

    def self.number_lines(text)
      number = 0
      text.lines.map { |line| "#{(number += 1).to_s.rjust(6)}\t#{line}" }.join
    end

    # find [path] [-name pattern] [-type f|d]: the path and every entry
    # beneath it, filtered.
    def self.find(args, io)
      root = args.first && !args.first.start_with?("-") ? args.shift : "."
      return io.fail("find", "#{root}: No such file or directory") unless File.exist?(root)

      tests = {}
      args.each_slice(2) { |test, value| tests[test] = value }
      walk(root).each { |path| io.out.puts(path) if found?(path, tests) }
      0
    end

    # +root+ and every entry beneath it, as find visits them.
    def self.walk(root)
      [root] + Dir.glob(File.join(root, "**", "*"))
    end

    def self.found?(path, tests)
      name = tests["-name"]
      return false if name && !Glob.match?(name, File.basename(path))

      case tests["-type"]
      when "f" then File.file?(path)
      when "d" then File.directory?(path)
      else true
      end
    end

    def self.mkdir(args, io)
      flags, paths = Options.parse(args)
      paths.inject(0) do |status, path|
        flags["p"] ? make_parents(path) : Dir.mkdir(path)
        status
      rescue SystemCallError => e
        io.fail("mkdir", "#{path}: #{e.message}")
      end
    end

    def self.make_parents(path)
      parts = path.split("/")
      parts.size.times do |index|
        prefix = parts[0..index].join("/")
        Dir.mkdir(prefix) unless prefix.empty? || File.directory?(prefix)
      end
    end

    def self.touch(args, io)
      args.inject(0) do |status, path|
        File.write(path, "") unless File.exist?(path)
        status
      rescue SystemCallError => e
        io.fail("touch", "#{path}: #{e.message}")
      end
    end

    def self.rm(args, io)
      flags, paths = Options.parse(args)
      paths.inject(0) do |status, path|
        remove(path, flags, io) || status
      end
    end

    # nil once +path+ is gone, or rm's failing status. With -f a missing
    # path is no failure.
    def self.remove(path, flags, io)
      return if !File.exist?(path) && flags["f"]
      return io.fail("rm", "#{path}: No such file or directory") unless File.exist?(path)
      return io.fail("rm", "#{path}: Is a directory") if File.directory?(path) && !flags["r"]

      remove_tree(path)
      nil
    rescue SystemCallError => e
      io.fail("rm", "#{path}: #{e.message}")
    end

    def self.remove_tree(path)
      return File.delete(path) unless File.directory?(path)

      Dir.children(path).each { |name| remove_tree(File.join(path, name)) }
      Dir.rmdir(path)
    end
  end

  # A shell glob's *, ?, and [...] as a Regexp, for find -name.
  module Glob
    def self.match?(pattern, name)
      source = pattern.chars.map do |char|
        case char
        when "*" then ".*"
        when "?" then "."
        when "[", "]" then char
        else Regexp.escape(char)
        end
      end
      Regexp.new("\\A#{source.join}\\z").match?(name)
    end
  end
end
