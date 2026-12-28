# frozen_string_literal: true

require "test_helper"

# E2E — a value the guest has no room for, or no String long enough for, at
# each position it reads one: a run's arguments, a block's, and what a Service
# answers. Either is the run's own limit rather than a message gone wrong.
class TestE2EValueOutOfRoom < Minitest::Test
  include E2eGuestHelper

  LARGE = (0...40_000).to_h { |number| ["key #{number}", number] }.freeze
  TOO_LONG = ("x" * 1_300_000).freeze

  # Yields the value it is given, and answers it.
  class Echo
    def initialize(value) = @value = value
    def give = yield(@value)
    def get = @value
  end

  READS = {
    "a run's argument" => ->(sandbox, value) { sandbox.run(:Main, value) },
    "a block's argument" => ->(sandbox, _) { sandbox.eval("Echo.give { |value| value.size }") },
    "a Service's answer" => ->(sandbox, _) { sandbox.eval("Echo.get.size") }
  }.freeze

  # @behavior CD-063
  def test_a_value_past_the_memory_limit_ends_the_run_as_its_memory_limit
    READS.each do |position, read|
      error = assert_raises(Kobako::Error) { read.call(sandbox_giving(LARGE), LARGE) }

      assert_instance_of Kobako::MemoryLimitError, error,
                         "a Hash of 40,000 pairs as #{position}, under a 2 MiB memory_limit, must raise " \
                         "Kobako::MemoryLimitError, got: #{error.message}"
    end
  end

  # @behavior CD-063
  def test_guest_code_rescues_a_service_answer_past_the_memory_limit
    code = "begin; Echo.get; rescue NoMemoryError => e; e.class.to_s; end"

    assert_equal "NoMemoryError", sandbox_giving(LARGE).eval(code).value,
                 "a Service answering a Hash of 40,000 pairs, under a 2 MiB memory_limit, must raise " \
                 "NoMemoryError where the guest called it"
  end

  # @behavior CD-064
  def test_a_string_longer_than_the_guest_holds_is_refused_by_its_length
    READS.each do |position, read|
      error = assert_raises(Kobako::SandboxError) { read.call(sandbox_giving(TOO_LONG, 32 << 20), TOO_LONG) }

      assert_equal "string too long (len=1300000 max=1048576)", error.message,
                   "a String of 1,300,000 bytes as #{position} must be refused by its length and the limit"
    end
  end

  # @behavior CD-065
  def test_a_symbol_longer_than_a_guest_name_arrives_as_its_string
    kinds = [65_534, 65_535].map do |length|
      sandbox_giving(("a" * length).to_sym, 32 << 20).eval("v = Echo.get; [v.class.to_s, v.size]").value
    end

    assert_equal [["Symbol", 65_534], ["String", 65_535]], kinds,
                 "a Service's Symbol must reach the guest as one up to 65,534 bytes, and past it as a String " \
                 "of the same text"
  end

  private

  def sandbox_giving(value, memory_limit = 2 << 20)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit:).tap do |sandbox|
      sandbox.bind("Echo", Echo.new(value))
      sandbox.preload(code: "module Main; def self.call(value) = value.size; end", name: :Main)
    end
  end
end
