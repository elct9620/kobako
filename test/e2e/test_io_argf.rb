# frozen_string_literal: true

require "test_helper"

# E2E — what the Kernel readers read once ARGV names files, through real
# mruby: each file in turn, `-` for the standard input, as CRuby's ARGF.
class TestE2EIoArgf < Minitest::Test
  include E2eGuestHelper
  include Handshake

  # A guest reading through the Kernel readers, each read beside what ARGV
  # holds after it, and what readline raises at the end.
  ARGF_SCRIPT = <<~RUBY
    p [gets, ARGV]
    p [gets, ARGV]
    p [readline, ARGV]
    p [readlines, ARGV]
    begin; readline; rescue EOFError => e; p e.class; end
  RUBY

  def setup
    @sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                              .mount("/data", Kobako::Filesystem::Tmpfs.new("a" => "a1\na2\n", "b" => "b1\n"))
  end

  # @behavior IO-078
  def test_the_kernel_readers_read_the_files_argv_names
    assert_equal %(["a1\\n", ["-", "/data/b"]]\n["a2\\n", ["-", "/data/b"]]\n["s1\\n", ["/data/b"]]\n) +
                 %([["b1\\n"], []]\nEOFError\n),
                 output_of(ARGF_SCRIPT, "/data/a", "-", "/data/b", stdin: "s1\n"),
                 "Sandbox#open with files and - after the program must let gets, readlines, and readline read " \
                 "each file in turn and - from the standard input, shifting ARGV as each opens, as CRuby's ARGF"
  end

  # @behavior IO-078
  def test_a_file_named_after_reading_the_standard_input_is_read_next
    assert_equal %("s1\\n"\n"b1\\n"\nnil\n),
                 output_of('p gets; ARGV << "/data/b"; p gets; p gets', stdin: "s1\n"),
                 "Sandbox#open of a script that reads the standard input with gets, then adds a file to ARGV, " \
                 "must let the next gets read that file, as CRuby's ARGF switches to it"
  end

  private

  # What +script+, run by Sandbox#open with the given words, writes to its standard
  # output once it read +stdin+.
  def output_of(script, *, stdin:)
    input, stdout, stderr, waiter = @sandbox.open("-e", script, *)
    input.write(stdin)
    input.close
    within("the process's output and its end") { stdout.read.tap { waiter.join } }
  ensure
    [input, stdout, stderr].each { |io| io&.close }
  end
end
