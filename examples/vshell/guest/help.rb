# frozen_string_literal: true

module Vshell
  # What each command takes and does, one line each. A line begins with
  # the command's name, so whoever reads the list, a person or the host's
  # completion, finds every command here.
  module Help
    USAGE = {
      "pwd" => "pwd                              print the working directory",
      "cd" => "cd [dir]                         change directory; none returns to /workspace",
      "ls" => "ls [-al] [path...]               list a directory; -a hidden, -l kind and size",
      "cat" => "cat [-n] [file...]               print files or the pipe; -n numbers lines",
      "head" => "head [-n N] [file...]            the first N lines, 10 by default",
      "tail" => "tail [-n N] [file...]            the last N lines, 10 by default",
      "wc" => "wc [-lwc] [file...]              count lines, words, and bytes",
      "grep" => "grep [-inrvclF] pattern [path...] lines that match a Regexp",
      "find" => "find [path] [-name glob] [-type f|d] entries beneath a path",
      "echo" => "echo [-n] [word...]              print words; -n drops the newline",
      "mkdir" => "mkdir [-p] dir...                make directories; -p makes parents",
      "touch" => "touch file...                    create empty files",
      "rm" => "rm [-rf] path...                 remove; -r directories, -f missing ones",
      "help" => "help [command]                   this list, or one command's line"
    }.freeze

    SYNTAX = "Join with | > >> < && || ; and quote with ' \" or \\. Writes stay in memory.\n"

    def self.call(args, io)
      return list(io) if args.empty?

      args.inject(0) do |status, name|
        next io.fail("help", "#{name}: no such command") unless USAGE[name]

        io.out.puts(USAGE[name])
        status
      end
    end

    def self.list(io)
      USAGE.each_value { |line| io.out.puts(line) }
      io.out << SYNTAX
      0
    end
  end
end
