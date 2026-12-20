# frozen_string_literal: true

require "test_helper"

# E2E — what a script meets inside the guest as it writes past an output
# cap. The host end, the clipped bytes and the truncation predicate, lives
# in test_io_streams.rb.
class TestE2EOutputCap < Minitest::Test
  include E2eGuestHelper

  # Writes 2 bytes at a time, answering each write's count or the error
  # it raised.
  WRITES_PAST_CAP = <<~RUBY
    %w[ab cd ef gh].map do |part|
      $stdout.write(part)
    rescue Errno::EPIPE => e
      e.class.to_s
    end
  RUBY

  # @behavior S-133
  def test_a_write_past_the_stdout_cap_raises_errno_epipe_the_script_may_rescue
    answers = Kobako::Sandbox.new(wasm_path: REAL_WASM, stdout_limit: 4).eval(WRITES_PAST_CAP).value

    assert_equal [2, 2, "Errno::EPIPE", "Errno::EPIPE"], answers,
                 "$stdout.write of 2 bytes at a time under stdout_limit 4 must write the first two, " \
                 "then raise Errno::EPIPE for each write past the cap, which the script rescues and goes on"
  end

  # One byte past the cap is the narrowest write a truncation marks; it
  # raises as any wider one does.
  # @behavior S-133
  def test_a_write_one_byte_past_the_stdout_cap_raises_errno_epipe_as_it_marks_the_truncation
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM, stdout_limit: 4)
                               .eval('begin; $stdout.write("abcde"); rescue Errno::EPIPE => e; e.class.to_s; end')

    assert_equal ["Errno::EPIPE", "abcd", true], [execution.value, execution.stdout, execution.stdout_truncated?],
                 "$stdout.write of 5 bytes under stdout_limit 4 must raise Errno::EPIPE, keep the 4 that fit, " \
                 "and mark stdout truncated"
  end
end
