# frozen_string_literal: true

require "test_helper"
require "pp"

# E2E — the text of an exception a service raises, which Ruby lets be in any
# encoding, or not be there to ask for.
class TestE2EDispatchExceptionText < Minitest::Test
  include E2eGuestHelper

  # A class whose name is beyond ASCII, as a Host App's own may be.
  AccentError = const_set("Éclair", Class.new(StandardError))

  # An exception that cannot say what happened.
  class Mute < StandardError
    def message = raise("nothing to say")
  end

  # The same of an argument it refuses.
  class MuteArgument < ArgumentError
    def message = raise("nothing to say")
  end

  PREFIX = "TestE2EDispatchExceptionText"

  # @behavior T-400
  def test_a_message_in_another_encoding_arrives_in_utf8
    assert_equal "IOError: é", raised_by { raise IOError, "é".encode(Encoding::UTF_16LE) },
                 "a service's exception whose message is in UTF-16 must reach the host as the same characters"
  end

  # @behavior T-400
  def test_a_message_in_an_encoding_without_a_converter_keeps_its_ascii
    assert_equal "IOError: disk gone", raised_by { raise IOError, "disk gone".dup.force_encoding(Encoding::UTF_7) },
                 "a service's exception whose message Ruby cannot convert must reach the host with its ASCII kept"
  end

  # @behavior T-400
  def test_a_class_name_beyond_ascii_joins_a_message_of_bytes
    assert_equal "#{PREFIX}::Éclair: \u{FFFD}", raised_by { raise AccentError, "\xFF".b },
                 "a service's exception whose class name is beyond ASCII and whose message is bytes must reach " \
                 "the host as its class and message"
  end

  # @behavior T-400
  def test_an_exception_whose_message_raises_arrives_as_its_class
    assert_equal "#{PREFIX}::Mute", raised_by { raise Mute },
                 "a service's exception whose message raises must reach the host named by its class"
  end

  # An ArgumentError answers with its message alone, so there the class is
  # all a guest would read.
  # @behavior T-400
  def test_an_argument_error_whose_message_raises_arrives_as_its_class
    assert_equal "#{PREFIX}::MuteArgument", raised_by { raise MuteArgument },
                 "a service's ArgumentError whose message raises must reach the host named by its class"
  end

  # @behavior T-467
  def test_a_class_without_a_name_arrives_as_the_nearest_named_one
    anonymous_class = Class.new(IOError)
    [anonymous_class, Class.new(anonymous_class), Module.new.const_set(:Inner, Class.new(IOError))].each do |klass|
      assert_equal ["IOError: gone", "IOError: IOError"],
                   [raised_by { raise klass, "gone" }, raised_by { raise klass }],
                   "a service's exception of a class Ruby writes by its address must reach the host named by the " \
                   "nearest class above it that has a name, raised with a message or with none"
    end
  end

  # @behavior T-467
  def test_a_message_naming_its_unnamed_class_says_the_nearest_named_one
    wraps_its_own = Class.new(IOError) { def message = "wrapped #{super}" }
    anonymous_class = Class.new(IOError)
    messages = [
      raised_by { raise wraps_its_own },
      raised_by { raise anonymous_class, "a #{anonymous_class} of é".encode(Encoding::UTF_16LE) }
    ]

    assert_equal ["IOError: wrapped IOError", "IOError: a IOError of é"], messages,
                 "a service's exception whose message names its own class, one Ruby writes by its address, must " \
                 "reach the host with the nearest named class in its place, whatever the message's encoding"
  end

  # @behavior T-467
  def test_an_argument_error_without_a_name_or_message_arrives_as_the_named_class
    anonymous_class = Class.new(ArgumentError)

    assert_equal "ArgumentError", raised_by { raise anonymous_class },
                 "a service's ArgumentError of a class Ruby writes by its address, raised with no message, must " \
                 "reach the host as ArgumentError"
  end

  # @behavior T-468
  def test_a_message_holding_a_host_object_arrives_without_its_address
    anonymous_class = Class.new
    messages = [
      raised_by { {}.fetch(Object.new) },
      raised_by { raise IOError, "bad #{anonymous_class.new.inspect}" },
      raised_by { raise ArgumentError, "bad #{Object.new.singleton_class}" }
    ]

    assert_equal ["KeyError: key not found: #<Object>", "IOError: bad #<#<Class>>", "bad #<Class:#<Object>>"],
                 messages,
                 "a service's exception whose message holds an object Ruby writes by its address must reach the " \
                 "guest with the object's class and no address"
  end

  # An object +pp+ prints over several lines, its address ending the first.
  class PrintsOverLines
    def initialize = @parts = Array.new(9) { "a part of it" }
  end

  # @behavior T-468
  def test_an_address_leaves_a_message_whatever_follows_it
    texts = [PP.pp(PrintsOverLines.new, +"", 79),
             ObjectSpace::WeakMap.new.tap { |map| map["key"] = PrintsOverLines }.inspect]
    messages = texts.map { |text| raised_by { raise IOError, text } }

    assert_equal [true, true], texts.map { |text| text.match?(/0x\h{16}[\n:]/) },
                 "pp and ObjectSpace::WeakMap#inspect must write an address before a newline and a colon"
    assert_equal [], messages.grep(/0x\h{16}/),
                 "a service's exception whose message holds what pp or ObjectSpace::WeakMap#inspect writes must " \
                 "reach the guest with no address"
  end

  # @behavior T-468
  def test_a_message_keeps_a_number_that_is_no_objects_address
    assert_equal "IOError: bad page 0x00000001008505b0", raised_by { raise IOError, "bad page 0x00000001008505b0" },
                 "a service's exception whose message says a number of its own must reach the guest as written"
  end

  private

  # The message of the ServiceError an unrescued call ends the run with.
  def raised_by(&service)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Probe::Fail", -> { service.call })
    assert_raises(Kobako::ServiceError) { sandbox.eval("Probe::Fail.call") }.message
  end
end
