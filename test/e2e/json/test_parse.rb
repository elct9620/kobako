# frozen_string_literal: true

require "test_helper"

# E2E — JSON.parse value mapping and malformed handling through
# the real json guest.
class TestJsonParse < Minitest::Test
  include JsonGuestHelper
  include MemoryFilling

  # @behavior JS-001
  def test_parse_maps_each_json_value_to_its_native_type
    result = eval_json(<<~RUBY)
      JSON.parse('{"s":"x","n":1,"f":1.5,"t":true,"f2":false,"z":null,"a":[1,2]}')
    RUBY

    assert_equal({ "s" => "x", "n" => 1, "f" => 1.5, "t" => true, "f2" => false, "z" => nil, "a" => [1, 2] },
                 result,
                 "JSON.parse through the json guest must map each JSON value to its native mruby type with String keys")
  end

  # The class-naming key is what lets a document build objects of its
  # choosing, so a class standing ready to answer it must not be asked.
  CLASS_NAMING_DOCUMENT = <<~RUBY
    $built = false
    class Widget
      def self.json_create(_object) = ($built = true)
    end
    [JSON.parse('{"json_class":"Widget","v":1}'), $built]
  RUBY

  # @behavior JS-059
  def test_parse_answers_a_class_naming_member_as_plain_data
    result, = eval_json(CLASS_NAMING_DOCUMENT)

    assert_equal({ "json_class" => "Widget", "v" => 1 }, result,
                 "JSON.parse through the json guest must answer a json_class member as a plain Hash")
  end

  # @behavior JS-063
  def test_parse_never_builds_the_class_a_member_names
    _, built = eval_json(CLASS_NAMING_DOCUMENT)

    refute built, "JSON.parse through the json guest must never build the class a json_class member names"
  end

  # @behavior JS-002
  def test_parse_accepts_a_top_level_scalar
    assert_equal 42, eval_json('JSON.parse("42")'),
                 "JSON.parse of a bare JSON number through the json guest must yield the scalar"
  end

  # @behavior JS-003
  def test_parse_preserves_object_member_order
    keys = eval_json('JSON.parse(%q({"z":1,"a":2,"m":3})).keys')

    assert_equal %w[z a m], keys,
                 "JSON.parse through the json guest must preserve JSON object member order in the resulting Hash"
  end

  # Malformed, truncated, and trailing-content input each raise
  # JSON::ParserError, attributed as Kobako::SandboxError when uncaught.
  # @behavior JS-004
  def test_malformed_input_raises_parser_error
    ['JSON.parse("{bad}")', 'JSON.parse("[1,2")', 'JSON.parse("")', 'JSON.parse("1 2")'].each do |code|
      assert_guest_raises "JSON::ParserError", code
    end
  end

  # JSON::ParserError is a real guest exception, not a host trap.
  # @behavior JS-005
  def test_parser_error_is_rescuable_in_guest
    result = eval_json('begin; JSON.parse("{bad}"); "no-error"; rescue JSON::ParserError; "rescued"; end')

    assert_equal "rescued", result,
                 "a guest must be able to rescue JSON::ParserError raised by a malformed JSON.parse"
  end

  # The constant naming the error class is the guest's to reassign, so the
  # failure path has to answer for a name that no longer holds an exception
  # class. Reported as the lookup's own error, it stays inside the invocation.
  REPLACED_ERROR_CLASS = <<~RUBY
    JSON.const_set(:ParserError, 1)
    begin
      JSON.parse("{bad}")
      "no-error"
    rescue => e
      e.class.to_s
    end
  RUBY

  # @behavior JS-047
  def test_a_replaced_error_class_is_reported_not_fatal
    assert_equal "TypeError", eval_json(REPLACED_ERROR_CLASS),
                 "a parse failure whose error class the guest replaced through #eval must reach " \
                 "the guest as the lookup's own error, which the guest rescues"
  end

  # @behavior JS-066
  def test_a_member_named_as_the_parser_marks_numbers_is_a_member
    text = '{"$serde_json::private::Number":"5"}'
    assert_equal [{ "$serde_json::private::Number" => "5" }, text],
                 eval_json("h = JSON.parse('#{text}'); [h, JSON.generate(h)]"),
                 "JSON.parse of #{text} must answer a Hash holding that member, which JSON.generate writes back"
  end

  # @behavior JS-067
  def test_what_no_value_holds_exactly_raises_parser_error
    ['JSON.parse("1e309")', 'JSON.parse("[-1e309]")', 'JSON.parse("\"\xFF\"")'].each do |code|
      assert_guest_raises "JSON::ParserError", code
    end
  end

  # @behavior JS-068
  def test_the_last_member_of_one_name_is_kept
    assert_equal [{ "a" => 2 }, '{"a":2}'],
                 eval_json(%q([JSON.parse('{"a":1,"a":2}'), JSON.generate({ "a" => 1, a: 2 })])),
                 "a member named twice through JSON.parse, and a String key beside its Symbol through " \
                 "JSON.generate, must leave the later value alone"
  end

  # @behavior JS-069
  def test_a_document_is_never_cut_short
    [[1] * 100, [1] * 1500, (0...700).to_h { |at| ["k#{at}", 1] }].each do |document|
      sandbox = Kobako::Sandbox.new(wasm_path: JSON_WASM, memory_limit: 4 << 20)

      assert_equal :full, kept_until_full(sandbox, "JSON.parse(#{document.to_json.inspect})", document.size),
                   "JSON.parse of #{document.size} elements until the 4 MiB memory_limit is full must answer each " \
                   "whole"
    end
  end

  # @behavior JS-062
  def test_a_source_that_is_not_a_string_is_refused
    %w[1 :a nil].each { |source| assert_guest_raises("TypeError", "JSON.parse(#{source})") }
  end
end
