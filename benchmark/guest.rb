# frozen_string_literal: true

require_relative "workloads"

module Kobako
  module Bench
    # The work the guest rows run: what a script reaches into across the
    # boundary beyond one plain Service call, each grown along one axis an
    # agent's script or its host can grow it by.
    module Guest
      # A team a tool hands back as an object, whose lead is another, so
      # the guest reaches the lead through a call on the team's Handle.
      Team = Struct.new(:lead)

      # The team lookup tool, answering the same team for any name.
      class Teams
        def initialize
          @team = Team.new(Workloads::User.new("ada"))
        end

        def find(_name) = @team
      end

      # The entry points a Handle-holding run calls: one holds the Handles
      # it is given, one also calls the first of them +calls+ times.
      HOLD = "Hold = ->(*users) { nil }"
      CALL = "Call = ->(calls, *users) { user = users.first; calls.times { user.name }; nil }"

      module_function

      # A Sandbox at sample rate +rate+ with the Handle-holding entry
      # points preloaded.
      def handle_sandbox(rate)
        Kobako::Sandbox.new(sample_rate: rate)
                       .preload(code: HOLD, name: :Hold).preload(code: CALL, name: :Call)
      end

      # +count+ host objects, each crossing into a run as a Handle.
      def users(count) = Array.new(count) { |index| Workloads::User.new("user#{index}") }

      # A script of +count+ statements, each a step of a sum.
      def statements(count) = ["sum = 0", *Array.new(count - 1, "sum += 1")].join("\n")

      # A script answering an Array nested +depth+ deep around a 1 KiB
      # String.
      def nested_array(depth) = "value = \"x\" * 1024; #{depth}.times { value = [value] }; value"

      # A Sandbox at sample rate +rate+ with a Service bound at each of
      # +paths+.
      def bound_sandbox(rate, paths)
        paths.reduce(Kobako::Sandbox.new(sample_rate: rate)) do |sandbox, path|
          sandbox.bind(path, Workloads::KvStore.new)
        end
      end
    end
  end
end
