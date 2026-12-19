# frozen_string_literal: true

# wasm Rust crate (kobako-wasm) support module
# ============================================
#
# Pure-Ruby helpers backing +tasks/wasm/+. Owns crate paths, the WASI
# targets a Guest Binary builds for, and the Guest Binary build's orchestrator. The
# .rake wrapper is the rake DSL surface that glues these helpers to
# +rake wasm:test+ / +rake wasm:build+.

# Guest Binary build helpers for the kobako-wasm crate. See
# +tasks/wasm/+ for the rake DSL and +KobakoWasm::GuestBuilder+ for
# the orchestrator class.
module KobakoWasm
  ROOT = File.expand_path("../..", __dir__)
  # `wasm/` is a cargo sub-workspace whose members share a single
  # `target/` directory at the workspace root. `kobako-wasm` is the
  # cdylib-bearing shell; its sibling `kobako-core` is a path
  # dependency with no separate artifact, and the mruby wrapper comes
  # from the published `beni` crate.
  WASM_WORKSPACE_DIR = File.join(ROOT, "wasm").freeze
  CRATE_DIR  = File.join(WASM_WORKSPACE_DIR, "kobako-wasm").freeze
  MANIFEST   = File.join(CRATE_DIR, "Cargo.toml").freeze

  # The Guest Binary build's target directory. Cargo derives the
  # workspace-shared target directory from the workspace root rather than
  # the cdylib member.
  CRATE_TARGET_DIR = File.join(WASM_WORKSPACE_DIR, "target").freeze

  DATA_DIR  = File.join(ROOT, "data").freeze
  DATA_WASM = File.join(DATA_DIR, "kobako.wasm").freeze

  # Regexp-capability Guest Binary variants. `+` separates the base
  # binary from an appended capability; the capability token itself uses
  # `-` (`regexp`, `regexp-unicode`). Built by `wasm:build:regexp` /
  # `wasm:build:regexp_unicode` and shipped as downloadable Release
  # assets — never bundled into the gem.
  DATA_WASM_REGEXP         = File.join(DATA_DIR, "kobako+regexp.wasm").freeze
  DATA_WASM_REGEXP_UNICODE = File.join(DATA_DIR, "kobako+regexp-unicode.wasm").freeze

  # JSON-capability Guest Binary variants. `json` carries kobako-json
  # alone; `full` composes ASCII regexp with json. Built by
  # `wasm:build:json` / `wasm:build:full` and shipped as downloadable
  # Release assets — never bundled into the gem.
  DATA_WASM_JSON = File.join(DATA_DIR, "kobako+json.wasm").freeze
  DATA_WASM_FULL = File.join(DATA_DIR, "kobako+full.wasm").freeze

  # Variant build matrix: rake task name => [cargo features, output path].
  # The single source of truth for the capability variant set — drives the
  # wasm:build:<variant> tasks and the wasm:clean artifact list.
  VARIANT_BUILDS = {
    "build:regexp" => [["regexp"], DATA_WASM_REGEXP],
    "build:regexp_unicode" => [["regexp-unicode"], DATA_WASM_REGEXP_UNICODE],
    "build:json" => [["json"], DATA_WASM_JSON],
    "build:full" => [["full"], DATA_WASM_FULL]
  }.freeze

  # The vendor base mirrors the `Beni::Tasks` default (`BENI_VENDOR_DIR`
  # or `vendor/` at the project root) so the Guest Binary build's exports
  # name the same tree beni populated.
  VENDOR_DIR     = (ENV["BENI_VENDOR_DIR"] || File.join(ROOT, "vendor")).freeze
  WASI_SDK_DIR   = (ENV["WASI_SDK_PATH"] || File.join(VENDOR_DIR, "wasi-sdk")).freeze

  # The import module every WASI preview1 function stands under.
  PREVIEW1_MODULE = "wasi_snapshot_preview1"

  # A WASI target a Guest Binary builds for: the Rust target, the mruby
  # CrossBuild of build_config/wasi.rb whose archive it links, the
  # directory its artifacts land in under their usual names, and the
  # preamble its binary opens with — a core module's, or a component's.
  GuestTarget = Data.define(:triple, :mruby_build, :data_dir, :preamble) do
    def libmruby_dir = File.join(VENDOR_DIR, "mruby", "build", mruby_build, "lib")

    def libmruby_path = File.join(libmruby_dir, "libmruby.a")

    # Where the artifact +data/<name>+ names for this target lands.
    def artifact(name) = File.join(data_dir, File.basename(name))

    # Why +wasm+ is no binary of this target, or nil when it is one: it
    # opens with this target's preamble, and a component names no preview1
    # import anywhere, the preview1 adapter's included.
    def mismatch(wasm)
      return "it does not open with the #{triple} preamble" unless wasm.start_with?(preamble)
      return "it still imports #{PREVIEW1_MODULE}" if component? && wasm.include?(PREVIEW1_MODULE)

      nil
    end

    def component? = preamble == COMPONENT_PREAMBLE
  end

  # The magic and version a core module opens with, and the magic, version,
  # and layer a component does.
  MODULE_PREAMBLE    = "\0asm\x01\0\0\0".b.freeze
  COMPONENT_PREAMBLE = "\0asm\x0d\0\x01\0".b.freeze

  # The shipped Guest Binary's target.
  WASIP1 = GuestTarget.new("wasm32-wasip1", "wasi", DATA_DIR, MODULE_PREAMBLE)
  # The WASI 0.2 component built beside it, never shipped, until the
  # host answers what it imports.
  WASIP2 = GuestTarget.new("wasm32-wasip2", "wasip2", File.join(DATA_DIR, "wasip2"), COMPONENT_PREAMBLE)

  # Every Guest Binary artifact, default plus variants on each target — the
  # set wasm:clean removes.
  GUEST_BINARIES = [WASIP1, WASIP2].flat_map do |target|
    [DATA_WASM, *VARIANT_BUILDS.values.map(&:last)].map { |wasm| target.artifact(wasm) }
  end.freeze

  # Environment for a host-target cargo run over the `wasm/` workspace:
  # `beni-sys` discovers the host archive through the vendor tree
  # `rake beni:build` staged (the `host` build of build_config/wasi.rb).
  HOST_CARGO_ENV = { "BENI_VENDOR_DIR" => VENDOR_DIR }.freeze

  # Asks cargo itself rather than a POSIX shell, which Windows lacks.
  def self.cargo_available?
    system("cargo", "--version", out: File::NULL, err: File::NULL)
  end

  # True when the `cargo llvm-cov` subcommand is installed. It is an
  # optional add-on (`cargo install cargo-llvm-cov`), not part of a base
  # toolchain, so the coverage tasks gate on it separately from cargo.
  def self.llvm_cov_available?
    system("cargo", "llvm-cov", "--version", out: File::NULL, err: File::NULL)
  end

  # Shared guard for the Guest Binary build tasks: abort with an install hint
  # when cargo is absent, so each task body stays a single build call.
  def self.ensure_cargo
    abort "cargo not on PATH; install the Rust toolchain to build the Guest Binary" unless cargo_available?
  end

  # Shared guard for the Rust coverage tasks: abort with a targeted
  # install hint when cargo or the llvm-cov add-on is missing, so each
  # coverage task body stays a single measurement call.
  def self.ensure_llvm_cov
    abort "cargo not on PATH; install the Rust toolchain to measure Rust coverage" unless cargo_available?
    return if llvm_cov_available?

    abort "cargo llvm-cov not installed; run `cargo install cargo-llvm-cov` to measure Rust coverage"
  end
end

require_relative "wasm/baker"
require_relative "wasm/guest_builder"
