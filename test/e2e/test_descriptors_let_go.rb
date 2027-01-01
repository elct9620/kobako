# frozen_string_literal: true

require "test_helper"

# E2E — the files and sockets a script lets go of without closing: their
# descriptors come back once the script needs one, and never while a copy
# still stands for them.
class TestE2EDescriptorsLetGo < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  def with_files(sandbox)
    sandbox.mount("/m", Kobako::Filesystem::Tmpfs.new("a" => "hello"), access: :read_write)
  end

  def sandbox
    with_files(Kobako::Sandbox.new(wasm_path: REAL_WASM))
  end

  # Open files until one is refused, then let go of them all.
  FILL = <<~RUBY
    files = []
    begin
      loop { files << File.open("/m/a") }
    rescue Errno::EIO
      files = nil
    end
  RUBY

  # Each call that takes a descriptor, beside what it answers.
  FILE_CALLS = {
    'File.read("/m/a")' => "hello", 'File.write("/m/a", "hello")' => 5, 'File.truncate("/m/a", 5)' => 0,
    'Dir.children("/m")' => ["a"], 'Dir.glob("/m/*")' => ["/m/a"], 'Dir.empty?("/m")' => false,
    'Dir.new("/m").children' => ["a"]
  }.freeze

  # @behavior S-340
  def test_a_file_call_lands_past_files_let_go
    FILE_CALLS.each do |call, answer|
      assert_equal answer, sandbox.eval(FILL + call).value,
                   "#{call} must land after a script filled its open_file_limit with files it let go of unclosed"
    end
  end

  # Each kind of socket, opened and let go of more times than either cap holds.
  SOCKET_CALLS = [
    "20.times { TCPSocket.new('127.0.0.1', %<port>d) }", "20.times { UDPSocket.new }",
    "#{FILL}TCPSocket.new('127.0.0.1', %<port>d)"
  ].freeze

  # @behavior S-340
  def test_a_socket_opens_past_sockets_and_files_let_go
    SOCKET_CALLS.each do |call|
      result = with_peers(nil, count: 20) do |port, mock|
        box = with_files(loopback_sandbox(port, network: mock, connection_limit: nil))
        box.eval(format("#{call}\n:landed", port:)).value
      end

      assert_equal :landed, result,
                   "#{call} must land though the script closed none of the files and sockets it let go of"
    end
  end

  # @behavior S-340
  def test_a_lookup_lands_past_files_let_go
    lookup = "#{FILL}Addrinfo.tcp('localhost', 80).ip_port"

    assert_equal 80, with_files(localhost_sandbox(80)).eval(lookup).value,
                 "Addrinfo.tcp must look a name up after a script filled its open_file_limit with files it let go of"
  end

  # @behavior S-340
  def test_an_http_request_lands_past_files_let_go
    with_http_peer do |port, _requests, mock|
      get = "#{FILL}Net::HTTP.get('127.0.0.1', '/', #{port})"

      assert_equal "ok", with_files(http_sandbox(port, network: mock)).eval(get).value,
                   "Net::HTTP.get must land after a script filled its open_file_limit with files it let go of"
    end
  end

  COPIES = { "dup" => "file.dup", "IO.new" => "IO.new(file.fileno)" }.freeze

  # The original, then its copy, let go of and collected while the other reads.
  LET_GO = <<~RUBY
    def read_a_copy(file) = %<copy>s.read(1)
    def copy_of(file) = %<copy>s
    file = File.open("/m/a")
    first = read_a_copy(file)
    GC.start
    copy = copy_of(File.open("/m/a"))
    GC.start
    [first, file.read, copy.read]
  RUBY

  # @behavior S-341
  def test_a_file_reads_on_while_a_copy_is_collected
    COPIES.each do |name, copy|
      assert_equal %w[h ello hello], sandbox.eval(format(LET_GO, copy:)).value,
                   "a File must read on once its #{name} is collected, and its #{name} once the File is"
    end
  end

  WRAP_SCRIPT = <<~RUBY
    def wrapped = IO.new(TCPSocket.new("127.0.0.1", %<port>d).fileno)
    io = wrapped
    GC.start
    io.write("\\r\\n")
    io.read
  RUBY

  # @behavior S-341
  def test_a_socket_serves_an_io_past_its_own_collection
    with_answering_peers("abcdef") do |port, mock|
      assert_equal "abcdef", loopback_sandbox(port, network: mock).eval(format(WRAP_SCRIPT, port:)).value,
                   "an IO made from a TCPSocket's fileno must write and read once the TCPSocket is collected"
    end
  end
end
