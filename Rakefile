# frozen_string_literal: true

require "bundler/gem_tasks"

# The suite shares process-wide state no Thread can split, as a run's GVL
# turns, a fork, or the GC, so each process runs its share of the files one
# at a time, one process per available CPU. It finds the files itself, as
# naming every one would pass Windows' command-line limit, by a pattern
# holding none of the characters cmd.exe reads as its own, as `^`. A run
# that selected no file fails, as passing it would report a suite that
# checked nothing. The benchmark runs on macOS and Linux alone, so Windows
# leaves its tests out. Each process keeps the RUBYOPT `bundle exec` set, so
# the Gemfile's bundle still decides which gems it loads.
desc "Run the Ruby suite"
task test: "test:oracles" do
  command = ["parallel_test", "test", "--type", "test", "--suffix", '/test_\w+\.rb$']
  command += ["--exclude-pattern", "test/benchmark/"] if Gem.win_platform?
  rubyopt = [ENV.fetch("RUBYOPT", nil), "-w -Ilib -Itest -I."].compact.join(" ")
  selected = IO.popen({ "RUBYOPT" => rubyopt }, command, err: %i[child out]) do |output|
    output.each_line.filter_map do |line|
      print line
      line[/\A\d+ process(?:es)? for (\d+) tests?,/, 1]&.to_i
    end.sum
  end
  raise "parallel_test exited with #{Process.last_status.exitstatus}" unless Process.last_status.success?
  raise "parallel_test selected no test file" if selected.zero?
end

# Grouped subsets of the suite the main +test+ task already runs whole:
# the release tooling, runnable alone; a test needing a Guest Binary skips.
namespace :test do
  # The Rust oracles the suite drives, built once before its processes start:
  # a cargo build re-links a binary even when nothing changed, and one process
  # re-linking it fails another spawning it.
  task :oracles do
    require_relative "test/support/cargo_oracle"
    CargoOracle.build_all(File.join(__dir__, "crates", "kobako-parity"))
  end

  # The same suite on the WASI 0.2 components in place of the core modules,
  # every Guest Binary it drives moved at once; the gem itself still ships
  # the core modules.
  desc "Run the Ruby suite on the WASI 0.2 Guest Binaries (data/wasip2/)"
  task :wasip2 do
    ENV["KOBAKO_TEST_GUEST"] = "wasip2"
    Rake::Task[:test].invoke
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
# build_config/wasi.rb, producing vendor/mruby/build/wasi/lib/libmruby.a
# (+ its libmruby.flags.mak sidecar) for the Guest Binary, and the host
# archive the guest crates' host-target unit tests link against.
# Windows builds no Guest Binary, so it vendors no wasi-sdk and stages the
# host archive alone; CI hands it the Guest Binaries another host built.
# wasi-sdk 35 is the first whose WASI 0.2 libc ends a process with the
# status it was given, through `exit-with-code`; each platform's tarball
# has its own digest, published on the release.
WASI_SDK_SHA256 = {
  "arm64-linux" => "9f80f1cf1a9fcbcd205a9ac1f0a73b3e979b1f21a91838969429a4fd6401c76d",
  "arm64-macos" => "257b6c4cf1fa06006418c59e7c53a5ccf7d7020a8f18698ddef5550c17db3109",
  "x86_64-linux" => "92848e3c1e3ba924d88489232ab916af7e7ff143ae9dd5f0e437ee0ba4e88d72",
  "x86_64-macos" => "6499bc021cfe4d9130505ea54e3fa2334c994db8839051fb400eefbbe55f3b52"
}.freeze

Beni::Tasks.new do
  build_config "build_config/wasi.rb"

  unless Gem.win_platform?
    toolchain "wasi-sdk" do
      version "35.0"
      sha256 WASI_SDK_SHA256.fetch(Beni::Vendor::BUILD_PLATFORM)
    end
  end

  target :host
  unless Gem.win_platform?
    target :wasi do
      toolchain "wasi-sdk"
    end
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
  # omitting one leaves its tests to fail under CI. Each is built again as a
  # WASI 0.2 component, which no suite drives yet; its build checks what it
  # imports. Cargo recompiles only what changed, so an unchanged tree costs
  # a fingerprint check and a bake.
  desc "Build every Guest Binary and check the guest crates"
  task guest: ["wasm:build", "wasm:build:regexp", "wasm:build:regexp_unicode", "wasm:build:json",
               "wasm:build:full", "wasm:build:wasip2", "wasm:test", "wasm:graph"]

  # `crates:test` belongs here because the Envelope's only pin lives
  # there: the Envelope has one implementation, so the golden vectors in
  # `crates/kobako-transport` are what the wire's consistency guarantee
  # rests on for that layer. `crates:graph` holds what no test binary can:
  # the build graphs the published host crates promise. `ext:test` holds
  # what the ext does around the GVL, at points no test through the gem
  # can place.
  desc "Check the host against the Guest Binaries already built"
  task host: %i[compile test ext:test crates:test crates:graph rubocop steep]
end

task default: %w[check:guest check:host]
