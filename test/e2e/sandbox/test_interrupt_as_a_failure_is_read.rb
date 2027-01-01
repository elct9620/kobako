# frozen_string_literal: true

require "test_helper"

# E2E — an interrupt that lands as kobako asks a host object what it is or what
# it raised, through the real Guest Binary. Each object raises +Interrupt+ from
# the method asked, as one a signal or a +Timeout+ delivers there would.
class TestE2EInterruptAsAFailureIsRead < Minitest::Test
  include E2eGuestHelper

  # An error whose message is interrupted past the first +readable+ reads.
  class InterruptedMessage < StandardError
    def initialize(readable)
      super()
      @readable = readable
    end

    def message
      raise Interrupt if (@readable -= 1).negative?

      "refused"
    end
  end

  # An error whose class is interrupted as its name is read.
  class InterruptedName < StandardError
    def self.name = raise(Interrupt)
  end

  # A Filesystem raising +error+ from +open+, or interrupted as it is asked
  # whether it answers +interrupt_on+.
  class RaisesOnCall
    def initialize(error: nil, interrupt_on: nil)
      @error = error
      @interrupt_on = interrupt_on
    end

    def stat(_path) = File.stat(__FILE__)
    def open(*) = raise(@error)
    def readlink(_path) = "target"

    def respond_to?(name, *)
      raise Interrupt if name.to_sym == @interrupt_on

      super
    end
  end

  # @behavior S-345
  def test_an_interrupt_as_a_services_error_is_read_ends_the_run
    2.times do |readable|
      sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                               .bind("Refuse", -> { raise InterruptedMessage, readable })

      assert_ends_interrupted sandbox, "Refuse.call", "#{readable} reads into the message of what a Service raised"
    end
  end

  # @behavior S-345
  def test_an_interrupt_as_a_filesystem_is_asked_ends_the_run
    errors = [InterruptedMessage.new(0), InterruptedName]
    { "File.read('/m/note')" => errors.map { |error| RaisesOnCall.new(error:) },
      "File.unlink('/m/note')" => [RaisesOnCall.new(interrupt_on: :unlink)] }.each do |call, filesystems|
      filesystems.each do |filesystem|
        sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/m", filesystem, access: :read_write)

        assert_ends_interrupted sandbox, call, "as #{call} asks a Ruby Filesystem"
      end
    end
  end

  # @behavior S-345
  def test_an_interrupt_as_an_object_is_given_reaches_its_caller
    assert_raises(Interrupt, "Sandbox#mount interrupted as it asks a Filesystem what it answers must raise it") do
      Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/m", RaisesOnCall.new(interrupt_on: :open))
    end
    assert_raises(Interrupt, "Egress::Endpoint.new interrupted as it reads an address must raise it") do
      Kobako::Egress::Endpoint.new(host: "api.test", port: 443, addresses: [RaisesOnCall.new(interrupt_on: :prefix)])
    end
    assert_raises(Interrupt, "Network::Mock#refuse interrupted as it reads the errno's name must raise it") do
      Kobako::Network::Mock.new.refuse("127.0.0.1", 80, InterruptedName)
    end
  end

  private

  # +call+, rescued by the guest, ends the run with the +Interrupt+ before the
  # guest calls a Service again.
  def assert_ends_interrupted(sandbox, call, moment)
    count = 0
    sandbox.bind("Reach", -> { count += 1 })
    script = "begin; #{call}; rescue StandardError; end; Reach.call"

    assert_raises(Interrupt, "an Interrupt landing #{moment} must be raised from Sandbox#eval") do
      sandbox.eval(script)
    end
    assert_equal 0, count, "an Interrupt landing #{moment} must end the run before its next Service call"
  end
end
