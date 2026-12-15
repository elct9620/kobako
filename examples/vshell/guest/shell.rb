# frozen_string_literal: true

module Vshell
  # Runs one command line at a time and keeps what a shell keeps between
  # them: the working directory, which the process holds, and the last
  # status.
  class Shell
    # Each name's module and method; mruby here has no Method objects.
    COMMANDS = {
      "pwd" => [FileCommands, :pwd], "cd" => [FileCommands, :cd], "ls" => [FileCommands, :ls],
      "cat" => [FileCommands, :cat], "find" => [FileCommands, :find], "mkdir" => [FileCommands, :mkdir],
      "touch" => [FileCommands, :touch], "rm" => [FileCommands, :rm],
      "echo" => [TextCommands, :echo], "head" => [TextCommands, :head], "tail" => [TextCommands, :tail],
      "wc" => [TextCommands, :wc], "grep" => [Grep, :call], "help" => [Help, :call]
    }.freeze

    def initialize
      @status = 0
    end

    # [status, stdout, stderr] of one line.
    def run(line)
      out = Sink.new
      err = Sink.new
      Parser.new(Lexer.new(line).tokens).list.each do |connector, pipeline|
        next if (connector == "&&" && !@status.zero?) || (connector == "||" && @status.zero?)

        @status = pipe(pipeline, out, err)
      end
      [@status, out, err]
    rescue ArgumentError => e
      err.puts("vshell: #{e.message}")
      [@status = 2, out, err]
    end

    private

    # Each command reads what the one before it wrote; the last writes to
    # +out+. The pipeline's status is the last command's.
    def pipe(pipeline, out, err)
      input = nil
      status = 0
      pipeline.each do |command|
        sink = Sink.new
        status = redirect(command, input, sink, err)
        input = sink.to_s
      end
      out << input
      status
    end

    # Run +command+ with its < reading a file in place of the pipe, and its
    # > or >> taking what it writes.
    def redirect(command, input, sink, err)
      command[:redirects].each { |op, path| input = File.read(path) if op == "<" }
      status = call(command[:argv], Streams.new(input, sink, err))
      command[:redirects].each { |op, path| write(op, path, sink) unless op == "<" }
      status
    rescue SystemCallError => e
      err.puts("vshell: #{e.message}")
      1
    end

    # The file takes what the command wrote, so nothing flows on down the
    # pipe.
    def write(operator, path, sink)
      text = sink.to_s
      text = File.read(path) + text if operator == ">>" && File.exist?(path)
      File.write(path, text)
      sink.clear
    end

    def call(argv, io)
      name, *args = argv
      receiver, method = COMMANDS[name]
      return io.fail("vshell", "#{name}: command not found", 127) unless receiver

      receiver.__send__(method, args, io)
    rescue StandardError => e
      io.fail(name, e.message)
    end
  end
end

# The guest's main: one line in, one framed answer out. A frame is a header
# line, "\x1e<status> <stdout bytes> <stderr bytes> <cwd>", and then those
# bytes, so the host reads exactly one answer per line it wrote. The loop
# ends when the host closes standard input.
$stdout.sync = true
Dir.chdir(ARGV.first || Vshell::FileCommands::HOME)
shell = Vshell::Shell.new
while (line = $stdin.gets)
  status, out, err = shell.run(line.chomp)
  $stdout.write("\x1e#{status} #{out.to_s.bytesize} #{err.to_s.bytesize} #{Dir.pwd}\n#{out}#{err}")
end
