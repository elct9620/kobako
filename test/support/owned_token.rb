# frozen_string_literal: true

# A stateful host object with no wire representation, so a Handle minted for
# it crosses as a Capability Handle; +owner+ names who minted it, so a test
# tells whose Handle came back.
class OwnedToken
  attr_reader :owner

  def initialize(owner) = (@owner = owner)
end
