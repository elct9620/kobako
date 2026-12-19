# frozen_string_literal: true

$LOAD_PATH.unshift File.expand_path("../lib", __dir__)

# A clean checkout has no native ext until `bundle exec rake compile`, so the
# pure-Ruby tree loads on its own and the tests that need the ext skip on
# `defined?(Kobako::Runtime)`.
begin
  require "kobako"
rescue LoadError => e
  warn "[test_helper] kobako native ext not loadable: #{e.message}"
  warn "[test_helper] tests requiring the ext will be skipped; run `bundle exec rake compile` to enable them"

  # `kobako/sandbox` requires the whole pure-Ruby tree but not the
  # ext-defined Kobako::Runtime, so it loads without the bundle and needs no
  # list kept in sync with lib/kobako.rb.
  require "kobako/version"
  require "kobako/sandbox"
end

# stringio is not part of the kobako load graph; tests that capture IO
# (test/e2e/sandbox/test_run_auto_wrap.rb) needs it
# explicitly. msgpack is
# intentionally not required here — kobako's codec already pulls it in, so
# the few tests using MessagePack directly get it through that graph.
require "stringio"

require "minitest/autorun"
require_relative "support/paths"
require_relative "support/guest_build"

# A run of the suite on another build drives it from a Sandbox built with no
# +wasm_path+ too, so one switch moves every Guest Binary the suite drives.
if defined?(Kobako::Runtime) && ENV.fetch("KOBAKO_TEST_GUEST", nil)
  Kobako::Runtime.singleton_class.prepend(Module.new do
    def default_path = TestPaths.data("kobako.wasm")
  end)
end
require_relative "support/guest_guard"
require_relative "support/runtime_options"
require_relative "support/cargo_oracle"
require_relative "support/wire_value_generator"
require_relative "support/dispatch_program_generator"
require_relative "support/owned_token"
require_relative "support/regexp_helper"
require_relative "support/json_helper"
require_relative "support/e2e_helper"
require_relative "support/mount_reads"
require_relative "support/writable_note"
require_relative "support/filesystem_stat"
require_relative "support/network_sandboxes"
require_relative "support/network_loopback"
require_relative "support/tls_loopback"
require_relative "support/network_pairs"
require_relative "support/https_headers"
require_relative "support/lookup_probe"
require_relative "support/callback_spans"
require_relative "support/exported_spans"
require_relative "support/udp_loopback"
require_relative "support/nonblock_outcome"
require_relative "support/handshake"
require_relative "support/held_tmpfs_root"
require_relative "support/child_process"
require_relative "support/forking_child"
require_relative "support/descriptor_child"
require_relative "support/guest_threads_child"
require_relative "support/scheduler_child"
require_relative "support/exhausted_child"
require_relative "support/collection_child"
require_relative "support/held_message_child"
require_relative "support/collector"
require_relative "support/codec_helpers"
require_relative "support/dispatcher_helpers"
require_relative "support/parity"
