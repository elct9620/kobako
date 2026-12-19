# frozen_string_literal: true

# mruby build configuration for the kobako Guest Binary.
# =====================================================
#
# Drives mruby's build system, the step before the Guest Binary build, to produce
# `vendor/mruby/build/wasi/lib/libmruby.a` for `wasm32-wasip1` and
# `vendor/mruby/build/wasip2/lib/libmruby.a` for `wasm32-wasip2`, each
# cross-compiled against the vendored wasi-sdk toolchain.
#
# This file encodes these customisations:
#
#   - the mrbgem allowlist: no I/O / network / sleep / random-seed gems leak
#     into the guest binary; only the core extension gems listed below.
#   - the pinned toolchain: CC / AR / LD from vendor/wasi-sdk/bin/* (no host
#     clang or libc).
#   - the setjmp/longjmp flags, applied to every translation unit AND to the
#     link step:
#         -mllvm -wasm-enable-sjlj
#         -lsetjmp
#         -mllvm -wasm-use-legacy-eh=false
#   - the `-D` flags in one place: integer width pinned to MRB_INT64 and
#     mrb_value layout pinned to MRB_NO_BOXING.
#   - the default VM dispatch mode (no MRB_USE_VM_SWITCH_DISPATCH).
#
# The pinned toolchain and the setjmp/longjmp flags are implemented by the
# `:wasi` toolchain file the beni gem stages into
# `vendor/mruby/tasks/toolchains/` during `beni:vendor:setup`; the
# CrossBuild block below activates it with `conf.toolchain :wasi` and keeps
# only the kobako-specific pieces: the mrbgem allowlist, the `-D` flags,
# and the default VM dispatch mode.
#
# This file is loaded by mruby's own rake when beni's Builder sets
# `MRUBY_CONFIG=$PWD/build_config/wasi.rb` (`rake beni:build`). The
# top-level `MRuby::CrossBuild.new("wasi") do |conf| ... end` block is the
# documented entry point of the mruby build DSL. CrossBuild (rather than
# Build) is used because mruby 4.0 requires a host-side mrbc to compile the
# mrblib; CrossBuild auto-creates a minimal host target for that purpose.

# Resolve vendor toolchain paths relative to this file. mruby's build system
# `instance_eval`s this file in the context of MRuby::RakeFile (which has no
# `__dir__`-equivalent helper), so we anchor on `__FILE__` explicitly.
# Config-time constants live in a dedicated namespace. The whole module is
# only defined on first load, so `load`-ing this file twice in the same
# process (e.g. across test runs) does not warn about constant redefinition.
unless defined?(KobakoBuildConfig)
  # Config-time constants and helpers shared across the mruby
  # build (this file) and the rake wrappers in `tasks/`. Wrapped in
  # `unless defined?` so re-loading this file (e.g. across test runs)
  # does not warn about constant redefinition.
  module KobakoBuildConfig
    CONFIG_DIR   = File.expand_path(__dir__)
    PROJECT_ROOT = File.expand_path("..", CONFIG_DIR)
    # +BENI_VENDOR_DIR+ is exported by beni's Builder for the mruby
    # subprocess; the fallback serves direct config loads (tests, IDE).
    VENDOR_DIR   = (ENV["BENI_VENDOR_DIR"] || File.join(PROJECT_ROOT, "vendor")).freeze
    WASI_SDK     = (ENV["WASI_SDK_PATH"] || File.join(VENDOR_DIR, "wasi-sdk")).freeze
    WASI_SYSROOT = File.join(WASI_SDK, "share", "wasi-sysroot").freeze

    # mruby `CrossBuild` names, each with the WASI target it compiles
    # for. A name sets the build subdirectory (`vendor/mruby/build/<name>/`):
    # the `target` declarations in the Rakefile's `Beni::Tasks` block and
    # the Guest Binary build's paths in `tasks/support/wasm.rb` MUST agree.
    # The preview2 archive builds beside the preview1 one, so both Guest
    # Binaries come from one source tree.
    MRUBY_CROSS_BUILDS = { "wasi" => "wasm32-wasip1", "wasip2" => "wasm32-wasip2" }.freeze

    # The kobako mrbgem allowlist, core gems only.
    # Strict allowlist: anything not enumerated here MUST NOT enter the
    # guest binary. I/O, network, sleep, random-seed gems are deliberately
    # excluded to shrink the attack surface. Bumping this list is a wire- /
    # security-review-bearing change.
    MRBGEM_ALLOWLIST = %w[
      mruby-compiler
      mruby-bigint
      mruby-array-ext
      mruby-enum-ext
      mruby-hash-ext
      mruby-numeric-ext
      mruby-object-ext
      mruby-proc-ext
      mruby-range-ext
      mruby-string-ext
      mruby-sprintf
      mruby-symbol-ext
      mruby-error
      mruby-exit
      mruby-metaprog
    ].freeze

    # The `-D` flags. MRB_INT64 gives the guest a 64-bit Integer,
    # which a 32-bit target holds only without boxing, hence MRB_NO_BOXING.
    GUEST_DEFINES = %w[MRB_NO_BOXING MRB_INT64].freeze
  end
end

# Explicit host build short-circuits mruby's auto-host-creation
# (vendor/mruby/lib/mruby/build.rb:573). +:gcc+ forces a bare +gcc+ so
# +Toolchain.guess+ cannot pick +:clang+ on macOS and resolve through
# PATH into wasi-sdk's clang.
#
# Besides the mrbc the cross build compiles its mrblib with, the host
# build archives a libmruby.a for one consumer: the guest crates' unit
# tests, which wasm32 cannot run and which link through beni on the
# host. It carries the guest's gem set and `-D` flags so those crates
# compile against the same mruby API and integer width as the Guest
# Binary.
MRuby::Build.new("host") do |conf|
  conf.toolchain :gcc
  conf.build_mrbc_exec
  KobakoBuildConfig::MRBGEM_ALLOWLIST.each { |gem_name| conf.gem core: gem_name }
  KobakoBuildConfig::GUEST_DEFINES.each do |flag|
    conf.cc.defines << flag
    conf.cxx.defines << flag
  end
end

# Windows builds no Guest Binary; it tests the one another host built.
(Gem.win_platform? ? {} : KobakoBuildConfig::MRUBY_CROSS_BUILDS).each do |name, target|
  MRuby::CrossBuild.new(name) do |conf|
    # The wasi-sdk tool paths, target/sysroot flags, sjlj three-flag set,
    # and GNU archive format — the toolchain file beni stages
    # into vendor/mruby/tasks/toolchains/ during beni:vendor:setup.
    conf.toolchain :wasi, target: target

    # The mrbgem allowlist — anything not enumerated is omitted by
    # construction. Bumping the list is a security-review-bearing change.
    KobakoBuildConfig::MRBGEM_ALLOWLIST.each { |gem_name| conf.gem core: gem_name }

    # The `-D` flags.
    KobakoBuildConfig::GUEST_DEFINES.each do |flag|
      conf.cc.defines << flag
      conf.cxx.defines << flag
    end

    # The default VM dispatch mode: we deliberately do NOT add `MRB_USE_VM_SWITCH_DISPATCH`.
    # mruby's default computed-goto path is rewritten by LLVM
    # IndirectBrExpandPass into a switch+br_table on the wasm32 backend —
    # the produced code is structurally equivalent to switch dispatch.
  end
end
