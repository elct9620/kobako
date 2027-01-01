# frozen_string_literal: true

require "etc"

require_relative "fingerprint"

module Kobako
  module Bench
    # Keeps each row's sample apart from other work on the machine. Before
    # a row, the worker waits up to +wait+ seconds for the load average to
    # fall to LIMIT per core; a sample whose load passed LIMIT at its start
    # or its end is taken again, ATTEMPTS times at most, and the last one is
    # kept marked as loaded. Each sample records the load at both ends, so
    # rows measured apart can be merged into one result.
    module Load
      # With about half the cores busy, the spin between a run's caller and
      # its guest grows the instruction count by up to 5% in one direction,
      # a drift no spread between starts reveals.
      LIMIT = 0.5
      ATTEMPTS = 3
      POLL = 5

      singleton_class.attr_accessor :wait, :attempts
      self.wait = 300
      self.attempts = ATTEMPTS

      module_function

      # The sample +block+ answers, taken again while the load was high,
      # with the load at its start and its end and whether it ran loaded;
      # a cold sample, whose second take would not be cold, passes one
      # +attempts+.
      def steady(attempts: Load.attempts, read: Fingerprint.method(:load_average), pause: method(:sleep))
        attempts.times do |attempt|
          settle(read, pause)
          before = read.call
          sample = yield
          after = read.call
          loaded = !(quiet?(before) && quiet?(after))
          return sample.merge("load" => [before, after], "loaded" => loaded) unless loaded && attempt < attempts - 1
        end
      end

      # Wait, up to +wait+ seconds, until the load is low enough.
      def settle(read, pause)
        wait_time = 0
        until quiet?(read.call) || wait_time >= wait
          pause.call(POLL)
          wait_time += POLL
        end
      end

      # True when +load+ is at most LIMIT per core, or unknown.
      def quiet?(load) = load.nil? || load / Etc.nprocessors <= LIMIT
    end
  end
end
