# frozen_string_literal: true

source "https://rubygems.org"

# Specify your gem's dependencies in kobako.gemspec
gemspec

# Tooling the Rakefile and tests require by name carries require: false,
# which is what keeps its signatures out of the RBS collection Steep loads.
gem "rake", "~> 13.0"
gem "rake-compiler", require: false

# Vendors the pinned mruby + wasi-sdk toolchains and builds libmruby.a
# (rake beni:build) against build_config/wasi.rb. Top-level rather than
# development-grouped because the Rakefile requires "beni/tasks"
# unconditionally, same as rake-compiler above. The gem and the wasm/
# workspace's `beni` crate release in lockstep, so the two sides pin the
# same series and move together.
gem "beni", "~> 0.27.0", require: false

# Dev-only tooling, grouped so a constrained environment can exclude it
# via BUNDLE_WITHOUT=development. The rb-sys-dock cross-compile container
# currently resolves the full Gemfile (rake-compiler-dock 1.12 ships
# Ruby 4.0), so the group is a boundary, not a workaround.
group :development do
  gem "irb", require: false
  gem "minitest", "~> 6.1", require: false

  # Runs the Ruby suite in one process per available CPU.
  gem "parallel_tests", "~> 5.9", require: false
  gem "rubocop", "~> 1.92", require: false

  # Static type checker. Signatures live in sig/.
  gem "steep", "~> 2.1", require: false

  # benchmark-ips drives the regression benchmarks in benchmark/.
  # Dev-only — the gem itself does not depend on it.
  gem "benchmark-ips", "~> 2.15", require: false

  # Reads the process's retired-instruction count for the benchmark gate in
  # benchmark/v2/. A default gem only through Ruby 3.4.
  gem "fiddle", "~> 1.1", require: false

  # The Fiber scheduler the tests hand a run's wait to. A Host App brings
  # its own; the gem itself does not depend on it.
  gem "async", "~> 2.46", require: false

  # The tracer provider and in-memory exporter the OpenTelemetry subscriber's
  # tests hand their spans to. A Host App brings its own; the gem loads the
  # API only once a subscriber is built.
  gem "opentelemetry-sdk", "~> 1.13", require: false
end
