#!/usr/bin/env ruby
# frozen_string_literal: true

# vshell: a bash-like shell for agents, written in mruby and run inside the
# sandbox as one long-lived process that reads a command line at a time.
#
# The lesson this example encodes
# -------------------------------
# `Sandbox#open` runs the guest as a process and pipes its standard input,
# so the guest can loop on `gets` as a shell does. Its working directory
# lives in the process, so `cd` holds from one line to the next:
#
#   host ── a command line ──> stdin ──> guest: while (line = gets)
#        <── a frame: status, stdout, stderr, cwd ── stdout ──┘
#
# The shell reaches only /workspace, an Overlay over a host directory: it
# reads the real files, and what it writes stays in memory, never on the
# host. The CPU, wall-clock, and memory limits count the whole process, so
# a runaway command ends it; the host then reports exit 124 and starts a
# new process in the same directory.
#
# Usage:
#   curl -L -o examples/vshell/kobako+regexp-unicode-0.35.0.wasm \
#     https://github.com/elct9620/kobako/releases/download/v0.35.0/kobako+regexp-unicode-0.35.0.wasm
#   ruby examples/vshell/app.rb                 # type commands yourself
#   ruby examples/vshell/app.rb --agent         # ask a model that calls the shell
#   ruby examples/vshell/app.rb --dir ~/project # another directory as /workspace
#
# From a clone of the kobako repository, prefix with `bundle exec` so the
# local checkout is used instead of the released gem.

require "optparse"

# grep needs Regexp, and grep -i the variant with Unicode case folding.
options = { dir: __dir__, wasm: File.join(__dir__, "kobako+regexp-unicode-0.35.0.wasm"), timeout: 600.0,
            cpu_timeout: 5.0 }
OptionParser.new do |opts|
  opts.on("--agent", "Ask a model, which runs the shell as its bash tool") { options[:agent] = true }
  opts.on("--dir DIR", "Host directory shown at /workspace; writes stay in memory") do |dir|
    options[:dir] = File.expand_path(dir)
  end
  opts.on("--wasm PATH", "Guest Binary with case-insensitive Regexp, for grep") { |path| options[:wasm] = path }
  opts.on("--timeout SECONDS", Float, "Wall-clock seconds one session may live") { |s| options[:timeout] = s }
  opts.on("--cpu-timeout SECONDS", Float, "Guest CPU seconds one session may spend") { |s| options[:cpu_timeout] = s }
end.parse!

require "bundler/inline"

gemfile do
  source "https://rubygems.org"
  gem "kobako", "~> 0.35.0"
  gem "reline"
  gem "ruby_llm", "~> 2.1" if options[:agent]
end

require "kobako"
require "reline"

unless File.exist?(options[:wasm])
  abort "Guest Binary not found at #{options[:wasm]}; download it as the usage above shows"
end

# Host pieces are nested under VshellHost so the file carries a single
# top-level constant and reads top-down.
module VshellHost
  # The shell's source: the guest files in the order each needs the last.
  PROGRAM = %w[support lexer parser file_commands text_commands help shell].map do |name|
    File.read(File.join(__dir__, "guest", "#{name}.rb"))
  end.join("\n")

  Result = Data.define(:stdout, :stderr, :exit_code)

  # One shell process, kept across lines, and started again in the same
  # directory when a line ends it.
  class Session
    attr_reader :cwd

    def initialize(sandbox)
      @sandbox = sandbox
      @cwd = "/workspace"
      start
    end

    # Run one command line; a Result as just-bash's exec answers.
    def run(line)
      return Result.new("", "vshell: one line at a time\n", 2) if line.include?("\n")

      @stdin.puts(line)
      read_frame || restart
    rescue IOError, SystemCallError
      restart
    end

    def close
      @stdin.close
      @waiter.value
    rescue IOError, Kobako::TrapError
      nil
    end

    private

    def start
      @stdin, @stdout, _, @waiter = @sandbox.open("-e", PROGRAM, @cwd, err: :capture)
    end

    # The answer to the line just written, or nil when the process ended.
    def read_frame
      header = @stdout.gets
      return unless header&.start_with?("\x1e")

      status, out_bytes, err_bytes, @cwd = header[1..].chomp.split(" ", 4)
      Result.new(read_text(out_bytes), read_text(err_bytes), status.to_i)
    end

    def read_text(bytes)
      @stdout.read(bytes.to_i).to_s.force_encoding(Encoding::UTF_8)
    end

    # Report why the process ended, as timeout(1) reports a command it
    # killed, and start another where the last one stood.
    def restart
      reason = ending
      start
      Result.new("", "vshell: #{reason}; a new session starts in #{@cwd}\n", 124)
    end

    def ending
      status = @waiter.value
      "the session exited with #{status.exitstatus} #{status.execution.stderr}".strip
    rescue Kobako::TrapError => e
      e.message
    end
  end
end

require_relative "console"

# A shell holds whole files in memory as cat and grep read them, so the
# session gets more than the default few MiB.
sandbox = Kobako::Sandbox.new(wasm_path: options[:wasm], timeout: options[:timeout],
                              cpu_timeout: options[:cpu_timeout], memory_limit: 64 << 20)
workspace = Kobako::Filesystem::Overlay.new(
  lower: [Kobako::Filesystem::Bind.new(options[:dir])], # read, never written
  upper: Kobako::Filesystem::Tmpfs.new                  # takes every change, in memory
)
sandbox.mount("/workspace", workspace, access: :read_write)
session = VshellHost::Session.new(sandbox)

if options[:agent]
  require_relative "agent"
  VshellHost::Agent.run(session)
else
  VshellHost::Terminal.run(session)
end
session.close
