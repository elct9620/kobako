# frozen_string_literal: true

# A whole conversation with a process +Sandbox#open+ started: what it reads,
# what it writes, and how it ends.
module ProcessConversation
  include GuestGuard
  include Handshake

  # Open +argv+ over +target+ with every stream piped, write +input+ and close
  # the stdin, and answer the stdout, the stderr, and the ProcessStatus.
  def converse(argv, input = "", target: sandbox)
    stdin, stdout, stderr, waiter = target.open(*argv)
    within("the process's output and its end") do
      offer(stdin, input)
      [stdout.read, stderr.read, waiter.value]
    end
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end

  # Write +input+ to +stdin+ and close it. A process that ends before reading
  # its stdin refuses the write, as a pipe with no reader does.
  def offer(stdin, input)
    stdin.write(input)
  rescue Errno::EPIPE
    nil
  ensure
    stdin.close
  end
end
