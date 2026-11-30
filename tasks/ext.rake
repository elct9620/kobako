# frozen_string_literal: true

# The native ext's own Rust tests. They run inside a Ruby VM, where a Ruby
# Thread can interrupt what the ext does around the GVL at the point a test
# names, which no test through the gem can place.

require_relative "support/wasm"

namespace :ext do
  desc "cargo test the native ext inside a Ruby VM"
  task :test do
    abort "cargo not on PATH; install Rust toolchain to run ext:test" unless KobakoWasm.cargo_available?
    sh "cargo", "test", "--manifest-path", File.join(KobakoWasm::ROOT, "ext", "kobako", "Cargo.toml")
  end
end
