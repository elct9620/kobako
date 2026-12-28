# frozen_string_literal: true

require "test_helper"

# E2E — how a value whose class extends String, Array or Hash reaches the
# guest, through real mruby. Host Apps meet these without choosing them, as a
# framework's marked-safe String or its Hash of either key.
class TestE2EDispatchSubclasses < Minitest::Test
  include E2eGuestHelper

  class Text < String
  end

  class List < Array
  end

  class Table < Hash
  end

  # The same types, each saying the guest may call nothing on it.
  module Sealed
    private

    def respond_to_guest?(_name) = false
  end
  SealedText = Class.new(String) { include Sealed }
  SealedList = Class.new(Array) { include Sealed }
  SealedTable = Class.new(Hash) { include Sealed }

  # Hands the guest one value, as an answer or to its block.
  class Holder
    def initialize(value) = @value = value
    def get = @value
    def each = yield(@value)
  end

  EXTENDED = {
    "a String of a subclass" => [Text.new("a"), %w[String a]],
    "a String with a method of its own" => ["a".dup.tap { |text| def text.own = 1 }, %w[String a]],
    "an Array of a subclass" => [List.new([1]), ["Array", [1]]],
    "a Hash of a subclass" => [Table.new.merge!("a" => 1), ["Hash", { "a" => 1 }]],
    "a String of a subclass inside an Array" => [[Text.new("a")], ["Array", ["a"]]],
    "a String of a subclass inside a Hash" => [{ Text.new("k") => Text.new("v") }, ["Hash", { "k" => "v" }]]
  }.freeze

  SEALED = {
    "a String" => SealedText.new("secret"),
    "an Array" => SealedList.new(["secret"]),
    "a Hash" => SealedTable.new.merge!("secret" => 1)
  }.freeze

  READ = "->(value) { [value.class.to_s, value] }"

  # @behavior T-475
  def test_a_subclass_crosses_as_an_entrypoints_argument
    EXTENDED.each do |name, (value, expected)|
      assert_equal expected, run_with(value), "#{name} handed to #run must arrive as a plain one holding the same"
    end
  end

  # @behavior T-475
  def test_a_subclass_crosses_as_an_answer
    EXTENDED.each do |name, (value, expected)|
      assert_equal expected, eval_with(value, "#{READ}.call(Held.get)"),
                   "#{name} a service answers must arrive as a plain one holding the same"
    end
  end

  # @behavior T-475
  def test_a_subclass_crosses_as_a_yielded_value
    EXTENDED.each do |name, (value, expected)|
      assert_equal expected, eval_with(value, "Held.each { |value| #{READ}.call(value) }"),
                   "#{name} a service yields must arrive as a plain one holding the same"
    end
  end

  # @behavior T-476
  def test_a_value_narrowing_itself_crosses_as_a_reference
    SEALED.each do |name, value|
      assert_equal ["Kobako::Handle", value], run_with(value),
                   "#{name} defining respond_to_guest? must reach an entrypoint as a reference"
      assert_equal ["Kobako::Handle", value], eval_with(value, "#{READ}.call(Held.get)"),
                   "#{name} defining respond_to_guest? must be answered as a reference"
    end
  end

  # @behavior T-476
  def test_a_value_narrowing_itself_is_never_yielded_as_what_it_holds
    SEALED.each do |name, value|
      [value, [value]].each do |yielded|
        assert_raises(Kobako::ServiceError, "#{name} defining respond_to_guest? must not reach a block as data") do
          eval_with(yielded, "Held.each { |value| value.class.to_s }")
        end
      end
    end
  end

  private

  def run_with(value)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).preload(code: "Read = #{READ}", name: :Read)
    sandbox.run(:Read, value).value
  end

  def eval_with(value, source)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).bind("Held", Holder.new(value)).eval(source).value
  end
end
