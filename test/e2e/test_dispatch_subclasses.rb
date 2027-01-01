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

  # Answers for any name, as ActiveSupport::OrderedOptions does, and can be
  # emptied by whoever holds it.
  module Dynamic
    def respond_to_missing?(*) = true
    def empty_out = clear
  end
  DynamicList = Class.new(Array) { include Dynamic }
  DynamicTable = Class.new(Hash) { include Dynamic }

  # The same types, each saying the guest may call nothing on it.
  module SealsItself
    private

    def respond_to_guest?(_name) = false
  end
  SealedText = Class.new(String) { include SealsItself }
  SealedList = Class.new(Array) { include SealsItself }
  SealedTable = Class.new(Hash) { include SealsItself }

  # Seals itself, and answers respond_to? as it likes.
  class SilentList < SealedList
    def respond_to?(*) = false
  end

  # Refuses to be asked anything by the methods +names+, which Ruby's own type
  # answers.
  def self.subclass(type, *names)
    Class.new(type) { names.each { |name| define_method(name) { |*| raise "#{name} was asked" } } }
  end

  # Hands the guest one value, as an answer or to its block.
  class Holder
    def initialize(value) = @value = value
    def get = @value
    def each = yield(@value)
  end

  TEXTS = {
    "a String of a subclass" => Text.new("secret"),
    "a String with a method of its own" => "secret".dup.tap { |text| def text.own = 1 },
    "a String whose singleton class was opened" => "secret".dup.tap(&:singleton_class),
    "a String with its own valid_encoding?" => subclass(String, :valid_encoding?).new("secret"),
    "a String of a subclass that is not UTF-8" => Text.new("\xFF")
  }.freeze

  COLLECTIONS = {
    "an Array of a subclass" => [List.new([1]), ["Array", [1]]],
    "a Hash of a subclass" => [Table.new.merge!("a" => 1), ["Hash", { "a" => 1 }]],
    "an Array answering for any name" => [DynamicList.new([1]), ["Array", [1]]],
    "a Hash answering for any name" => [DynamicTable.new.merge!("a" => 1), ["Hash", { "a" => 1 }]],
    "an Array with its own each" => [subclass(Array, :each, :all?, :any?, :empty?).new(["a"]), ["Array", ["a"]]],
    "a Hash with its own keys" => [subclass(Hash, :keys, :values, :empty?).new.merge!("a" => 1), ["Hash", { "a" => 1 }]]
  }.freeze

  SUBCLASS_VALUES = TEXTS.merge(COLLECTIONS.transform_values(&:first)).freeze

  SEALED_VALUES = {
    "a String" => SealedText.new("secret"),
    "an Array" => SealedList.new(["secret"]),
    "an Array whose own respond_to? denies it," => SilentList.new(["secret"]),
    "a Hash" => SealedTable.new.merge!("secret" => 1)
  }.freeze

  READ = "->(value) { [value.class.to_s, value] }"

  # @behavior T-475
  def test_a_subclass_a_service_answers_crosses_as_a_reference
    SUBCLASS_VALUES.each do |name, value|
      assert_equal ["Kobako::Handle", value], eval_with(value, "#{READ}.call(Held.get)"),
                   "#{name} a service answers must arrive as a reference, not as what it holds"
    end
  end

  # @behavior T-475
  def test_a_subclass_is_never_yielded_as_what_it_holds
    SUBCLASS_VALUES.each do |name, value|
      assert_raises(Kobako::ServiceError, "#{name} a service yields must not reach the block as data") do
        eval_with(value, "Held.each { |value| value.class.to_s }")
      end
    end
  end

  # @behavior T-475
  def test_a_string_of_a_subclass_reaches_an_entrypoint_as_a_reference
    TEXTS.each do |name, value|
      assert_equal ["Kobako::Handle", value], run_with(value), "#{name} handed to #run must arrive as a reference"
    end
  end

  # @behavior T-475
  def test_a_collection_of_a_subclass_reaches_an_entrypoint_as_data
    COLLECTIONS.each do |name, (value, expected)|
      assert_equal expected, run_with(value), "#{name} handed to #run must arrive as the data the host passed"
    end
  end

  # @behavior T-475
  def test_a_string_of_a_subclass_keys_no_entrypoint_argument
    err = assert_raises(TypeError) { run_with({ Text.new("secret") => 1 }) }

    assert_match(/key that cannot cross the sandbox boundary \(#{Text}\)/, err.message,
                 "a String of a subclass keying a Hash handed to #run must be refused naming the key's class")
  end

  # @behavior T-476
  def test_a_value_narrowing_itself_crosses_as_a_reference
    SEALED_VALUES.each do |name, value|
      assert_equal ["Kobako::Handle", value], run_with(value),
                   "#{name} defining respond_to_guest? must reach an entrypoint as a reference"
      assert_equal ["Kobako::Handle", value], eval_with(value, "#{READ}.call(Held.get)"),
                   "#{name} defining respond_to_guest? must be answered as a reference"
    end
  end

  # @behavior T-476
  def test_a_value_narrowing_itself_is_never_yielded_as_what_it_holds
    SEALED_VALUES.each do |name, value|
      [value, [value]].each do |argument|
        assert_raises(Kobako::ServiceError, "#{name} defining respond_to_guest? must not reach a block as data") do
          eval_with(argument, "Held.each { |value| value.class.to_s }")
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
