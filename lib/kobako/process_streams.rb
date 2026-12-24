# frozen_string_literal: true

require_relative "catalog"
require_relative "process_waiter"

module Kobako
  # The standard streams of one Sandbox#open: what each was asked to be, and
  # the pipes between the host app and the guest once the run starts.
  class ProcessStreams # :nodoc:
    # What each stream may be; the first is its default.
    MODES = { in: %i[pipe null], out: %i[pipe capture], err: %i[pipe capture] }.freeze

    # +argv+ as the guest takes it: each a String of UTF-8 text. WASI hands
    # an argument over NUL-terminated, so one holding a NUL is refused, as
    # Process.spawn refuses it.
    def self.to_argv(argv)
      argv.map do |arg|
        raise TypeError, "argument must be a String, got #{arg.class}" unless arg.is_a?(String)
        raise ArgumentError, "string contains null byte" if arg.include?("\0")

        Catalog.to_utf8(arg, "argument")
      end
    end

    def initialize(modes)
      modes.each do |name, mode|
        next if MODES.fetch(name).include?(mode)

        raise ArgumentError, "#{name}: must be one of #{MODES.fetch(name).inspect}, got #{mode.inspect}"
      end
      @modes = modes
    end

    # Open a pipe for each piped stream and run +run+ on a Thread of its own,
    # handing it the guest's ends and the outputs piped. Answers the host
    # app's ends and the Thread. The guest's ends leave Ruby before that
    # Thread starts, so a child the caller forks next holds none of them, and
    # a piped output reads its end once the run lets go of its own.
    def spawn(&run)
      ends = @modes.map { |name, mode| mode == :pipe ? open_pipe(name) : [nil, nil] }
      waiter = start(Runtime::ChildPipes.take(ends.map(&:last)), &run)
      stdin, stdout, stderr = ends.map(&:first)
      [stdin, stdout, stderr, waiter]
    end

    private

    # A Thread stopped before its block begins runs no +ensure+, so what is
    # raised into the waiter lands only once the block stands.
    def start(guest_pipes)
      piped_outputs = %i[out err].select { |name| @modes[name] == :pipe }
      Thread.handle_interrupt(Object => :never) do
        ProcessWaiter.new do
          Thread.handle_interrupt(Object => :immediate) { yield(guest_pipes, piped_outputs) }
        ensure
          guest_pipes.close
        end
      end
    end

    # The host app's end and the guest's end of a new pipe for stream +name+.
    def open_pipe(name)
      reader, writer = IO.pipe
      name == :in ? [writer, reader] : [reader, writer]
    end
  end
end
