# frozen_string_literal: true

require "test_helper"

# E2E — the outcome (#eval return) value path through real mruby:
# embedded-NUL fidelity, the 128-level structural depth guard, Float /
# Integer bit-fidelity, native Array / Hash round-trips, and the
# +try_codec_value+ raise-on-unrepresentable contract. The transport
# (dispatch-arg) counterpart lives in test_dispatch_args.rb; the same value
# types' cross-frontend agreement is pinned differentially in
# test/parity/test_values.rb.
class TestE2EOutcomeValues < Minitest::Test
  include E2eGuestHelper

  # The wire str type is UTF-8 text
  # and an embedded NUL is a valid UTF-8 codepoint, so a String / Symbol /
  # Hash key carrying one must round-trip as an ordinary result. The guest
  # result encoder read mruby strings as C strings, which truncate at and
  # raise on NUL; on the outcome-encode path that raise had no protect frame
  # and hard-trapped the whole eval. Reading by length keeps the NUL bytes
  # and the value crosses the boundary intact. The three shapes exercise the
  # distinct encoder branches that all funnel through the same string read.
  # @behavior S-071
  def test_embedded_nul_round_trips_through_the_result_encoder
    {
      '"a\x00b"' => "a\x00b",
      '"a\x00b".to_sym' => :"a\x00b",
      '{ "k\x00" => 1 }' => { "k\x00" => 1 }
    }.each do |code, expected|
      sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

      assert_equal expected, sandbox.eval(code).value,
                   "a returned value carrying an embedded NUL (#{code}) must round-trip " \
                   "intact through the result encoder, not hard-trap the eval"
    end
  end

  # The same length-based string read governs the Panic envelope message, a
  # separate call site from the result path: a raised exception whose message
  # holds a NUL must surface as a clean, rescuable SandboxError rather than an
  # unrescuable hard trap.
  # @behavior S-072
  def test_embedded_nul_in_raised_message_is_a_clean_sandbox_error
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    err = assert_raises(Kobako::SandboxError) { sandbox.eval('raise "a\x00b"') }

    assert_equal "RuntimeError", err.class_name,
                 "a NUL in a raised message must reach the host as a clean SandboxError, not a trap"
    assert_match(/a\x00b/, err.message,
                 "the NUL-bearing message must survive the length-based read intact")
  end

  # The guest encoder caps its
  # recursive walk at 128 levels — the MessagePack limit the host decoder
  # already enforces. A return value that nests deeper, or that holds a
  # reference cycle (unbounded depth), has no wire representation and must
  # surface as a clean, rescuable SandboxError rather than overflowing
  # the wasm stack into an unrescuable hard trap. A direct Array cycle, a Hash
  # self-cycle, and a structure far past the cap each exercise the guard.
  # @behavior S-073
  def test_over_depth_or_cyclic_result_is_a_clean_sandbox_error
    ["a = []; a << a; a", "h = {}; h[:self] = h; h", "a = 0; 5000.times { a = [a] }; a"].each do |code|
      sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
      assert_raises(Kobako::SandboxError,
                    "an over-deep or cyclic result (#{code}) must fail cleanly, not hard-trap") do
        sandbox.eval(code)
      end
    end
  end

  # A structure nested within the cap round-trips unaffected — the guard
  # rejects only what would otherwise overflow, not ordinary nested data.
  # Unwrapping every level pins that all 100 levels and the innermost value
  # survive, so a silent truncation to a shallower array would still fail.
  # @behavior S-074
  def test_nesting_within_the_cap_round_trips
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    result = sandbox.eval("a = 0; 100.times { a = [a] }; a").value

    depth = 0
    node = result
    while node.is_a?(Array)
      depth += 1
      node = node.first
    end

    assert_equal 100, depth, "all 100 nesting levels must round-trip, not be truncated"
    assert_equal 0, node, "the innermost value must survive the round-trip intact"
  end

  # A Float the guest returns reaches the host bit-identical. `0.1 + 0.2` is
  # the witness: its IEEE-754 result is `0.30000000000000004`, and any text
  # formatting narrower than 17 digits loses the trailing 4. Equality is bit
  # equality here, since the codec carries a Float as msgpack `float 64`.
  # @behavior S-075
  def test_outcome_float_precision_round_trips_full_f64
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    result = sandbox.eval("0.1 + 0.2").value
    assert_equal 0.30000000000000004, result,
                 "Sandbox#eval of 0.1 + 0.2 must answer the bit-identical Float 0.30000000000000004"
  end

  # An Integer the guest returns reaches the host whole. 2^40 ± 1 lies past
  # 32 bits, so it exercises the 64-bit Integer of the MRB_INT64 build.
  # @behavior S-076
  def test_outcome_integer_round_trips_via_direct_unbox
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    assert_equal 1_099_511_627_777, sandbox.eval("1_099_511_627_777").value,
                 "Sandbox#eval of an Integer past 32 bits must answer it whole"
    assert_equal(-1_099_511_627_777, sandbox.eval("-1_099_511_627_777").value,
                 "Sandbox#eval of a negative Integer past 32 bits must answer it whole")
  end

  # outcome path: +try_codec_value+ raises on a type outside the 11-entry
  # wire type set rather than handing the host a misleading String through
  # an implicit inspect / to_h / to_s conversion. The transport
  # (dispatch-arg) path rejects the same way — its pin lives in
  # test_dispatch_args.rb.
  UNREPRESENTABLE_OUTCOME_SCRIPT = "Object.new"

  # @behavior S-135
  def test_outcome_unrepresentable_value_raises_sandbox_error
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    err = assert_raises(Kobako::SandboxError) do
      sandbox.eval(UNREPRESENTABLE_OUTCOME_SCRIPT)
    end

    assert_match(/not a supported sandbox value type/, err.message,
                 "an #eval return value of a type the wire cannot represent must take " \
                 "the Panic path as Kobako::SandboxError, never an implicit inspect String")
  end

  # A subclass may change what its instances hold, so only an instance of
  # String, Array, or Hash itself crosses as one.
  SUBCLASS_OUTCOME_SCRIPT = "class Sub < %<base>s; end; Sub.new"

  # @behavior S-135
  def test_outcome_of_a_built_in_subclass_raises_sandbox_error
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    %w[String Array Hash].each do |base|
      err = assert_raises(Kobako::SandboxError) { sandbox.eval(format(SUBCLASS_OUTCOME_SCRIPT, base: base)) }

      assert_match(/not a supported sandbox value type/, err.message,
                   "an #eval return value whose class inherits from #{base} must take the Panic path " \
                   "as Kobako::SandboxError, not cross as a #{base}")
    end
  end

  # ── Native Array / Hash round-trips ─────────────
  #
  # The closed 11-type wire set maps
  # msgpack array → mruby Array and msgpack map → mruby Hash. Both
  # directions must travel in full by value with element-level fidelity.

  # Outcome path: a script whose last expression is an mruby Array must
  # serialize as +Value::Array+ on the wire, not as the +inspect+
  # string. Mixed-element fidelity (Integer + String + Symbol) is part
  # of the contract.
  # @behavior S-077
  def test_outcome_array_returns_native_array
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    result = sandbox.eval('[1, "a", :b]').value

    assert_equal [1, "a", :b], result,
                 "an mruby Array returned through #eval must arrive as a Ruby Array with " \
                 "preserved element types"
  end

  # Outcome path: an mruby Hash must serialize as +Value::Map+ and
  # arrive as a Ruby Hash. Symbol-vs-String key distinction is part of
  # the wire contract: +"a"+ and +:a+ are not wire-equivalent.
  # @behavior S-078
  def test_outcome_hash_returns_native_hash
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    result = sandbox.eval('{a: 1, "b" => 2}').value

    assert_equal({ a: 1, "b" => 2 }, result,
                 "an mruby Hash returned through #eval must arrive as a Ruby Hash preserving " \
                 "the Symbol-vs-String key distinction")
  end

  # Empty collection round-trips. These two tests pin the canonical
  # wire encoding end-to-end — an empty Hash is +Value::Map(vec![])+,
  # never a +"{}"+ string sentinel — so any converter regression that
  # re-introduces a sentinel string surfaces immediately.
  # @behavior S-079
  def test_outcome_empty_array_round_trips
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    assert_equal [], sandbox.eval("[]").value,
                 "outcome path: empty Array must arrive as `[]`, not the inspect string"
  end

  # @behavior S-080
  def test_outcome_empty_hash_round_trips
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    assert_equal({}, sandbox.eval("{}").value,
                 "an empty Hash returned through Sandbox#eval must arrive as an empty Hash, never a String")
  end
end
