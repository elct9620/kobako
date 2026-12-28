# frozen_string_literal: true

# A run that keeps every value one expression answers until its memory_limit
# is full, to see whether any came short as room ran out.
module MemoryFilling
  # Raises for a value come short; what is let go of before the answer leaves
  # room to answer.
  KEEPING = <<~RUBY
    kept = []
    begin
      loop do
        kept << (%<expression>s)
        raise "a value came short" if kept.last.size != %<size>d
      end
    rescue NoMemoryError, Kobako::Transport::Error
      kept = nil
      :full
    end
  RUBY

  # +:full+ once +sandbox+ is refused more memory, by an exception its guest
  # rescues or by the end of the run, every value +expression+ answered until
  # then holding +size+ elements; raises as soon as one holds fewer.
  def kept_until_full(sandbox, expression, size)
    sandbox.eval(format(KEEPING, expression:, size:)).value
  rescue Kobako::MemoryLimitError
    :full
  end
end
