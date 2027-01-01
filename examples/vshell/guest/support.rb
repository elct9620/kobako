# frozen_string_literal: true

module Vshell
  # What one command writes to, kept as text so a pipe hands it to the next
  # command and the shell frames it for the host once the line ends.
  class Sink
    def initialize
      @text = String.new
    end

    def <<(text)
      @text << text.to_s
      self
    end

    def puts(line)
      text = line.to_s
      @text << text
      @text << "\n" unless text.end_with?("\n")
    end

    def to_s
      @text
    end

    # Start over with nothing written; text handed out before stays as it
    # was.
    def clear
      @text = String.new
    end
  end

  # A command's three streams: the text piped in (nil when none), and where
  # its output and its complaints go.
  class Streams
    attr_reader :input, :out, :err

    def initialize(input, out, err)
      @input = input
      @out = out
      @err = err
    end

    # Report +message+ as +command+ does and answer the failing status.
    def fail(command, message, status = 1)
      @err.puts("#{command}: #{message}")
      status
    end

    # Yield [name, text] for each file named, or [nil, input] when none is,
    # as cat and grep read. Answers 0, or 1 when a file could not be read.
    def each_source(command, paths, &)
      if paths.empty?
        yield(nil, @input.to_s)
        return 0
      end

      paths.inject(0) { |status, path| read_source(command, path, &) || status }
    end

    private

    def read_source(command, path)
      return fail(command, "#{path}: Is a directory") if File.directory?(path)

      yield(path, File.read(path))
      nil
    rescue SystemCallError
      fail(command, "#{path}: No such file or directory")
    rescue StandardError => e
      # One file the guest cannot hold, such as one past its string limit,
      # fails alone; the rest are still read.
      fail(command, "#{path}: #{e.message}")
    end
  end

  # Reads a command's flags as getopt does: "-ln" sets l and n, one of
  # +value_flags+ takes the rest of its word or the next word, and "--" ends
  # them.
  module Options
    def self.parse(args, value_flags = [])
      flags = {}
      rest = []
      words = args.dup
      while (arg = words.shift)
        break rest.concat(words) if arg == "--"
        next rest << arg unless arg.start_with?("-") && arg.size > 1

        read_cluster(arg[1..], words, value_flags, flags)
      end
      [flags, rest]
    end

    def self.read_cluster(cluster, words, value_flags, flags)
      cluster.size.times do |index|
        name = cluster[index]
        next flags[name] = true unless value_flags.include?(name)

        tail = cluster[(index + 1)..]
        flags[name] = tail.empty? ? words.shift : tail
        break
      end
    end
  end
end
