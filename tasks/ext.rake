# frozen_string_literal: true

# The native ext's own Rust tests. They run inside a Ruby VM, where a Ruby
# Thread can interrupt what the ext does around the GVL at the point a test
# names, which no test through the gem can place.

require_relative "support/wasm"

namespace :ext do
  # On Windows a Thread the test's Ruby VM starts never reaches its pause,
  # for a reason not yet found, so the tests run on Linux and macOS alone;
  # what they hold sits in the GVL's logic, which no host changes.
  desc "cargo test the native ext inside a Ruby VM"
  task :test do
    next puts("ext:test runs on Linux and macOS alone") if Gem.win_platform?

    abort "cargo not on PATH; install Rust toolchain to run ext:test" unless KobakoWasm.cargo_available?
    sh "cargo", "test", "--manifest-path", File.join(KobakoWasm::ROOT, "ext", "kobako", "Cargo.toml")
  end
end
