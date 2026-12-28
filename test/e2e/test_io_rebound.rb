# frozen_string_literal: true

require "test_helper"

# E2E — `$stdout`, `$stderr`, and `$stdin` bound to a script's own object,
# through real mruby, held to CRuby's: the Kernel writers and readers go
# through what the object answers, and refuse one that answers nothing.
class TestE2EIoRebound < Minitest::Test
  include E2eGuestHelper

  def setup
    @sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
  end

  # A channel answering only a write of one argument.
  THROUGH_WRITE = <<~RUBY
    out = Class.new { attr_reader :got; def initialize; @got = ""; end; def write(s); @got += s.to_s; end }
    $stdout = o = out.new
    $stderr = e = out.new
    print "a"; printf("%d", 1); p :b; warn "c"; puts "d", [2]; putc "ef"
    $stdout = STDOUT; $stderr = STDERR
    [o.got, e.got]
  RUBY

  # @behavior IO-091
  def test_a_rebound_write_takes_a_line_and_its_newline_apart
    script = "calls = []; $stdout = o = Object.new; o.define_singleton_method(:write) { |*all| calls << all }\n" \
             "puts 'a'; p 1; calls"

    assert_equal [["a"], ["\n"], ["1"], ["\n"]], @sandbox.eval(script).value,
                 "puts and p through Sandbox#eval must hand a rebound $stdout the text and the newline in two calls"
  end

  # @behavior IO-049
  def test_the_kernel_writers_reach_a_rebound_channel_through_its_write
    assert_equal ["a1:b\nd\n2\ne", "c\n"], @sandbox.eval(THROUGH_WRITE).value,
                 "print, printf, p, warn, puts, and putc through Sandbox#eval must reach a rebound $stdout or " \
                 "$stderr answering only a write of one argument"
  end

  WITH_NO_WRITE = <<~RUBY
    $stdout = nil; $stderr = 1
    [-> { print 1 }, -> { puts 1 }, -> { p 1 }, -> { warn 1 }].map do |call|
      call.call
    rescue TypeError => e
      e.message
    end
  RUBY

  # @behavior IO-082
  def test_a_writer_refuses_a_stream_with_no_write
    assert_equal (["$stdout must have write method, NilClass given"] * 3) +
                 ["$stderr must have write method, Integer given"], @sandbox.eval(WITH_NO_WRITE).value,
                 "print, puts, p, and warn through Sandbox#eval must raise the TypeError CRuby raises when " \
                 "$stdout is set to nil and $stderr to 1"
  end

  # @behavior IO-069
  def test_the_kernel_readers_reach_a_rebound_stdin
    script = <<~RUBY
      source = Object.new
      def source.gets(*) = "rebound"
      $stdin = source
      [gets, $_]
    RUBY

    assert_equal %w[rebound rebound], @sandbox.eval(script).value,
                 "Kernel#gets through Sandbox#eval must read the object bound to $stdin and keep its line in $_"
  end

  WITH_NO_READER = <<~RUBY
    $stdin = Object.new
    [-> { gets }, -> { readline }, -> { readlines }].map do |call|
      call.call
    rescue NoMethodError => e
      e.message
    end
  RUBY

  # @behavior IO-085
  def test_a_reader_missing_from_a_rebound_stdin_raises_no_method_error
    assert_equal %w[gets readline readlines].map { |name| "private method '#{name}' called for Object" },
                 @sandbox.eval(WITH_NO_READER).value,
                 "gets, readline, and readlines through Sandbox#eval must raise NoMethodError where the object " \
                 "bound to $stdin has none of its own"
  end
end
