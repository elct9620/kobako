# frozen_string_literal: true

# A request body the host app wrote: no wire representation, and a +#read+
# of its own for the guest to call back through.
class AnswersRead
  def initialize(text) = @text = text
  def read = @text
end
