# frozen_string_literal: true

require_relative "summary"

module Kobako
  module Bench
    # How one sample is timed: a step called at least its row's iterations
    # and for at least +run_duration+ seconds, as benchmark_driver runs a
    # job, so a fast step is timed over
    # many calls, each call's time kept for the percentiles.
    module Timing
      # The fewest calls whose times give a 99th percentile apart from the
      # largest time.
      PERCENTILE_STEPS = 100

      singleton_class.attr_accessor :run_duration
      self.run_duration = 1.0

      module_function

      # The seconds of each call of +block+, called +steps+ times at least
      # and until the calls have run for +duration+ seconds.
      def sample(steps, duration = run_duration)
        times = []
        start = now
        while times.size < steps || now - start < duration
          before = now
          yield
          times << (now - before)
        end
        times
      end

      # The mean of +times+, and their median and 99th percentile when
      # there are enough of them to tell the percentile from the largest.
      def latency(times)
        enough = times.size >= PERCENTILE_STEPS
        { "time" => mean(times),
          "p50" => (Summary.quantile(times, 0.5) if enough),
          "p99" => (Summary.quantile(times, 0.99) if enough) }
      end

      def mean(times) = times.sum / times.size

      # Seconds per call of +block+ over +steps+ calls.
      def time(steps, &block)
        start = now
        steps.times { block.call }
        (now - start) / steps
      end

      def now = Process.clock_gettime(Process::CLOCK_MONOTONIC)
    end
  end
end
