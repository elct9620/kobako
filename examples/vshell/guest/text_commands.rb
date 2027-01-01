# frozen_string_literal: true

module Vshell
  # The commands that read text, from the files named or from the pipe.
  # Each takes its words after the name and its Streams, and answers its
  # exit status.
  module TextCommands
    def self.echo(args, io)
      newline = args.first != "-n"
      args = args.drop(1) unless newline
      io.out << args.join(" ")
      io.out << "\n" if newline
      0
    end

    def self.head(args, io)
      flags, paths = Options.parse(args, ["n"])
      count = (flags["n"] || 10).to_i
      io.each_source("head", paths) { |_name, text| io.out << text.lines.first(count).join }
    end

    def self.tail(args, io)
      flags, paths = Options.parse(args, ["n"])
      count = (flags["n"] || 10).to_i
      io.each_source("tail", paths) { |_name, text| io.out << text.lines.last(count).join }
    end

    # wc [-l] [-w] [-c]: lines, words, and bytes, each file on a line and a
    # total after more than one.
    def self.wc(args, io)
      flags, paths = Options.parse(args)
      names = count_flags(flags)
      totals = Hash.new(0)
      status = io.each_source("wc", paths) { |name, text| io.out.puts(count_line(counts(text, totals), names, name)) }
      io.out.puts(count_line(totals, names, "total")) if paths.size > 1
      status
    end

    # The flags of the counts asked for, or all three when none is.
    def self.count_flags(flags)
      names = %w[l w c].select { |flag| flags[flag] }
      names.empty? ? %w[l w c] : names
    end

    def self.counts(text, totals)
      counts = { "l" => text.count("\n"), "w" => text.split.size, "c" => text.bytesize }
      counts.each { |flag, value| totals[flag] += value }
      counts
    end

    def self.count_line(counts, count_flags, name)
      (count_flags.map { |flag| counts[flag].to_s.rjust(7) } + [name].compact).join(" ")
    end
  end

  # grep [-i] [-n] [-v] [-c] [-l] [-r] [-F] pattern [path...]: the lines
  # that match, from the files named, the files beneath a directory with
  # -r, or the pipe. Answers 0 on a match, 1 on none, and 2 on an error.
  class Grep
    def self.call(args, io)
      flags, rest = Options.parse(args)
      return io.fail("grep", "usage: grep [-inrvclF] pattern [path...]", 2) if rest.empty?

      new(flags, rest.shift, io).run(rest)
    end

    def initialize(flags, source, io)
      @flags = flags
      @io = io
      source = Regexp.escape(source) if flags["F"]
      @regexp = Regexp.new(source, flags["i"] ? Regexp::IGNORECASE : 0)
      @invert = flags["v"] == true
      @found = false
    end

    def run(paths)
      paths = recursive(paths.empty? ? ["."] : paths) if @flags["r"]
      @named = @flags["r"] || paths.size > 1
      status = @io.each_source("grep", paths) { |name, text| report(matches(text), name) }
      return 2 unless status.zero?

      @found ? 0 : 1
    end

    private

    # Every file beneath each directory named, and each file named.
    def recursive(paths)
      paths.flat_map do |path|
        next [path] unless File.directory?(path)

        Dir.glob(File.join(path, "**", "*")).select { |entry| File.file?(entry) }
      end
    end

    # [line number, line] for each line that matches, or each that does not
    # with -v.
    def matches(text)
      hits = []
      text.lines.each_with_index do |line, index|
        hits << [index + 1, line] if @regexp.match?(line) != @invert
      end
      hits
    end

    # Write +hits+ as -l, -c, or -n ask.
    def report(hits, name)
      @found ||= !hits.empty?
      out = @io.out
      if @flags["l"] then hits.empty? || out.puts(name || "(standard input)")
      elsif @flags["c"] then out.puts("#{prefix(name)}#{hits.size}")
      else hits.each { |number, line| out.puts(line_of(name, number, line)) }
      end
    end

    def line_of(name, number, line)
      "#{prefix(name)}#{"#{number}:" if @flags["n"]}#{line}"
    end

    def prefix(name)
      @named && name ? "#{name}:" : ""
    end
  end
end
