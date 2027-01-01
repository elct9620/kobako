# frozen_string_literal: true

require "test_helper"

# E2E — what a cpu timeout ends through the real Guest Binary: a guest that
# runs past it, wherever it runs, and never one that waits, which the timeout
# beside it still ends.
class TestSandboxCpuTimeout < Minitest::Test
  include E2eGuestHelper

  CPU_TIMEOUT = 0.1

  # How many times the cpu time the same run took on this host, unpaused, its
  # cpu timeout leaves it: the host decides the cap, so no fixed span does.
  # The cap is never under several ticks, since a tick is where it is read.
  ROOM = 50

  # The cpu timeouts a run that must first reach its Service is given in
  # turn, as a loaded host may spend a short one before that.
  CPU_TIMEOUTS = [CPU_TIMEOUT, 1, 10].freeze

  # @behavior S-298
  def test_a_guest_computing_past_its_cpu_timeout_raises_cpu_timeout_error
    error = assert_raises(Kobako::CpuTimeoutError,
                          "#eval of an endless loop under cpu_timeout: #{CPU_TIMEOUT} and a longer timeout " \
                          "must raise Kobako::CpuTimeoutError") { capped_sandbox.eval("loop {}") }

    assert_kind_of Kobako::TimeoutError, error,
                   "Kobako::CpuTimeoutError must be a Kobako::TimeoutError, so a rescue of one takes both"
    assert_operator error.execution.usage.cpu_time, :>=, CPU_TIMEOUT,
                    "the run cut short must report a cpu_time of at least its cpu_timeout"
  end

  # @behavior S-299
  def test_a_service_and_a_sleep_outlasting_the_cpu_timeout_spend_none_of_it
    cpu_timeout = [run_nap(0, cpu_timeout: nil).usage.cpu_time * ROOM, CPU_TIMEOUT].max
    nap = cpu_timeout * 0.6
    execution = run_nap(nap, cpu_timeout:)

    assert_equal :answered, execution.value,
                 "#eval calling a Service that sleeps #{nap} s and then sleeping as long, under " \
                 "cpu_timeout: #{cpu_timeout}, must answer"
    assert_operator execution.usage.wall_time, :>, cpu_timeout,
                    "that run's wall_time must be more than its cpu_timeout"
  end

  # @behavior S-300
  def test_a_block_a_rescuing_service_yields_to_spends_the_cpu_timeout
    errors, entries = CPU_TIMEOUTS.lazy.map { |cpu_timeout| errors_and_entries(cpu_timeout) }.find(&:itself)

    assert_equal [[Kobako::CpuTimeoutError], []], [errors, entries],
                 "the Service must see the block fail as Kobako::CpuTimeoutError, the run's own trap, and the " \
                 "guest must run nothing after the block"
  end

  # @behavior S-301
  def test_a_service_running_past_the_timeout_raises_no_cpu_timeout_error
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, timeout: CPU_TIMEOUT, cpu_timeout: 5)
    sandbox.bind("Host::Nap", -> { sleep(CPU_TIMEOUT) })
    error = assert_raises(Kobako::TimeoutError) { sandbox.eval("Host::Nap.call; :after") }

    assert_instance_of Kobako::TimeoutError, error,
                       "#eval whose Service runs past timeout: #{CPU_TIMEOUT} under a longer cpu_timeout must " \
                       "raise Kobako::TimeoutError itself, never Kobako::CpuTimeoutError"
  end

  # @behavior S-302
  def test_each_caps_message_is_the_same_whatever_the_caps_are
    messages = [[0.1, 0.05], [0.2, 0.1]].map { |timeout, cpu_timeout| messages_of(timeout, cpu_timeout) }

    assert_equal messages.first, messages.last,
                 "the messages of Kobako::TimeoutError and Kobako::CpuTimeoutError must be the same on two " \
                 "Sandboxes whose timeout and cpu_timeout differ"
    assert_empty messages.flatten.grep(/\d/),
                 "neither message must carry a digit, so one relayed to a script's author tells no quantity"
  end

  private

  def capped_sandbox(cpu_timeout: CPU_TIMEOUT, **)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, cpu_timeout:, timeout: 30, **)
  end

  # The run of a guest that calls a Service sleeping +nap+ seconds, sleeps as
  # long itself, and answers.
  def run_nap(nap, cpu_timeout:)
    sandbox = capped_sandbox(profile: :permissive, cpu_timeout:)
    sandbox.bind("Host::Nap", -> { sleep(nap) })
    script = "Host::Nap.call; IO.select(nil, nil, nil, #{nap}); :answered"
    sandbox.eval(script)
  end

  # What a Service rescued from its block looping past +cpu_timeout+, and the
  # calls the guest made after it, or +nil+ where the run ended before the
  # Service was called.
  def errors_and_entries(cpu_timeout)
    sandbox = rescuing_sandbox(calls = [], errors = [], entries = [], cpu_timeout:)
    assert_raises(Kobako::CpuTimeoutError,
                  "#eval of a block looping without end, yielded to by a Service that rescues what the block " \
                  "raises, must raise Kobako::CpuTimeoutError") do
      sandbox.eval("Host::Yields.call { loop {} }; Host::After.call")
    end
    [errors, entries] if calls.any?
  end

  # A Sandbox whose Host::Yields counts each call into +calls+, rescues what
  # its block raises into +errors+, and goes on, and whose Host::After counts
  # each call into +entries+.
  def rescuing_sandbox(calls, errors, entries, cpu_timeout:)
    sandbox = capped_sandbox(cpu_timeout:)
    sandbox.bind("Host::Yields", lambda do |&block|
      calls << true
      block.call
    rescue Kobako::TrapError => e
      errors << e.class
      :went_on
    end)
    sandbox.bind("Host::After", -> { entries << :after })
    sandbox
  end

  # The message a run cut short by +timeout+ raises, its Service sleeping as
  # long from its own call, then the one a run cut short by +cpu_timeout+
  # does. Each run is under the one cap, so no other can end it first.
  def messages_of(timeout, cpu_timeout)
    napping_sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, timeout:)
    napping_sandbox.bind("Host::Nap", -> { sleep(timeout) })
    [[napping_sandbox, "Host::Nap.call; :after", Kobako::TimeoutError],
     [capped_sandbox(cpu_timeout:), "loop {}", Kobako::CpuTimeoutError]].map do |sandbox, script, cap|
      error = assert_raises(Kobako::TimeoutError) { sandbox.eval(script) }
      assert_instance_of cap, error, "#eval of `#{script}` must be cut short by the cap #{cap} names"
      error.message
    end
  end
end
