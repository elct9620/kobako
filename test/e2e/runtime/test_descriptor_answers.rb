# frozen_string_literal: true

require "test_helper"

# E2E — what a script's descriptors answer where wasi-libc decides: their
# numbers, a seek, a wait, and a call on a standard stream, through the real
# Guest Binary.
class TestE2ERuntimeDescriptorAnswers < Minitest::Test
  include E2eGuestHelper

  OUTCOME = <<~RUBY
    outcome = lambda do |&call|
      call.call
    rescue StandardError => e
      e.class.to_s
    end
  RUBY

  SEEK_PAST_THE_LARGEST_OFFSET = <<~RUBY.freeze
    #{OUTCOME}
    file = File.open("/data/file.txt")
    file.seek(9_223_372_036_854_775_807)
    outcome.call { file.seek(1, IO::SEEK_CUR) }
  RUBY

  WAIT_TO_WRITE_A_READ_ONLY_FILE = <<~RUBY.freeze
    #{OUTCOME}
    ["/data/file.txt", "/ro/file.txt"].map do |path|
      file = File.open(path)
      outcome.call { IO.select(nil, [file], nil, 0) }
    end
  RUBY

  STANDARD_STREAM_CALLS = <<~RUBY.freeze
    #{OUTCOME}
    [outcome.call { $stdout.fsync }, outcome.call { $stdin.pos }, outcome.call { $stdout.seek(0) },
     outcome.call { $stdin.pread(1, 0) }, outcome.call { $stdout.pwrite("x", 0) }]
  RUBY

  LOWEST_CLOSED_NUMBER = <<~RUBY
    first_files = (1..4).map { |i| File.open("/data/held\#{i}", "w") }
    numbers = first_files.map(&:fileno)
    first_files[0].close
    first_files[2].close
    files = (1..3).map { |i| File.open("/data/new\#{i}", "w") }
    opened = files.map(&:fileno)
    [opened[0] == numbers[0], opened[1] == numbers[2], opened[2] > numbers.max]
  RUBY

  WAIT_ON_STDOUT = <<~RUBY.freeze
    #{OUTCOME}
    [outcome.call { IO.select([$stdout], nil, nil, 0) }, IO.select(nil, [$stdout], nil, 0)[1].size]
  RUBY

  def sandbox
    Kobako::Sandbox.new(wasm_path: REAL_WASM)
                   .mount("/data", Kobako::Filesystem::Tmpfs.new("file.txt" => "x"), access: :read_write)
                   .mount("/ro", Kobako::Filesystem::Tmpfs.new("file.txt" => "x"), access: :read)
  end

  # @behavior RT-104
  def test_a_seek_past_the_largest_offset_is_invalid
    assert_equal "Errno::EINVAL", sandbox.eval(SEEK_PAST_THE_LARGEST_OFFSET).value,
                 "File#seek one byte past the largest signed 64-bit offset must raise Errno::EINVAL, as Linux's does"
  end

  # @behavior RT-135
  def test_a_wait_to_write_a_file_open_only_to_read_answers_ebadf
    assert_equal ["Errno::EBADF"] * 2, sandbox.eval(WAIT_TO_WRITE_A_READ_ONLY_FILE).value,
                 "IO.select for writing on a File open only to read beneath a read-write and a read-only Mount " \
                 "must raise Errno::EBADF, as wasi-libc's poll finds no stream to write"
  end

  # @behavior RT-177 RT-178
  def test_a_standard_stream_answers_as_wasi_libc_does
    assert_equal ["Errno::EINVAL", "Errno::ESPIPE", "Errno::ESPIPE", "Errno::EINVAL", "Errno::EINVAL"],
                 sandbox.eval(STANDARD_STREAM_CALLS).value,
                 "$stdout#fsync must raise Errno::EINVAL, $stdin#pos and $stdout#seek Errno::ESPIPE, and " \
                 "$stdin#pread and $stdout#pwrite Errno::EINVAL, as wasi-libc finds no file behind a standard stream"
  end

  # @behavior RT-189
  def test_a_new_descriptor_takes_the_lowest_closed_number
    assert_equal [true, true, true], sandbox.eval(LOWEST_CLOSED_NUMBER).value,
                 "File.open after two Files closed must take the lower closed #fileno, then the higher, then one " \
                 "past every number held"
  end

  # @behavior RT-285
  def test_a_wait_on_what_a_descriptor_never_does_answers_enotsup
    assert_equal ["Errno::ENOTSUP", 1], sandbox.eval(WAIT_ON_STDOUT).value,
                 "IO.select for reading on $stdout must raise Errno::ENOTSUP, as wasi-libc's poll finds no stream " \
                 "to read, and IO.select for writing on it must find it ready"
  end
end
