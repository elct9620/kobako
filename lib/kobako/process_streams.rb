# frozen_string_literal: true

require_relative "catalog"

module Kobako
  # The standard streams of one Sandbox#open: what each was asked to be, and
  # the pipes between the Host App and the guest once the run starts.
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
    # handing it the guest's end of each stream, or +nil+, and the outputs
    # piped. Answers the Host App's ends and the Thread. The run takes the
    # guest's ends and closes them before the guest starts, so a piped output
    # reads its end once the run lets go of its own.
    def spawn(&run)
      ends = @modes.map { |name, mode| mode == :pipe ? open_pipe(name) : [nil, nil] }
      waiter = start(ends.map(&:last), &run)
      stdin, stdout, stderr = ends.map(&:first)
      [stdin, stdout, stderr, waiter]
    end

    private

    def start(guest_ends)
      piped_outputs = %i[out err].select { |name| @modes[name] == :pipe }
      Thread.new do
        Thread.current.report_on_exception = false
        yield(guest_ends, piped_outputs)
      ensure
        guest_ends.each { |io| io&.close }
      end
    end

    # The Host App's end and the guest's end of a new pipe for stream +name+.
    def open_pipe(name)
      reader, writer = IO.pipe
      name == :in ? [writer, reader] : [reader, writer]
    end
  end
end
