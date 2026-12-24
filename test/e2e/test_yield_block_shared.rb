# frozen_string_literal: true

require "test_helper"

# E2E — one exception object two yields' blocks both raised, each let go by
# a call of its own.
class TestE2EYieldBlockShared < Minitest::Test
  include E2eGuestHelper

  # Between the two calls nothing of the guest's own refers to the exception,
  # and the collection and what is made after it would show it was let go.
  SHARED_RAISE = <<~RUBY
    def message_of
      yield
    rescue ArgumentError => e
      e.message
    end

    def first
      shared = ArgumentError.new('shared by both')
      message_of { Probe::First.call { raise shared } }
    end

    answers = [first]
    GC.start
    others = Array.new(500) { |n| RuntimeError.new('other ' + n.to_s) }
    answers << message_of { Probe::Second.call }
  RUBY

  # @behavior T-405
  def test_one_exception_raised_by_two_yields_answers_for_each
    assert_equal ["shared by both"] * 2, sandbox.eval(SHARED_RAISE).value,
                 "an exception two yields' blocks both raised must reach the guest's rescue from the call " \
                 "that lets the first go and from the later call that lets the second go"
  end

  private

  def sandbox
    failures = []
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Probe::First", lambda do |&blk|
      2.times { failures << failure_of(&blk) }
      raise failures[0]
    end)
    sandbox.bind("Probe::Second", -> { raise failures[1] })
    sandbox
  end

  def failure_of
    yield
    nil
  rescue Kobako::BlockError => e
    e
  end
end
