# frozen_string_literal: true

require "test_helper"

# E2E — what counts against +memory_limit+ from the moment a run's store
# opens: what a guest binary declares is its baseline, and every growth past
# it, whichever memory, table, or heap it lands in, counts against the one
# cap.
class TestE2EMemoryBudget < Minitest::Test
  include E2eGuestHelper

  CAP = 1 << 20

  # Grows 3 MB of the default 4 MiB cap, rescues an exception, then grows
  # 2 MB more than the cap leaves.
  GROW_AFTER_RESCUE = <<~GUEST
    values = []
    3.times { values << ("x" * 1_000_000) }
    begin; raise "any"; rescue StandardError; end
    2.times { values << ("x" * 1_000_000) }
    values.size
  GUEST

  # A guest binary's declared memory and table, each past the cap, are its
  # baseline: the run gets past instantiation and fails only for answering
  # nothing.
  # @behavior S-113
  def test_what_a_guest_binary_declares_takes_none_of_the_memory_cap
    %w[minimal_large_declarations.wat component_large_declarations.wat].each do |artifact|
      error = assert_raises(Kobako::TrapError) { run_fixture(artifact) }

      assert_equal Kobako::TrapError, error.class,
                   "#{artifact}, declaring a 2 MiB memory and a 2 MiB table under a 1 MiB memory_limit, " \
                   "must fail for answering nothing, not as MemoryLimitError; got #{error.class}: #{error.message}"
    end
  end

  # The null guest grows nothing, so any peak would be the heap the engine
  # collects, made before the run.
  # @behavior S-113
  def test_the_first_page_of_the_collected_heap_takes_none_of_the_memory_cap
    assert_equal 0, run_fixture("minimal_null_guest.wat").usage.memory_peak,
                 "a run of a Guest Binary growing nothing through Sandbox#eval must report a memory peak " \
                 "of 0, the first page of the heap the engine collects counted as declared"
  end

  # @behavior S-256
  def test_two_memories_growing_add_up_against_the_memory_cap
    assert_raises(Kobako::MemoryLimitError,
                  "two memories growing 768 KiB each under a 1 MiB memory_limit must raise " \
                  "MemoryLimitError") { run_fixture("minimal_two_memories.wat") }
  end

  # @behavior S-258
  def test_a_table_growing_past_the_memory_cap_raises
    assert_raises(Kobako::MemoryLimitError,
                  "a run growing a table by 2 MiB of entries under a 1 MiB memory_limit must raise " \
                  "MemoryLimitError") { run_fixture("minimal_growing_table.wat") }
  end

  # Building the sandbox instantiates the guest outside any run, so it goes
  # through; only the run's own instantiation is charged.
  # @behavior S-259
  def test_a_start_function_growing_past_the_memory_cap_raises
    assert_raises(Kobako::MemoryLimitError,
                  "a start function growing memory by 2 MiB under a 1 MiB memory_limit must raise " \
                  "MemoryLimitError") { run_fixture("minimal_growing_start.wat") }
  end

  # wasmtime drops the budget's refusal to grow the GC heap and fails the
  # allocation instead; the run still ends as the budget's own failure.
  # @behavior S-259
  def test_a_collected_global_past_the_memory_cap_raises
    assert_raises(Kobako::MemoryLimitError,
                  "a global holding a 2 MiB GC array under a 1 MiB memory_limit must raise " \
                  "MemoryLimitError") { run_fixture("minimal_gc_global.wat") }
  end

  # The host writes the request into room the guest gives, so that growth is
  # the run's; a comment asks nothing of the guest beyond it.
  # @behavior S-260
  def test_a_request_past_the_memory_cap_raises
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: CAP)

    assert_raises(Kobako::MemoryLimitError,
                  "evaluating a 1.5 MB source under a 1 MiB memory_limit must raise MemoryLimitError") do
      sandbox.eval("#{"#" * 1_500_000}\nnil")
    end
  end

  # An exception lives in the engine's collected heap, apart from the linear
  # memory the script grew; both count, so the growth after it finds the cap
  # as full as a run that raised nothing does.
  # @behavior S-257
  def test_a_rescued_exception_leaves_the_memory_cap_as_full
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    assert_raises(Kobako::MemoryLimitError,
                  "growing 2 MB more after growing 3 MB of a 4 MiB memory_limit and rescuing an exception " \
                  "must raise MemoryLimitError") { sandbox.eval(GROW_AFTER_RESCUE) }
  end

  # A service answering a call by yielding once, so each round trips both
  # ways.
  class YieldsOnce
    def once = yield(1)
  end

  # mruby collects what a round trip dropped only once enough of it piled
  # up, which alone grows the peak for the first 120,000 round trips; the
  # guest collects every 100 instead, so the peak holds only what is kept.
  ROUND_TRIPS = <<~GUEST
    trips = 0
    %<calls>d.times do
      Echo.once { |n| n }
      trips += 1
      GC.start if trips %% 100 == 0
    end
    nil
  GUEST

  # Each call leaves a reply the host wrote and each yield an answer the
  # guest wrote; both kept would grow the peak with the count, a page at a
  # time: the smallest allocation is 16 bytes, so 15,000 more calls would
  # show as three pages.
  # @behavior S-262
  def test_a_call_or_a_yield_once_answered_keeps_none_of_the_memory_budget
    peaks = [5_000, 20_000].map do |calls|
      Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: nil).bind("Echo", YieldsOnce.new)
                     .eval(format(ROUND_TRIPS, calls:)).usage.memory_peak
    end

    assert_equal peaks.first, peaks.last,
                 "a run calling a Service 20,000 times, each Call yielding once, must report the memory peak " \
                 "a run making 5,000 such Calls reports"
  end

  # Each String is dropped as the next is built, but mruby collects by its
  # count of objects, so the growth past the cap comes before any
  # collection; only its failing, rather than ending the run, lets mruby
  # collect and build the next.
  # @behavior S-263
  def test_a_run_that_let_go_of_what_it_built_goes_on_past_a_refused_growth
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: 4 << 20)

    assert_equal 200, sandbox.eval('n = 0; 200.times { "x" * 65_536; n += 1 }; n').value,
                 "a run under a 4 MiB memory_limit building and dropping 200 Strings of 64 KiB must answer 200"
  end

  private

  def run_fixture(name)
    Kobako::Sandbox.new(wasm_path: TestPaths.fixture(name), memory_limit: CAP).eval("nil")
  end
end
