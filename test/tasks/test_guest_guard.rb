# frozen_string_literal: true

require "test_helper"

# A guard skips a test only where its artifact may be missing on purpose, a
# clean local checkout; under CI the same miss fails, or the suite would go
# green having checked nothing.
class TestGuestGuard < Minitest::Test
  include GuestGuard

  MISSING_FIXTURE = File.join(__dir__, "no_such_fixture.wat")

  def with_ci(value)
    before = ENV.fetch("CI", nil)
    ENV["CI"] = value
    yield
  ensure
    ENV["CI"] = before
  end

  def test_a_missing_fixture_fails_under_ci
    with_ci("true") do
      error = assert_raises(Minitest::Assertion) { require_fixture(MISSING_FIXTURE) }

      assert_match(/fixture missing under CI/, error.message,
                   "a committed fixture missing under CI must fail the test, never skip it")
    end
  end

  def test_a_missing_fixture_skips_outside_ci
    with_ci(nil) do
      assert_raises(Minitest::Skip, "a fixture missing in a local checkout must skip the test") do
        require_fixture(MISSING_FIXTURE)
      end
    end
  end
end
