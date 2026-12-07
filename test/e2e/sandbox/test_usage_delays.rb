# frozen_string_literal: true

require "test_helper"

# E2E — the delays a run's usage names through the real Guest Binary, each a
# count and a total for the resource a pause waited on: a socket, a lock
# another run holds, or the GVL a run keeping it takes back. Together they
# never pass the time the run was paused.
class TestSandboxUsageDelays < Minitest::Test
  include E2eGuestHelper
  include Handshake
  include NetworkLoopback
  include NetworkSandboxes

  NAP = 0.05
  SLOW_GET = 'Net::HTTP.new("127.0.0.1", %<port>d).get("/").code'
  SELECT = "s = TCPSocket.new('127.0.0.1', %<port>d); IO.select([s], nil, nil, #{NAP}).nil?".freeze

  # @behavior S-272
  def test_a_wait_on_a_socket_counts_as_an_io_delay
    with_slow_http_server do |port|
      io = http_sandbox(port).eval(format(SLOW_GET, port: port)).usage.delays[:io]

      assert_operator io[:count], :>=, 1, "a guest's Net::HTTP to a slow server must count at least one io wait"
      assert_operator io[:total], :>, 0.0, "that io delay's total must be above zero"
    end
  end

  # @behavior S-277
  def test_a_wait_on_a_socket_that_times_out_still_counts_as_an_io_delay
    with_listening_server do |port|
      io = loopback_sandbox(port, profile: :permissive).eval(format(SELECT, port: port)).usage.delays[:io]

      assert_operator io[:count], :>=, 1,
                      "a guest's IO.select on a socket that never becomes ready must count an io wait as it times out"
    end
  end

  # @behavior S-273
  def test_a_wait_for_a_lock_another_run_holds_counts_as_a_lock_delay
    lock = waited_on_a_held_directory.usage.delays[:lock]

    assert_operator lock[:count], :>=, 1, "a run waiting on a directory another run holds must count a lock wait"
    assert_operator lock[:total], :>, 0.0, "that lock delay's total must be above zero"
  end

  # @behavior S-274
  def test_a_run_keeping_the_gvl_counts_its_waits_to_take_it_back
    script = "IO.select(nil, nil, nil, #{NAP}); 1"
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, profile: :permissive, gvl: :hold)

    assert_operator sandbox.eval(script).usage.delays[:gvl][:count], :>=, 1,
                    "a run keeping the GVL whose guest sleeps must count a wait to take the GVL back"
  end

  # @behavior S-275
  def test_the_delays_together_never_pass_the_paused_time
    with_listening_server do |port|
      usage = loopback_sandbox(port, profile: :permissive, gvl: :hold).eval(format(SELECT, port: port)).usage

      assert_operator usage.delays.values.sum { |delay| delay[:total] }, :<=, usage.wall_time - usage.cpu_time,
                      "the io, lock, and gvl totals of a run keeping the GVL must add up to at most " \
                      "wall_time less cpu_time"
    end
  end

  # @behavior S-313
  def test_a_runs_delays_cannot_be_changed
    delays = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval("1").usage.delays

    assert_predicate delays, :frozen?, "Usage#delays must answer a frozen Hash"
    assert delays.values.all? { |delay| delay.frozen? && delay.keys == %i[count total] },
           "each delay in Usage#delays must be a frozen {count:, total:}"
  end

  private

  # A loopback HTTP server that answers its one request after NAP seconds.
  def with_slow_http_server
    server = TCPServer.new("127.0.0.1", 0)
    thread = Thread.new { answer_late(server.accept) }
    yield server.addr[1]
  ensure
    thread&.join(5)
    server&.close
  end

  def answer_late(client)
    nil until client.gets.to_s.strip.empty?
    sleep(NAP)
    client.write("HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    client.close
  end

  # The Execution of a run that waited on a directory another run held, until
  # the other let it go.
  def waited_on_a_held_directory
    tmpfs = Kobako::Filesystem::Tmpfs.new
    release = Queue.new
    holder = hold_directory(tmpfs, release)
    looker = on(tmpfs)
    looking = Thread.new { looker.eval('File.exist?("/data/new")') }
    wait_until("the looker never waited on the directory") { looker.stat(:waiting_runs) == 1 }
    release << true
    holder.join
    looking.value
  end

  # A run changing /data whose mount's block waits on +release+, holding the
  # directory, once the block has begun.
  def hold_directory(tmpfs, release)
    holding = Queue.new
    holder = Thread.new { on(tmpfs) { holding << true and release.pop }.eval('File.write("/data/new", "x")') }
    holding.pop
    holder
  end

  # A Sandbox over +tmpfs+ at /data, running +on_change+ as a change asks.
  def on(tmpfs, &on_change)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", tmpfs, access: :read_write) do |_path, access|
      on_change&.call if access == :read_write
      true
    end
  end
end
