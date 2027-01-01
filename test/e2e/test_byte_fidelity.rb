# frozen_string_literal: true

require "test_helper"

# E2E — what a guest String or Symbol's bytes do on the way out,
# across every guest→host value path: the outcome (#eval return), a
# dispatch argument, and a dispatch keyword name.
#
# An mruby String is a byte
# array with no encoding tag, so the guest encoder has exactly one rule
# available — bytes that are valid UTF-8 ride as wire str, anything else
# as bin. A Symbol has no such second family (its name rides as ext 0x00,
# whose payload the wire requires to be UTF-8), so a name that is not
# UTF-8 has no representation and is refused, on the outcome path and on a
# dispatch argument or keyword name alike.
#
# These are witnesses rather than fuzz cases because the round-trip fuzz
# in test/fuzz/test_guest_value_fuzz.rb generates only wire-legal values:
# it reaches the String rule from both sides, but never a name the wire
# cannot carry. The regression they guard against is silent — reading a
# String through a `to_s` render answers the empty string for every byte
# sequence a Rust `String` cannot hold, so the value disappears with no
# raise and no truncation for a caller to notice.
class TestE2EByteFidelity < Minitest::Test
  include E2eGuestHelper

  # Bytes chosen so the string is ASCII everywhere except one 0xFF, which
  # no UTF-8 sequence can begin: valid UTF-8 up to that byte, invalid at it.
  # The guest spelling is the same escape, which mruby reads as one byte.
  NON_UTF8 = "bin\xFFkey"
  NON_UTF8_SOURCE = '"bin\xFFkey"'

  # @behavior CD-005
  def test_outcome_non_utf8_string_keeps_its_bytes_as_binary
    result = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(NON_UTF8_SOURCE).value

    assert_equal NON_UTF8.b, result,
                 "a String whose bytes are not UTF-8 through #eval must arrive with those bytes intact"
    assert_equal Encoding::ASCII_8BIT, result.encoding,
                 "a String that rode as wire bin through #eval must arrive ASCII-8BIT-tagged"
  end

  # @behavior CD-006
  # A name has nowhere to keep bytes that are not text, so interning it
  # would leave the guest holding a name it never wrote.
  def test_outcome_non_utf8_symbol_is_refused
    err = assert_raises(Kobako::SandboxError) do
      Kobako::Sandbox.new(wasm_path: REAL_WASM).eval('"s\xFFy".to_sym')
    end

    assert_match(/return value of type Symbol is not a supported/, err.message,
                 "a Symbol whose name is not UTF-8 through #eval must be refused as an " \
                 "unrepresentable return value, not interned under a name the guest never wrote")
  end

  # @behavior CD-007
  def test_dispatch_argument_non_utf8_string_reaches_the_service_intact
    arg = nil
    sandbox = probe_sandbox { |value| arg = value }

    sandbox.eval('Probe::Sink.call("bin\xFFkey")')

    assert_equal NON_UTF8.b, arg,
                 "a String whose bytes are not UTF-8 through a dispatch argument must reach " \
                 "the Service with those bytes intact"
  end

  # @behavior CD-008
  # The script chose the value, so the refusal is its own type error at
  # the call site rather than a transport fault about the boundary.
  def test_dispatch_argument_non_utf8_symbol_is_refused
    sandbox = probe_sandbox

    err = assert_raises(Kobako::SandboxError) { sandbox.eval('Probe::Sink.call("s\xFFy".to_sym)') }

    assert_equal "TypeError", err.class_name,
                 "a Symbol whose name is not UTF-8 through a dispatch argument must be " \
                 "refused as the script's own type error at the call site, not renamed"
    assert_match(/argument of type Symbol/, err.message,
                 "the refusal must name the argument slot it stopped at")
  end

  # @behavior CD-009
  # A keyword name rides as a Symbol whatever the guest wrote it as, so a
  # String key double-splatted into a call is held to the same rule as a
  # Symbol one.
  def test_dispatch_non_utf8_keyword_name_is_refused
    sandbox = probe_sandbox

    err = assert_raises(Kobako::SandboxError) { sandbox.eval('Probe::Sink.call(**{"k\xFFy" => 1})') }

    assert_equal "TypeError", err.class_name,
                 "a keyword name whose bytes are not UTF-8 through a dispatch must be " \
                 "refused as the script's own type error at the call site, not renamed"
  end

  # @behavior CD-055
  def test_dispatch_keyword_named_by_neither_symbol_nor_string_is_refused
    sandbox = probe_sandbox

    %w[Probe::Sink.call(**{1=>2}) Probe::Sink.call(**{nil=>2}) Probe::Sink.call(**{[1]=>2})].each do |script|
      err = assert_raises(Kobako::SandboxError) { sandbox.eval(script) }
      assert_equal "TypeError", err.class_name,
                   "#{script} must refuse its keyword name as the script's own type error at the " \
                   "call site, not rename it through to_s"
    end
  end

  # @behavior CD-010
  # The rule is the bytes, not the shape a guest wrote the name in, so
  # this stands beside the refusal above to show what it is reacting to.
  def test_dispatch_utf8_keyword_name_written_as_a_string_is_accepted
    kwargs = nil
    sandbox = probe_sandbox { |value| kwargs = value }

    sandbox.eval('Probe::Sink.call(nil, **{"okay" => 1})')

    assert_equal({ okay: 1 }, kwargs,
                 "a keyword name a guest wrote as a UTF-8 String must reach the Service as a " \
                 "Symbol key, so the refusal beside it is about the bytes and nothing else")
  end

  # @behavior CD-048
  # The guest keeps no encoding tag, so a binary String whose bytes happen
  # to be text comes back as text: the bytes survive, the tag does not.
  def test_a_binary_host_string_of_text_bytes_returns_as_text
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Probe::Bytes", -> { "plain".b })

    result = sandbox.eval("Probe::Bytes.call").value

    assert_equal ["plain", Encoding::UTF_8], [result, result.encoding],
                 "a binary-tagged String of UTF-8 bytes through a Service answer and #eval must " \
                 "come back with its bytes as UTF-8 text"
  end

  # @behavior CD-049
  def test_a_utf8_tagged_host_string_of_invalid_bytes_is_the_services_failure
    [NON_UTF8, [1, NON_UTF8], { "key" => NON_UTF8 }, { NON_UTF8 => 1 }].each do |answer|
      sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
      sandbox.bind("Probe::Bytes", -> { answer })
      error = assert_raises(Kobako::ServiceError) { sandbox.eval("Probe::Bytes.call") }

      assert_equal "Sandbox could not write the Service's answer: String cannot be converted to UTF-8", error.message,
                   "a Service answering #{answer.inspect}, tagged UTF-8 over bytes that are not, must fail as the " \
                   "Service's own failure, saying which value could not cross"
    end
  end

  # @behavior CD-058
  def test_a_host_symbol_in_another_encoding_arrives_under_its_own_name
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Probe::Name", -> { "sあ".encode(Encoding::UTF_16LE).to_sym })

    assert_equal "sあ", sandbox.eval("Probe::Name.call.to_s").value,
                 "a Symbol whose name is in UTF-16 through a Service answer must read as the same characters"
  end

  private

  # The Service reports what the dispatch handed it. The refusal cases
  # never reach it — that a call raises at the guest is the whole claim —
  # so they bind it without a handler.
  def probe_sandbox(&handler)
    handler ||= ->(value) { value }
    Kobako::Sandbox.new(wasm_path: REAL_WASM).tap do |sandbox|
      sandbox.bind("Probe::Sink", ->(*args, **kwargs) { handler.call(args.first || kwargs) })
    end
  end
end
