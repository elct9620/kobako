# frozen_string_literal: true

require "fileutils"

module KobakoWasm
  # The Guest Binary build's orchestrator: cross-compiles +kobako-wasm+ for
  # one WASI target against that target's vendored +libmruby.a+ and bakes
  # the produced wasm into its artifact path. One instance per build run.
  #
  # The caller (+rake wasm:build+) is responsible for guarding
  # +KobakoWasm.cargo_available?+ before constructing the builder;
  # everything else — the mruby archive pre-condition, the cargo env bundle,
  # and the artefact copy — is encapsulated here.
  #
  # ## Linker choice: rust-lld (not wasi-sdk clang)
  #
  # We intentionally do NOT set CARGO_TARGET_WASM32_WASIP1_LINKER.
  # Cargo's default for wasm32-wasip1 is rust's built-in rust-lld which
  # links the cdylib with `--no-entry` (WASI reactor model) without the
  # `-shared` flag. wasi-sdk clang, by contrast, drives wasm-ld with
  # `-static -shared` which enforces PIC relocations on all input objects.
  # Neither libmruby.a nor the Rust standard library wasm32-wasip1 prebuilts
  # are compiled with -fPIC, causing wasm-ld to reject them. rust-lld's
  # `--no-entry` mode does not enforce PIC, so the link succeeds cleanly.
  # wasm32-wasip2 links through Rust's `wasm-component-ld`, which drives
  # the same rust-lld and lifts the module into a component.
  #
  # The target's CC / AR / WASI_SDK_PATH env vars remain
  # set for any future build.rs steps (e.g. bindgen C compilation) that need
  # the wasi-sdk toolchain; they do not affect the Rust+mruby link step.
  class GuestBuilder
    # +features+ lists cargo features to enable; +output+ is the wasm path
    # the built artefact is copied to; +target+ is the GuestTarget built
    # for. The defaults build the bundled +data/kobako.wasm+ with no extra
    # features.
    def initialize(features: [], output: DATA_WASM, target: WASIP1)
      @features = features
      @output = output
      @target = target
    end

    # Build the configured Guest Binary and bake it into +@output+. Cargo
    # decides what to recompile from what it tracks — the sources, features,
    # lockfiles, and the mruby archive's flags sidecar beni-sys declares —
    # so an unchanged tree costs only its fingerprint check and the bake.
    # Raises with a +beni:build+ hint when +libmruby.a+ is missing, and raises
    # again if cargo succeeds but the expected output file is absent.
    def build
      ensure_libmruby_present
      run_cargo_release_build
      bake_into_data_dir
    end

    private

    # The mruby archive's sentinel check. The Guest Binary cannot link
    # without +libmruby.a+, so we assert it explicitly with a message that points at the rake
    # task that produces it.
    def ensure_libmruby_present
      return if File.exist?(@target.libmruby_path)

      raise "[wasm:build] expected libmruby.a at #{@target.libmruby_path}; " \
            "run `rake beni:build` first"
    end

    def run_cargo_release_build
      args = ["cargo", "build", "--manifest-path", MANIFEST, "--release", "--target", @target.triple,
              "--target-dir", target_dir]
      args += ["--features", @features.join(",")] unless @features.empty?
      env  = cargo_build_env
      puts "[wasm:build] env=#{env.inspect}"
      puts "[wasm:build] ==> #{args.join(" ")}"
      raise "[wasm:build] cargo build failed" unless system(env, *args)
      raise "[wasm:build] cargo built but #{crate_output} is missing" unless File.exist?(crate_output)
    end

    # A cdylib's file name carries no hash of its features, so variants
    # sharing one target directory overwrite each other's and each rebuilds
    # every time; each feature set keeps a target directory of its own.
    def target_dir
      return CRATE_TARGET_DIR if @features.empty?

      File.join(CRATE_TARGET_DIR, "variants", @features.join("+"))
    end

    def crate_output
      File.join(target_dir, @target.triple, "release", "kobako_wasm.wasm")
    end

    # Bake the canonical boot state into the
    # linked module and place the result as the shipped artifact — the
    # bake output IS the Guest Binary; the raw cargo output never lands
    # in data/. A result that is no binary of the target aborts the build.
    def bake_into_data_dir
      FileUtils.mkdir_p(File.dirname(@output))
      Baker.new.bake(crate_output, @output)
      mismatch = @target.mismatch(File.binread(@output))
      raise "[wasm:build] #{@output} is no #{@target.triple} Guest Binary: #{mismatch}" if mismatch

      puts "[wasm:build] Guest Binary ready at #{@output} (#{File.size(@output)} bytes)"
    end

    # Build the env hash threaded into +cargo build+. +MRUBY_LIB_DIR+ wires
    # the libmruby.a search path inside the +beni-sys+ build script; the
    # +CC+ / +AR+ pair is kept honest for any future C compilation
    # (bindgen, cc-rs) without requiring another env-var pass.
    def cargo_build_env
      clang   = File.join(WASI_SDK_DIR, "bin", "clang")
      llvm_ar = File.join(WASI_SDK_DIR, "bin", "llvm-ar")

      target = @target.triple.tr("-", "_")
      {
        "CC_#{target}" => clang,
        "AR_#{target}" => llvm_ar,
        "WASI_SDK_PATH" => WASI_SDK_DIR,
        "MRUBY_LIB_DIR" => @target.libmruby_dir
      }
    end
  end
end
