# frozen_string_literal: true

# The Guest Binary artifact tasks.
#
#   * `rake wasm:build` — cross-compiles the kobako-wasm shell crate against
#                         the vendored wasi-sdk + libmruby.a and writes the
#                         Guest Binary to `data/kobako.wasm`. Depends on
#                         `beni:build` (the mruby build: toolchain vendoring
#                         + libmruby.a) so the full pipeline runs end-to-end
#                         from a clean clone with a single command.
#   * `rake wasm:build:wasip2` — the default and every variant again, as
#                         WASI 0.2 components under `data/wasip2/`.
#   * `rake wasm:clean` — removes every Guest Binary variant and the wasm
#                         crate's `target/` cache directory.
#
# The default and every variant share one GuestBuilder, parameterised by
# cargo features, output path, and WASI target. The host test and
# coverage tasks live in tasks/wasm/check.rake; shared helpers (paths,
# cargo env) in tasks/support/wasm.rb.

require_relative "../support/wasm"

namespace :wasm do
  desc "Build Guest Binary (data/kobako.wasm) from kobako-wasm crate + libmruby.a"
  task build: ["beni:build"] do
    KobakoWasm.ensure_cargo
    KobakoWasm::GuestBuilder.new.build
  end

  # One build task per capability variant, table-driven so the bodies do
  # not repeat. The matrix (task name => [features, output]) lives in
  # KobakoWasm so the build tasks, clean list, and check gate share it.
  KobakoWasm::VARIANT_BUILDS.each do |name, (features, output)|
    desc "Build the #{name.delete_prefix("build:")} variant Guest Binary (#{File.basename(output)})"
    task name => ["beni:build"] do
      KobakoWasm.ensure_cargo
      KobakoWasm::GuestBuilder.new(features: features, output: output).build
    end
  end

  # The same Guest Binaries as WASI 0.2 components, under data/wasip2/.
  desc "Build the Guest Binary and every variant as WASI 0.2 components (data/wasip2/)"
  task "build:wasip2" => ["beni:build"] do
    KobakoWasm.ensure_cargo
    [[[], KobakoWasm::DATA_WASM], *KobakoWasm::VARIANT_BUILDS.values].each do |features, output|
      KobakoWasm::GuestBuilder.new(features: features, output: KobakoWasm::WASIP2.artifact(output),
                                   target: KobakoWasm::WASIP2).build
    end
  end

  desc "Remove every Guest Binary variant and the wasm crate target/ cache"
  task :clean do
    KobakoWasm::GUEST_BINARIES.each { |wasm| FileUtils.rm_f(wasm) }
    FileUtils.rm_rf(KobakoWasm::CRATE_TARGET_DIR)
    puts "[wasm:clean] removed the Guest Binary variants and #{KobakoWasm::CRATE_TARGET_DIR}"
  end
end
