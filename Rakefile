# frozen_string_literal: true

require "bundler/gem_tasks"

require_relative "tasks/support/suites"

desc "Run the Ruby suite, without the extra suites (test:stress, bench:test)"
task test: "test:oracles" do
  Suites.run(Suites.default_directories)
end

# What the main +test+ task leaves out, and the release tooling it runs too,
# runnable alone; a test needing a Guest Binary skips.
namespace :test do
  # The Rust oracles the suite drives, built once before its processes start:
  # a cargo build re-links a binary even when nothing changed, and one process
  # re-linking it fails another spawning it.
  task :oracles do
    require_relative "test/support/cargo_oracle"
    CargoOracle.build_all(File.join(__dir__, "crates", "kobako-parity"))
  end

  desc "Run the tests that hold only at an extreme, and the fuzz tests for more iterations (not in release gate)"
  task stress: :oracles do
    iterations = ENV.fetch("KOBAKO_FUZZ_ITERATIONS", Suites::FUZZ_ITERATIONS)
    Suites.run(Suites::STRESS.directories, env: { "KOBAKO_FUZZ_ITERATIONS" => iterations })
  end

  desc "Run only the release-tooling suites (test/tasks/)."
  task :tasks do
    ruby "-Ilib", "-Itest", "-e", %(Dir["test/tasks/test_*.rb"].each { |f| require File.expand_path(f) })
  end
end

require "rubocop/rake_task"

RuboCop::RakeTask.new

require "steep/rake_task"

Steep::RakeTask.new

require "rb_sys/extensiontask"

# `bundler/gem_tasks` exposes `rake build` (and therefore `rake release`,
# which depends on it). `data/kobako.wasm` is gitignored, so we chain
# `wasm:build` here to guarantee the Guest Binary is present and fresh
# before the gem is packaged. Cargo recompiles only what changed, so this
# costs little when the source tree hasn't.
task build: %i[compile wasm:build]

GEMSPEC = Gem::Specification.load("kobako.gemspec")

RbSys::ExtensionTask.new("kobako", GEMSPEC) do |ext|
  ext.lib_dir = "lib/kobako"
  # Enable `rake gem:<platform>` tasks so oxidize-rb/actions/cross-gem can
  # cross-compile precompiled native gems via rb-sys-dock.
  ext.cross_compile = true
  # Beside the multi-ABI gem, ship one gem per Ruby ABI, so RubyGems 4.1 and
  # later download one copy of the ext instead of one per ABI.
  ext.content_addressable = true
end

require "beni/tasks"

# The mruby build: `rake beni:build` vendors the pinned
# wasi-sdk + mruby toolchains and drives mruby's own rake against
# build_config/wasi.rb, producing vendor/mruby/build/wasip2/lib/libmruby.a
# (+ its libmruby.flags.mak sidecar) for the Guest Binary, and the host
# archive the guest crates' host-target unit tests link against.
# Windows builds no Guest Binary, so it vendors no wasi-sdk and stages the
# host archive alone; CI hands it the Guest Binaries another host built.
# wasi-sdk 35 is the first whose WASI 0.2 libc ends a process with the
# status it was given, through `exit-with-code`; each platform's tarball
# has its own digest, published on the release.
Beni::Tasks.new do
  build_config "build_config/wasi.rb"

  unless Gem.win_platform?
    toolchain "wasi-sdk" do
      version "35.0"
      sha256 "arm64-linux" => "9f80f1cf1a9fcbcd205a9ac1f0a73b3e979b1f21a91838969429a4fd6401c76d",
             "arm64-macos" => "257b6c4cf1fa06006418c59e7c53a5ccf7d7020a8f18698ddef5550c17db3109",
             "x86_64-linux" => "92848e3c1e3ba924d88489232ab916af7e7ff143ae9dd5f0e437ee0ba4e88d72",
             "x86_64-macos" => "6499bc021cfe4d9130505ea54e3fa2334c994db8839051fb400eefbbe55f3b52"
    end
  end

  target :host
  unless Gem.win_platform?
    target :wasip2 do
      toolchain "wasi-sdk"
    end
  end
end

# Load tasks/**/*.rake (the Guest Binary build + bench/coverage wrappers). Each .rake file
# is self-contained; see tasks/wasm/ for the Guest Binary flow.
Dir.glob("tasks/**/*.rake").each { |t| load t }

# The checks split as the build does: the guest's need the mruby archive
# beni stages, the host's need only the Guest Binaries, so a host given
# them by another, as CI's build jobs are, never stages the archive.
namespace :check do
  # Every variant a suite drives is built: the journey tests
  # (test/e2e/test_journeys.rb) drive the pure data/kobako.wasm, the
  # focused regexp suite (test/e2e/regexp/) the regexp variants and the
  # full one, and the json suite (test/e2e/json/) the json variant —
  # omitting one leaves its tests to fail under CI. Cargo recompiles only
  # what changed, so an unchanged tree costs a fingerprint check and a bake.
  desc "Build every Guest Binary and check the guest crates"
  task guest: ["wasm:build", "wasm:build:regexp", "wasm:build:regexp_unicode", "wasm:build:json",
               "wasm:build:full", "wasm:test", "wasm:graph"]

  # `crates:test` belongs here because the Envelope's only pin lives
  # there: the Envelope has one implementation, so the golden vectors in
  # `crates/kobako-transport` are what the wire's consistency guarantee
  # rests on for that layer. `crates:graph` holds what no test binary can:
  # the build graphs the published host crates promise. `ext:test` holds
  # what the ext does around the GVL, at points no test through the gem
  # can place.
  desc "Check the host against the Guest Binaries already built"
  task host: %i[compile test ext:test crates:test crates:graph]

  # What reads the source alone, so one host answers for every other.
  desc "Check the style and the types of the source, building nothing"
  task lint: %i[rubocop steep fmt]
end

desc "Check the format of every cargo workspace"
task :fmt do
  %w[ext/kobako crates wasm wasm/kobako-baker].each do |workspace|
    sh "cargo", "fmt", "--manifest-path", File.join(__dir__, workspace, "Cargo.toml"), "--all", "--", "--check"
  end
end

task default: %w[check:lint check:guest check:host]
