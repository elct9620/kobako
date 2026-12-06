# frozen_string_literal: true

# A stateful host object a Service hands the guest, reaching it as a handle
# whose +greet+ calls back to this instance.
class Greets
  def initialize(name) = (@name = name)
  def greet = "hi,#{@name}"
end
