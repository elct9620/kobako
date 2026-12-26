# frozen_string_literal: true

# Has a worker read the load of a machine that stays busy, so each of its rows
# waits as long as the session allows. Only in a worker: the test process
# loads this file too, and reads its own machine.
Kobako::Bench::Fingerprint.define_singleton_method(:load_average) { 10_000.0 } if defined?(Kobako::Bench::Worker)
