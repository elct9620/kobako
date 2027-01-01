# frozen_string_literal: true

require "test_helper"

# E2E — a method a script gives every object, through real mruby. It reaches
# a service's constant and a reference as it reaches any object, and may not
# answer there for the service.
class TestE2EProxyGivenNames < Minitest::Test
  include E2eGuestHelper

  # A service whose methods share names with what a script gives every
  # object, and which hands out another of itself as a reference.
  class Log
    def info(message) = "service info #{message}"
    def level = "service level"
    def other = Log.new
  end

  RECEIVERS = ["Log", "Log.other"].freeze

  INFO = "def info(message) = \"own \#{message}\""

  # Each way a script gives every object an info of its own.
  INFO_DEFINITIONS = [
    "class Object; #{INFO}; end",
    "module Kernel; #{INFO}; end",
    "class Object; def own(message) = \"own \#{message}\"; alias info own; end",
    "module Own; #{INFO}; end\nclass Object; include Own; end",
    "module Own; #{INFO}; def self.included(base) = nil; end\nObject.include(Own)",
    "module Own; #{INFO}; end\nclass Object; prepend Own; end",
    "module Own; #{INFO}; end\nmodule Kernel; include Own; end",
    "module Own; end\nclass Object; include Own; end\nmodule Own; #{INFO}; end"
  ].freeze

  # @behavior T-473
  def test_a_method_given_to_every_object_hides_no_service_method
    INFO_DEFINITIONS.product(RECEIVERS).each do |script, receiver|
      assert_equal ["service info 1", "own 2"], eval_with_log("#{script}\n[#{receiver}.info(1), Object.new.info(2)]"),
                   "after `#{script}`, #{receiver}.info must reach the service, and any other object must run the " \
                   "script's own"
    end
  end

  # @behavior T-473
  def test_an_accessor_given_to_every_object_hides_no_service_method
    RECEIVERS.each do |receiver|
      assert_equal ["service level", 3], eval_with_log(<<~GUEST),
        class Object; attr_accessor :level; end
        other = Object.new
        other.level = 3
        [#{receiver}.level, other.level]
      GUEST
                   "after Object is given a level accessor, #{receiver}.level must reach the service, and any " \
                   "other object must answer its own"
    end
  end

  # @behavior T-473
  def test_a_method_given_to_every_class_hides_no_service_method
    %w[Module Class].each do |owner|
      assert_equal ["service info 1", "own 2", "own 3"], eval_with_log(<<~GUEST),
        class #{owner}; #{INFO}; end
        def Log.bare = info(3)
        [Log.info(1), String.info(2), Log.bare]
      GUEST
                   "after #{owner} is given an info, Log.info must reach the service, and String.info and a " \
                   "bare info in a method defined on Log must run the script's own"
    end
  end

  # @behavior T-473
  def test_a_name_every_object_had_stays_the_guests_when_a_script_redefines_it
    assert_equal ["own", "own", "mine 1"], eval_with_log(<<~GUEST),
      module Kernel; def hash = "own"; end
      class Object; def tap = "own"; end
      def Log.info(message) = "mine \#{message}"
      [Log.hash, Log.other.tap, Log.info(1)]
    GUEST
                 "hash and tap a script redefines for every object, and an info it defines on Log itself, must " \
                 "answer in the guest"
  end

  private

  def eval_with_log(source)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).bind("Log", Log.new).eval(source).value
  end
end
