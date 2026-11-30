# frozen_string_literal: true

require_relative "handshake"

# A child script's waits, loaded into every child ChildProcess starts. A wait
# that never ends stops the child at once, whichever Thread waited, with what
# never happened on its standard error, where the parent's failure reads it.
module ChildHandshake
  extend Handshake

  def self.flunk(message)
    warn message
    exit!(1)
  end
end
