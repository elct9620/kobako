# frozen_string_literal: true

require "test_helper"

# E2E — a guest block's raise its Service lets go only after yielding again,
# as it would through a plain Ruby method. The guest asks whether what it
# rescued is the object the first block raised, not one like it.
class TestE2EYieldBlockLater < Minitest::Test
  include E2eGuestHelper

  OUTCOME = <<~RUBY
    raised = {}
    begin
      Probe::Late.call do |n|
        %s
        raised[n] = ArgumentError.new('bad')
        raise raised[n]
      end
      'nothing raised'
    rescue => e
      e.equal?(raised[1]) ? 'the first raise' : e.class.to_s + ': ' + e.message
    end
  RUBY

  EVERY_BLOCK_RAISES = OUTCOME.sub("%s", "")
  FIRST_BLOCK_RAISES = OUTCOME.sub("%s", "next n if n > 1")

  # What a Service does with the first block's raise before letting it go.
  SERVICES = {
    "yields again in its ensure" => lambda do |&blk|
      blk.call(1)
    ensure
      begin
        blk.call(2)
      rescue Kobako::BlockError
        nil
      end
    end,
    "rescues it, yields again, and raises it" => lambda do |&blk|
      first = TestE2EYieldBlockLater.failure_of { blk.call(1) }
      TestE2EYieldBlockLater.failure_of { blk.call(2) }
      raise first
    end
  }.freeze

  def self.failure_of
    yield
    nil
  rescue Kobako::BlockError => e
    e
  end

  # @behavior T-402
  def test_a_raise_let_go_after_a_later_yield_is_the_guests_own
    SERVICES.each do |action, service|
      { "raising too" => EVERY_BLOCK_RAISES, "answering" => FIRST_BLOCK_RAISES }.each do |later, script|
        assert_equal "the first raise", sandbox_with(service).eval(script).value,
                     "a block raise a Service that #{action} lets go, the later block #{later}, must " \
                     "reach the guest's rescue as the very exception the first block raised"
      end
    end
  end

  # Past the message cap, so the host refuses the yield without the guest.
  REFUSED_FIRST = lambda do |&blk|
    begin
      blk.call("x" * (17 << 20))
    rescue Kobako::YieldValueError
      nil
    end
    blk.call(1)
  end

  # @behavior T-403
  def test_a_yield_refused_before_the_guest_does_not_shift_the_next_raise
    assert_equal "the first raise", sandbox_with(REFUSED_FIRST).eval(EVERY_BLOCK_RAISES).value,
                 "a block raise after a yield refused for its arguments must reach the guest's " \
                 "rescue as the very exception that block raised"
  end

  # @behavior T-404
  def test_only_the_newest_sixteen_raises_are_kept
    outcomes = [15, 16].to_h do |later|
      service = lambda do |&blk|
        failures = (1..(later + 1)).map { |n| self.class.failure_of { blk.call(n) } }
        raise failures.first
      end
      [later, sandbox_with(service).eval(EVERY_BLOCK_RAISES).value]
    end

    assert_equal({ 15 => "the first raise", 16 => "Kobako::ServiceError: ArgumentError: bad" }, outcomes,
                 "a block raise let go after 15 later raises must stay the guest's own, and after 16 " \
                 "must fail the service call naming its class and message")
  end

  private

  def sandbox_with(service)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Probe::Late", service)
    sandbox
  end
end
