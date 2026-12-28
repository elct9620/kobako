# frozen_string_literal: true

require "test_helper"

# E2E — how the Kernel writers take their arguments, through real mruby, held
# to CRuby's: print of none, printf and warn's argument forms, an IO with no
# p, and puts of an Array holding itself.
class TestE2EIoWriters < Minitest::Test
  include E2eGuestHelper

  # A redefined to_s on Integer and Symbol, and an object whose to_s answers
  # no String, each written by IO#write, print, puts, and File.write.
  OWN_TO_S_SCRIPT = <<~RUBY
    class Integer; def to_s(*) = "X"; end
    class Symbol; def to_s = "Y"; end
    class Mute; def to_s = 42; end
    $stdout.write(1, :s); print 2; puts 3; puts Mute.new
    File.write("/data/out", 4)
    File.read("/data/out")
  RUBY

  # @behavior IO-057
  def test_a_written_value_is_rendered_by_its_own_to_s
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    execution = sandbox.mount("/data", Kobako::Filesystem::Tmpfs.new, access: :read_write).eval(OWN_TO_S_SCRIPT)
    assert_equal ["X", true], [execution.value, execution.stdout.match?(/\AXYXX\n#<Mute:0x\h+>\n\z/)],
                 "IO#write, print, puts, and File.write through Sandbox#eval must render a value by its own " \
                 "to_s, and one whose to_s answers no String by its description, as CRuby's rb_obj_as_string"
  end

  # @behavior IO-083
  def test_print_with_no_argument_writes_the_last_line_read
    source = '$_ = "kept"; print; $stdout.print; $_ = nil; print'

    assert_equal "keptkept", Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(source).stdout,
                 "print and IO#print with no argument through Sandbox#eval must write $_, and nothing for nil"
  end

  # @behavior IO-084
  def test_puts_takes_apart_what_answers_to_ary
    source = "pair = Object.new; def pair.to_ary = [1, [nil, 2]]; puts pair"

    assert_equal "1\n\n2\n", Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(source).stdout,
                 "puts through Sandbox#eval must write each element of what an object's to_ary answers"
  end

  # @behavior IO-089
  def test_puts_asks_no_host_object_what_it_is_made_of
    host = Class.new { def to_ary = raise("the host was asked") }.new
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM).bind("Svc::Get", -> { host }).eval(<<~RUBY)
      any = Object.new; def any.respond_to?(*) = true; def any.to_s = "any"
      def any.method_missing(*) = ["apart"]
      puts Svc::Get.call, [Svc::Get.call], Svc::Get, any; warn Svc::Get.call
    RUBY

    assert_match(/\A(#<Kobako::Handle:0x\h+>\n){2}Svc::Get\nany\n#<Kobako::Handle:0x\h+>\n\z/,
                 execution.stdout + execution.stderr,
                 "puts and warn through Sandbox#eval of a host object, a bound constant, and an object whose to_ary " \
                 "comes from method_missing must write each by its string form, calling nothing on the host")
  end

  # @behavior IO-090
  def test_puts_takes_apart_an_array_nested_to_any_depth
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(<<~RUBY)
      deep = ["core"]; 20_000.times { deep = [deep] }
      again = Object.new; def again.to_ary = [1, self]
      puts deep, again
    RUBY

    assert_equal "core\n1\n[...]\n", execution.stdout,
                 "puts through Sandbox#eval must write what an Array 20,000 deep holds, and [...] for an object " \
                 "its own to_ary answers again"
  end

  # @behavior IO-092
  def test_puts_ends_where_an_array_its_element_shortened_does
    source = 'list = []; first = Object.new; first.define_singleton_method(:to_s) { list.clear; "one" }; ' \
             "list.push(first, 2, 3); puts list"

    assert_equal "one\n", Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(source).stdout,
                 "puts through Sandbox#eval must write no line past the end of an Array its element emptied"
  end

  # @behavior IO-050
  def test_printf_and_warn_take_their_arguments_as_crubys_do
    source = 'printf; warn; printf($stderr, "%s", "e"); warn("w", uplevel: 0); 1'
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(source)

    assert_equal ["", "ew\n"], [execution.stdout, execution.stderr],
                 "bare printf and warn through Sandbox#eval must write nothing, printf with $stderr first " \
                 "must write there, and warn with uplevel: must write its message alone"
  end

  # @behavior IO-055
  def test_warn_writes_a_hash_it_is_handed_as_a_message
    source = 'warn({a: 1}); begin; warn("x", foo: 1); rescue ArgumentError => e; e.class.to_s; end'
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(source)

    assert_equal ["ArgumentError", "{a: 1}\n"], [execution.value, execution.stderr],
                 "warn through Sandbox#eval must write a Hash handed as a message, and refuse a keyword " \
                 "it does not take with ArgumentError"
  end

  # @behavior IO-056
  def test_putc_reads_a_float_as_crubys_num2int_does
    source = <<~RUBY
      putc(65.9)
      [Float::NAN, Float::INFINITY].map { |f| begin; putc(f); rescue RangeError => e; e.class.to_s; end }
    RUBY
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(source)

    assert_equal [%w[RangeError RangeError], "A"], [execution.value, execution.stdout],
                 "putc through Sandbox#eval must write 65.9 as A and refuse NaN and an infinity with " \
                 "RangeError, as CRuby's NUM2INT reads a Float"
  end

  # @behavior IO-054
  def test_putc_converts_as_crubys_num2chr_does
    source = <<~RUBY
      o = Object.new; def o.to_int = 66
      putc(o)
      begin; putc(true); rescue TypeError => e; e.class.to_s; end
    RUBY
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(source)

    assert_equal %w[B TypeError], [execution.stdout, execution.value],
                 "putc through Sandbox#eval must write the character of an object answering to_int, and " \
                 "refuse true with TypeError"
  end

  # @behavior IO-051
  def test_an_io_answers_no_p
    source = "begin; $stdout.p(1); rescue NoMethodError => e; e.class.to_s; end"
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(source)

    assert_equal ["NoMethodError", ""], [execution.value, execution.stdout],
                 "$stdout.p through Sandbox#eval must raise NoMethodError, as CRuby's IO defines no p"
  end

  # @behavior IO-053
  def test_an_array_holding_itself_is_put_as_a_placeholder
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval("a = [1]; a << a; puts a; 1")

    assert_equal "1\n[...]\n", execution.stdout,
                 "Kernel#puts of an Array holding itself through Sandbox#eval must write [...] for the inner one"
  end
end
