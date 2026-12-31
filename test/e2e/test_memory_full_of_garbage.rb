# frozen_string_literal: true

require "test_helper"

# E2E — calls made once Strings a script let go of fill the default
# +memory_limit+. mruby collects by its count of objects, so those Strings are
# still held as the call asks for room.
class TestE2EMemoryFullOfGarbage < Minitest::Test
  include E2eGuestHelper
  include MemoryFilling
  include NetworkLoopback

  # The default +memory_limit+.
  BUDGET = 4 << 20

  # Each fills the budget to another height, 40 KB apart from 3 MB to past it,
  # as a call fails only where what is left falls short of the room it takes.
  GARBAGE = (0...30).map { |step| "46.times { 'g' * 65_536 }; #{step * 10}.times { 'g' * 4_096 }" }.freeze

  # A service taking and giving Strings.
  class Texts
    def give = "r" * 200_000
    def take(text) = text.bytesize
  end

  SERVICE_CALLS = ["Texts.give", "20.times { Texts.give }", "100.times { Texts.take('x' * 65_536) }"].freeze

  # @behavior S-342
  def test_a_call_to_a_service_lands
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: BUDGET).bind("Texts", Texts.new)

    SERVICE_CALLS.each do |call|
      assert_empty refusals_of(call) { sandbox }, message_for(call)
    end
  end

  # @behavior S-347
  def test_a_reply_is_never_cut_short
    [40, 700, 1500].each do |size|
      sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: BUDGET)
                               .bind("Pairs", -> { (0...size).to_h { |at| [at, 1] } })

      assert_equal :full, kept_until_full(sandbox, "Pairs.call", size),
                   "a service answering #{size} pairs until the 4 MiB memory_limit is full must hand each Hash " \
                   "over whole"
    end
  end

  # @behavior S-347
  def test_a_symbol_answered_as_memory_runs_out_stays_one
    count = 0
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: BUDGET)
                             .bind("Name", -> { :"#{"n" * 1000}#{count += 1}" })

    assert_equal :full, kept_until_full(sandbox, "[Name.call].grep(Symbol)", 1),
                 "a service answering new Symbols until the 4 MiB memory_limit is full must hand each over as a Symbol"
  end

  # A service yielding +sizes+ bytes at a time, each more than the last.
  class Rows
    SIZES = (0...60).map { |step| 10_000 + (step * 4_000) }.freeze

    def each = SIZES.each { |size| yield "r" * size }
  end

  # @behavior S-342
  def test_a_value_a_service_yields_lands
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: BUDGET).bind("Rows", Rows.new)

    assert_empty refusals_of("Rows.each { |row| row }") { sandbox }, message_for("Rows.each { |row| row }")
  end

  FILE_CALLS = [
    "file.read", "file.read(300_000)", "file.gets(nil)", "file.pread(300_000, 0)",
    "100.times { out.write('x' * 65_536); out.rewind }"
  ].freeze

  # @behavior S-342
  def test_a_read_or_a_write_of_a_file_lands
    FILE_CALLS.each do |call|
      script = "file = File.open('/m/file'); out = File.open('/m/out', 'w'); #{call}"

      assert_empty refusals_of(script) { file_sandbox }, message_for(call)
    end
  end

  # @behavior S-342
  def test_a_read_of_a_socket_lands
    ["4.times { socket.read(1_000_000) }", "socket.gets", "socket.readpartial(65_536)"].each do |call|
      refusals = GARBAGE.flat_map do |garbage|
        with_sending_server { |port| refusals_of(on_socket(port, call), [garbage]) { socket_sandbox(port) } }
      end

      assert_empty refusals, message_for(call)
    end
  end

  # The first read leaves the rest of its 64 KB held, so the next one's buffer
  # doubles to just short of the length asked. Doubling once more would hold
  # 2 MiB beside the 1 MiB it grew from.
  # @behavior S-342
  def test_a_read_of_a_socket_takes_no_more_room_than_it_asks
    call = "socket.read(1_000); 3.times { socket.read(1_048_575) }"
    refusals = with_sending_server do |port|
      refusals_of(on_socket(port, call), [""]) { socket_sandbox(port) }
    end

    assert_empty refusals, "#{call} under a 4 MiB memory_limit must land"
  end

  # @behavior S-342
  def test_a_write_to_a_socket_lands
    call = "100.times { socket.write('x' * 65_536) }"
    refusals = GARBAGE.flat_map do |garbage|
      with_draining_server { |port| refusals_of(on_socket(port, call), [garbage]) { socket_sandbox(port) } }
    end

    assert_empty refusals, message_for(call)
  end

  # @behavior S-342
  def test_a_read_of_a_response_lands
    refusals = with_repeating_http_server("x" * 300_000) do |port|
      refusals_of("Net::HTTP.get('127.0.0.1', '/', #{port})") { http_sandbox(port, memory_limit: BUDGET) }
    end

    assert_empty refusals, message_for("Net::HTTP.get of 300 KB")
  end

  # @behavior S-342
  def test_a_read_of_a_responses_headers_lands
    refusals = with_repeating_http_server("", "x-long: #{"h" * 120_000}\r\n") do |port|
      refusals_of("Net::HTTP.get('127.0.0.1', '/', #{port})") { http_sandbox(port, memory_limit: BUDGET) }
    end

    assert_empty refusals, message_for("Net::HTTP.get answered 120 KB of headers")
  end

  private

  # The errors runs of +script+ after each of +garbage+ raise, each run in the
  # Sandbox the block answers.
  def refusals_of(script, garbage = GARBAGE)
    garbage.filter_map do |fill|
      yield.eval([fill, script, "nil"].join("\n"))
      nil
    rescue Kobako::Error => e
      "#{e.class}: #{e.message}"
    end
  end

  def message_for(call)
    "#{call}, after a run let go of Strings filling its 4 MiB memory_limit, must land whatever room is left"
  end

  def file_sandbox
    files = Kobako::Filesystem::Tmpfs.new("file" => "x" * 400_000)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: BUDGET).mount("/m", files, access: :read_write)
  end

  def socket_sandbox(port) = loopback_sandbox(port, memory_limit: BUDGET)

  def on_socket(port, call) = "socket = TCPSocket.new('127.0.0.1', #{port}); #{call}"
end
