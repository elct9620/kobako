# frozen_string_literal: true

# A stateful host object with no wire representation, so a handle minted for
# it crosses as a capability handle; +owner+ names who minted it, so a test
# tells whose handle came back.
class OwnedToken
  attr_reader :owner

  def initialize(owner) = (@owner = owner)
end
