# frozen_string_literal: true

require "test_helper"

# E2E — the most values one guest payload may make the host build, the
# codec's own 262144 whatever the memory cap.
class TestSandboxValueBudget < Minitest::Test
  include GuestGuard

  REAL_WASM = TestPaths.data("kobako.wasm")
  # 1 + 512 arrays + 512 * 511 Integers = 262145 values, one past the
  # budget; popping one Integer leaves exactly 262144.
  PAST_BUDGET = "Array.new(512) { Array.new(511, 0) }"
  AT_BUDGET = "a = #{PAST_BUDGET}; a[0].pop; a".freeze
  NAN_KEYS = "h = {}; %d.times { h[0.0 / 0.0] = 0 }; h"
  # Arrays of 10 elements spelling 0 to 999 in binary, by the two values given.
  BINARY_KEYS = "h = {}; 1000.times { |i| h[Array.new(10) { |b| (i >> b) & 1 == 1 ? %s : false }] = 0 }; h"
  ARRAY_KEY = "{ Array.new(2) { Array.new(%d, 0) } => 0 }"
  LONG_KEY = 'k = ["x" * 1_000_000]; %d.times { k = { k => 0 } }; k'
  REFUSAL = /payload holds more values than its budget/

  def setup
    require_guest_binary(REAL_WASM, build: "bundle exec rake wasm:build")
  end

  def answer_of(script)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: 64 << 20).eval(script).value
  end

  # @behavior S-204
  def test_an_answer_at_the_value_budget_reaches_the_host
    assert_equal 512, answer_of(AT_BUDGET).size,
                 "an answer holding 262144 values through Sandbox#eval must reach the Host App"
  end

  # @behavior S-204
  def test_an_answer_past_the_value_budget_fails_whatever_the_memory_cap
    refusals = [64 << 20, nil].map do |memory_limit|
      sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit:)
      assert_raises(Kobako::SandboxError) { sandbox.eval(PAST_BUDGET) }.detailed_message
    end

    refusals.each do |message|
      assert_match(REFUSAL, message,
                   "an answer holding 262145 values through Sandbox#eval under memory_limit: 64 MiB or " \
                   "nil must fail as a Sandbox failure whose diagnostic names the budget")
    end
  end

  # 500 NaN keys cost about 126 thousand values, 1000 about half a million.
  # @behavior S-219
  def test_a_hash_of_nan_keys_pays_for_comparing_them
    assert_equal 500, answer_of(format(NAN_KEYS, 500)).size,
                 "a Hash of 500 NaN keys through Sandbox#eval must reach the Host App"
    error = assert_raises(Kobako::SandboxError) { answer_of(format(NAN_KEYS, 1000)) }
    assert_match(REFUSAL, error.detailed_message,
                 "a Hash of 1000 NaN keys through Sandbox#eval must fail as a Sandbox failure whose " \
                 "diagnostic names the budget")
  end

  # Ruby hashes `false` as it does 0.0, and `true` as neither.
  # @behavior S-219
  def test_a_hash_of_keys_ruby_hashes_alike_pays_for_comparing_them
    assert_equal 1000, answer_of(format(BINARY_KEYS, "true")).size,
                 "a Hash of 1000 Arrays of true and false through Sandbox#eval must reach the Host App"
    error = assert_raises(Kobako::SandboxError) { answer_of(format(BINARY_KEYS, "0.0")) }
    assert_match(REFUSAL, error.detailed_message,
                 "a Hash of 1000 Arrays of 0.0 and false through Sandbox#eval must fail as a Sandbox failure " \
                 "whose diagnostic names the budget, as Ruby hashes them all alike")
  end

  # The key's values count twice: 260,007 values, then 280,007.
  # @behavior S-346
  def test_a_key_pays_again_for_what_it_holds
    assert_equal [130_000], answer_of(format(ARRAY_KEY, 65_000)).keys.map { |key| key.sum(&:size) },
                 "a Hash whose key holds 130,000 Integers through Sandbox#eval must reach the Host App"
    error = assert_raises(Kobako::SandboxError) { answer_of(format(ARRAY_KEY, 70_000)) }
    assert_match(REFUSAL, error.detailed_message,
                 "a Hash whose key holds 140,000 Integers through Sandbox#eval must fail as a " \
                 "Sandbox failure whose diagnostic names the budget, as the host hashes them all again")
  end

  # Each map hashes 1,000,000 bytes again, 16 MiB of them passed at the 17th.
  # @behavior S-348
  def test_a_key_pays_for_its_bytes_at_each_map_it_is_nested_through
    assert_equal 1, answer_of(format(LONG_KEY, 15)).size,
                 "a Hash keyed through 15 maps by a String of 1,000,000 bytes through Sandbox#eval must " \
                 "reach the Host App"
    error = assert_raises(Kobako::SandboxError) { answer_of(format(LONG_KEY, 20)) }
    assert_match(REFUSAL, error.detailed_message,
                 "a Hash keyed through 20 maps by a String of 1,000,000 bytes through Sandbox#eval must fail " \
                 "as a Sandbox failure whose diagnostic names the budget")
  end
end
