# frozen_string_literal: true

require "test_helper"

# E2E — memory running out inside a call the host made into the guest, an
# entrypoint's or a yielded block's, through the real Guest Binary.
class TestE2EMemoryOutInCalls < Minitest::Test
  include E2eGuestHelper

  # Holds +n+ small Arrays, then hands them to a block taking each as a
  # splat, which allocates one more at every step.
  FILL = "Fill = ->(n) { values = []; n.times { values << [1, 2, 3, 4] }; values.any? { |x| false } }"

  # Goes through the Arrays inside the block and lets go of them in the +rescue+, so
  # the script has room to go on.
  RESCUE_SCRIPT = <<~GUEST
    values = []
    Size.number.times { values << [1, 2, 3, 4] }
    begin
      Size.once { values.any? { |x| false } }
    rescue NoMemoryError
      values = nil
      "rescued"
    end
  GUEST

  # Sizes whose Arrays leave little of a 4 MiB cap, each running out at
  # another element. The ones a run could get past come about 700 in a row, so
  # a step under half of that meets each such row.
  SIZES = (17_000..24_000).step(300)

  # A service yielding the number it holds once to the guest's block.
  YieldsNumber = Struct.new(:number) do
    def once = yield(number)
  end

  # @behavior S-350
  def test_an_entrypoint_out_of_memory_raises_memory_limit_error
    errors = raised_by_each_size { |sandbox, size| sandbox.run(:Fill, size) }

    assert_equal [Kobako::MemoryLimitError], errors,
                 "Sandbox#run of an entrypoint filling a 4 MiB memory_limit must raise MemoryLimitError, " \
                 "at whichever element the memory runs out"
  end

  # @behavior S-350
  def test_a_block_out_of_memory_raises_memory_limit_error
    assert_equal [Kobako::MemoryLimitError], raised_by_block("Size.once { |n| Fill.call(n) }"),
                 "a block a service yields to, filling a 4 MiB memory_limit, must end the run with " \
                 "MemoryLimitError, at whichever element the memory runs out"
  end

  # @behavior S-350
  def test_a_script_rescuing_a_block_out_of_memory_meets_no_other_error
    assert_equal [Kobako::MemoryLimitError], raised_by_block(RESCUE_SCRIPT),
                 "a script rescuing NoMemoryError around a service whose block fills a 4 MiB memory_limit must " \
                 "answer or raise MemoryLimitError, never an error of code it does not hold"
  end

  private

  def raised_by_block(source)
    raised_by_each_size { |sandbox, size| sandbox.bind("Size", YieldsNumber.new(size)).eval(source) }
  end

  # The distinct classes the block's runs raise over SIZES, each on a Sandbox
  # under a 4 MiB cap; a size that still fits raises none.
  def raised_by_each_size
    SIZES.filter_map do |size|
      yield Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: 4 << 20).preload(code: FILL, name: :Fill), size
      nil
    rescue Kobako::Error => e
      e.class
    end.uniq
  end
end
