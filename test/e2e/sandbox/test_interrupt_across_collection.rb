# frozen_string_literal: true

require "test_helper"

# E2E — an Interrupt a Service raises, held while the run closes the files the
# guest left open, through the real guest binary. The run is a child process,
# as raising an exception Ruby already freed crashes the process.
class TestE2EInterruptAcrossCollection < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  # Each close collects, then fills the memory let go of.
  CHILD = <<~RUBY
    require "kobako"
    Stat = Data.define(:directory?, :size, :ino)
    file = Class.new { def close = (GC.start; $filler = Array.new(50_000) { |nth| "taken \#{nth}" }) }
    filesystem = Class.new do
      define_method(:stat) { |path| path.empty? ? Stat.new(true, 0, 1) : Stat.new(false, 0, 2) }
      define_method(:open) { |_path, _flags| file.new }
    end
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym)
                             .mount("/data", filesystem.new)
    sandbox.bind("Host::Interrupt", ->(nth) { raise Interrupt, "stop \#{nth}" })
    20.times do |nth|
      sandbox.eval("$file = File.open('/data/note.txt'); Host::Interrupt.call(\#{nth})")
    rescue Interrupt => e
      puts e.message
    end
  RUBY

  %i[hold release].each do |gvl|
    define_method(:"test_an_interrupt_reaches_its_caller_past_a_close_that_collects_under_#{gvl}") do
      assert_equal Array.new(20) { |nth| "stop #{nth}" }, run_ruby(CHILD, gvl.to_s).lines(chomp: true),
                   "an Interrupt a Service raises must reach the caller of Sandbox#eval with gvl: :#{gvl}, its " \
                   "message whole, though the close of the guest's open file collects garbage first"
    end
  end
end
