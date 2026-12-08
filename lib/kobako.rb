# frozen_string_literal: true

# Inside +lib/+, the code sits in tiers: a tier may use the tiers below it
# and never one above.
#
#   Orchestration   Sandbox, Runtime (+ ext), Context, Settlement, Subscribers
#         |
#   Catalog         setup-time registries + the per-invocation Handle table
#         |
#   Transport --+   call value objects + dispatch
#   Outcome ----+   guest-result attribution
#         |     |
#   Payload <---+   the [args, kwargs] shape a Call or Run carries
#         |     |
#   Codec <-----+   byte-level payload wire
#         |
#   Root            dependency-free value objects and error classes
#
# The Envelope has no tier here, because the native side frames and
# decodes it.
#
# These rules keep the tiers acyclic:
#
# [A type sits at the lowest tier that needs it]
#   Kobako::Handle sits at the root, for Codec.
# [A native piece sits at the tier of the constant it registers on]
#   Kobako::Filesystem and Kobako::Egress sit at the root, for the Catalog,
#   Kobako::Network for the Sandbox's options, and so do the name rules on
#   Kobako itself, for the Catalog and Transport; Kobako::Runtime sits with
#   the Sandbox that drives it.
# [Outcome may require <tt>transport/error.rb</tt>]
#   The gem contract fixes the class name.
# [<tt>Codec.track_handles</tt> wraps only the decode call]
#   Wrapping more leaks its flag into re-entry.
# [Kobako::OpenTelemetry stands beside the tiers]
#   It reads only root value objects and no tier reads it, so it is
#   autoloaded, and a host app without OpenTelemetry never loads it.
#
# Namespace follows dependency direction, not which tier reads a type most.
# Kobako::Transport::Error stays in Transport despite the lateral edge from
# Outcome, because its file depends only on the root <tt>errors.rb</tt>.

require_relative "kobako/version"

begin
  RUBY_VERSION =~ /(\d+\.\d+)/
  require "kobako/#{Regexp.last_match(1)}/kobako"
rescue LoadError
  require "kobako/kobako"
end

require_relative "kobako/filesystem"
require_relative "kobako/egress"
require_relative "kobako/network"
require_relative "kobako/errors"
require_relative "kobako/names"
require_relative "kobako/unresolved"
require_relative "kobako/extension"
require_relative "kobako/transport"
require_relative "kobako/catalog"
require_relative "kobako/runtime"
require_relative "kobako/fork"
require_relative "kobako/sandbox"

Kobako.autoload(:OpenTelemetry, "kobako/open_telemetry")
