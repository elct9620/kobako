# Gem interface

The names a host application writes against the Ruby gem. They are the calls it
makes, the values it reads, and the classes it rescues. Registered here is the
way in: that each name exists and takes the shape a caller writes. What happens
behind it is the behavior specification's to say.

The surface a caller reaches through `attr_reader`, `Forwardable`, or a
`Data.define` member is deliberately absent. None of those is a definition in
the syntax tree. So a contract naming one would answer undefined however
plainly the code works.

## Includes

- `lib/kobako/context.rb`
- `lib/kobako/egress.rb`
- `lib/kobako/errors.rb`
- `lib/kobako/event.rb`
- `lib/kobako/execution.rb`
- `lib/kobako/extension.rb`
- `lib/kobako/filesystem.rb`
- `lib/kobako/handle.rb`
- `lib/kobako/network.rb`
- `lib/kobako/open_telemetry/subscriber.rb`
- `lib/kobako/process_status.rb`
- `lib/kobako/runtime.rb`
- `lib/kobako/sandbox.rb`
- `lib/kobako/sandbox_options.rb`
- `lib/kobako/subscribers.rb`
- `lib/kobako/transport/error.rb`
- `lib/kobako/unresolved.rb`
- `lib/kobako/usage.rb`

## `Kobako::Sandbox`

One guest artifact, its Catalog, and the invocations run against it.

```ruby
module Kobako
  class Sandbox
  end
end
```

## `Kobako::Sandbox#initialize`

A Sandbox on a Guest Binary, the bundled one unless a path names another. A
sample rate, a list of subscribers, and a content setting replace the process
defaults for its runs. The other keywords give its options.

```ruby
module Kobako
  class Sandbox
    def initialize(wasm_path: nil, sample_rate: nil, subscribers: nil, trace_content: nil, **)
    end
  end
end
```

## `Kobako::Sandbox#bind`

Give a host object a name the guest can reach.

```ruby
module Kobako
  class Sandbox
    def bind(path, object = Unresolved)
    end
  end
end
```

## `Kobako::Sandbox#mount`

Mount a Filesystem at a guest path, its block refusing what the access allows.

```ruby
module Kobako
  class Sandbox
    def mount(at, filesystem, access: :read, &policy)
    end
  end
end
```

## `Kobako::Sandbox#egress`

Give the guest a named egress entry, a given block adding endpoints, header
rewrites, policies, and credentials to it.

```ruby
module Kobako
  class Sandbox
    def egress(name, entry = nil, &builder)
    end
  end
end
```

## `Kobako::Egress::Endpoint#initialize`

What the guest may reach: a host, a port, a protocol, and where the host's name
may lead. An HTTP endpoint also holds the rules it judges requests by. Unless
written otherwise it speaks HTTP to public addresses and allows every request.

```ruby
module Kobako
  module Egress
    class Endpoint
      def initialize(host:, port:, protocol: :http, addresses: [:public], rules: [])
      end
    end
  end
end
```

## `Kobako::Egress::Rules#allow`

Allow a method, or `:any`, on the paths a pattern matches.

```ruby
module Kobako
  module Egress
    class Rules
      def allow(method, path)
      end
    end
  end
end
```

## `Kobako::Egress::Rules#deny`

Deny a method, or `:any`, on the paths a pattern matches. A denial wins over
any allowance of any entry reaching the same host and port.

```ruby
module Kobako
  module Egress
    class Rules
      def deny(method, path)
      end
    end
  end
end
```

## `Kobako::Egress::HttpRule`

One rule an HTTP endpoint judges a request by. It holds whether it allows, its
method or `nil` for any, and its path pattern.

```ruby
module Kobako
  module Egress
    class HttpRule
      attr_reader :method, :path
    end
  end
end
```

## `Kobako::Egress::HttpRule#allow?`

Whether the rule allows what it matches, or denies it. An object a Host App
hands as a rule answers it too.

```ruby
module Kobako
  module Egress
    class HttpRule
      def allow?; end
    end
  end
end
```

## `Kobako::Egress::HttpRule#initialize`

A rule that allows or denies a method, or `:any`, on the paths a pattern
matches, for an endpoint's `rules:`. The method is held uppercase.

```ruby
module Kobako
  module Egress
    class HttpRule
      def initialize(allow:, method:, path:)
      end
    end
  end
end
```

## `Kobako::Egress::Request`

One HTTP request the guest sends, with its host, port, method, scheme, and path
with no query. Its query has no `?`, or is `nil`, and its headers are ordered
`[name, value]` pairs. Its body is a frozen binary String if the guest finished
it within 64 KiB before sending, else `nil`.

```ruby
module Kobako
  module Egress
    class Request
      attr_reader :host, :port, :method, :scheme, :path, :query, :headers, :body
    end
  end
end
```

## `Kobako::Egress::Builder#endpoint`

Let the guest reach a host on a port, as an endpoint takes them. A given block
adds the rules an HTTP endpoint allows and denies.

```ruby
module Kobako
  module Egress
    class Builder
      def endpoint(host, port:, protocol: :http, addresses: [:public])
      end
    end
  end
end
```

## `Kobako::Egress::Builder#policy`

Judge each decision a hook names with the block. A falsy answer or a raised
StandardError refuses. `:resolve` hands the block the name a lookup asks for,
`:connect` a Connection, and `:request` a Request.

```ruby
module Kobako
  module Egress
    class Builder
      def policy(hook, &block)
      end
    end
  end
end
```

## `Kobako::Egress::Connection`

One connection the guest asks for: the host it named, its port, and its
protocol. The host is never a real address a name resolved to.

```ruby
module Kobako
  module Egress
    class Connection
      attr_reader :host, :port, :protocol
    end
  end
end
```

## `Kobako::Network::Mock.new`

A network a test writes as a table, handed to Sandbox.new as `network:`.
`trusted_ca:` is a PEM string whose CA certificates HTTPS trusts in place of the
OS's store.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Network
    class Mock
      def self.new(interface_addrs: [], trusted_ca: nil)
      end
    end
  end
end
```

## `Kobako::Network::Mock#resolve`

What a lookup of a name answers from now on.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Network
    class Mock
      def resolve(name, to:)
      end
    end
  end
end
```

## `Kobako::Network::Mock#route`

Where a dial to one address over one protocol goes instead.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Network
    class Mock
      def route(address, port, to:, protocol: :tcp)
      end
    end
  end
end
```

## `Kobako::Network::Mock#refuse`

The host errno a dial to one address over one protocol fails with.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Network
    class Mock
      def refuse(address, port, errno, protocol: :tcp)
      end
    end
  end
end
```

## `Kobako::Network::Mock#pair`

The Host App's end of a connected pair, as a TCPSocket. The next TCP dial to
the address takes the other end.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Network
    class Mock
      def pair(address, port)
      end
    end
  end
end
```

## `Kobako::Network::Mock#hold`

Keep a name unanswered for as long as the block runs.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Network
    class Mock
      def hold(name)
      end
    end
  end
end
```

## `Kobako::Network::Mock#lookups`

Each name the guest's lookups asked, in order.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Network
    class Mock
      def lookups
      end
    end
  end
end
```

## `Kobako::Network::Mock#dialed_addresses`

Each address dialed, in order.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Network
    class Mock
      def dialed_addresses
      end
    end
  end
end
```

## `Kobako::Filesystem`

The kinds of Filesystem a Host App mounts for the guest's `File`. An object
answering `open` and `stat` mounts as one written in Ruby. The methods such an
object answers are typed in `sig/kobako/filesystem.rbs`.

```ruby
module Kobako
  module Filesystem
  end
end
```

## `Kobako::Filesystem::Tmpfs.new`

A Filesystem held in memory and shared by every invocation, seeded with files. A `nil` size or count lifts that bound.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Filesystem
    class Tmpfs
      def self.new(files = {}, size: 4 << 20, nr_inodes: size && (size.ceildiv(4096) + 1), **seeded)
      end
    end
  end
end
```

## `Kobako::Filesystem::Bind.new`

A Filesystem over a host directory, reaching nothing outside it. A path it
cannot open raises `ArgumentError`, and a host out of descriptors raises its
`Errno`.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Filesystem
    class Bind
      def self.new(path, exclusive: false)
      end
    end
  end
end
```

## `Kobako::Filesystem::Overlay.new`

A Filesystem stacking read-only lower Layers, topmost first, under an
optional upper Tmpfs into one view.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Filesystem
    class Overlay
      def self.new(lower:, upper: nil)
      end
    end
  end
end
```

## `Kobako::Sandbox#install`

Compose a guest idiom with its optional host backend.

```ruby
module Kobako
  class Sandbox
    def install(*extensions)
    end
  end
end
```

## `Kobako::Sandbox#preload`

Fix guest source or a compiled snippet into the Catalog before any invocation.

```ruby
module Kobako
  class Sandbox
    def preload(code: nil, name: nil, binary: nil)
    end
  end
end
```

## `Kobako::Sandbox#flag`

Set a Flag every invocation carries, critical unless marked advisory.

```ruby
module Kobako
  class Sandbox
    def flag(name, value = "", advisory: false)
    end
  end
end
```

## `Kobako::Sandbox#run`

Invoke an entrypoint already loaded in the guest.

```ruby
module Kobako
  class Sandbox
    def run(target, *args, **kwargs, &block)
    end
  end
end
```

## `Kobako::Sandbox#eval`

Invoke guest source supplied at the call.

```ruby
module Kobako
  class Sandbox
    def eval(code, &block)
    end
  end
end
```

## `Kobako::Sandbox#open`

Run the guest as a process from its arguments, as `Open3.popen3` runs a command.

```ruby
module Kobako
  class Sandbox
    def open(*argv, in: :pipe, out: :pipe, err: :pipe, &block)
    end
  end
end
```

## `Kobako::ProcessStatus`

How a process ended: its exit status, and the Execution of its run.

```ruby
module Kobako
  class ProcessStatus
    attr_reader :exitstatus, :execution
  end
end
```

## `Kobako::ProcessStatus#success?`

Whether the process ended with status 0.

```ruby
module Kobako
  class ProcessStatus
    def success?
    end
  end
end
```

## `Kobako::SandboxOptions`

The options a Sandbox was built with, each read by its keyword's name.

```ruby
module Kobako
  class SandboxOptions
  end
end
```

## `Kobako::Execution`

The frozen record one invocation leaves, returned on success and carried on a
failure. It holds the `Sandbox` method that ran it, its value, and its usage.

```ruby
module Kobako
  class Execution
    attr_reader :verb, :value, :usage
  end
end
```

## `Kobako::Usage`

What one invocation consumed: its wall time, its memory peak, its cpu time, and
its delays.

```ruby
module Kobako
  class Usage
    attr_reader :wall_time, :memory_peak, :cpu_time, :delays
  end
end
```

## `Kobako::Execution#events`

The events a sampled run recorded, or `nil` for a run left out of the sample.

```ruby
module Kobako
  class Execution
    def events
    end
  end
end
```

## `Kobako::Execution#dropped_events`

How many events a sampled run could not keep.

```ruby
module Kobako
  class Execution
    def dropped_events
    end
  end
end
```

## `Kobako::Execution#started_at`

The wall-clock time a sampled run's event times count from.

```ruby
module Kobako
  class Execution
    def started_at
    end
  end
end
```

## `Kobako::Event`

One point a run recorded: the entry or the exit of a span, or an instant.

```ruby
module Kobako
  class Event
  end
end
```

## `Kobako.subscribe`

Add a subscriber that every Sandbox without its own list hands its records to.
A subscriber answers `emit`, and any other object is refused. One that also
answers `capture_context` is asked for it as each run starts, in the caller's
frame. Its `emit` then receives that answer as `context:`.

```ruby
module Kobako
  def self.subscribe(subscriber)
  end
end
```

## `Kobako.unsubscribe`

Remove a subscriber that `Kobako.subscribe` added, or every one of a class, so no later run reaches it.

```ruby
module Kobako
  def self.unsubscribe(subscriber)
  end
end
```

## `Kobako::OpenTelemetry::Subscriber`

The subscriber kobako ships, which turns each record into OpenTelemetry spans.

```ruby
module Kobako
  module OpenTelemetry
    class Subscriber
    end
  end
end
```

## `Kobako::OpenTelemetry::Subscriber#initialize`

A subscriber on a tracer provider, the global one unless one is given. Its
sensitive query parameters are the keys whose values `url.full` keeps back. The
conventions' list stands unless a list is given.

```ruby
module Kobako
  module OpenTelemetry
    class Subscriber
      def initialize(tracer_provider: nil, sensitive_query_parameters: nil)
      end
    end
  end
end
```

## `Kobako::OpenTelemetry::Subscriber#emit`

Turn one run's record into spans. Its root stands under the context the run
started in, or the current one when none is given.

```ruby
module Kobako
  module OpenTelemetry
    class Subscriber
      def emit(execution, _error, context: nil)
      end
    end
  end
end
```

## `Kobako::OpenTelemetry::Subscriber#capture_context`

The OpenTelemetry context current where a run starts.

```ruby
module Kobako
  module OpenTelemetry
    class Subscriber
      def capture_context
      end
    end
  end
end
```

## `Kobako.sample_rate`

The share of runs a Sandbox without its own rate records.

```ruby
module Kobako
  def self.sample_rate
  end
end
```

## `Kobako.sample_rate=`

Set the share of runs a Sandbox without its own rate records.

```ruby
module Kobako
  def self.sample_rate=(rate)
  end
end
```

## `Kobako.trace_content`

Whether a Sandbox without its own setting keeps a recorded run's content.

```ruby
module Kobako
  def self.trace_content
  end
end
```

## `Kobako.trace_content=`

Set whether a Sandbox without its own setting keeps a recorded run's content.

```ruby
module Kobako
  def self.trace_content=(content)
  end
end
```

## `Kobako.max_guest_threads`

The most guest threads of the process that carry a run at once.

```ruby
module Kobako
  def self.max_guest_threads
  end
end
```

## `Kobako.max_guest_threads=`

Set the most guest threads of the process that carry a run at once.

```ruby
module Kobako
  def self.max_guest_threads=(count)
  end
end
```

## `Kobako::Sandbox#stat`

What this Sandbox's runs are doing now, read the way `GC.stat` is.

```ruby
module Kobako
  class Sandbox
    def stat(key = nil)
    end
  end
end
```

## `Kobako::Execution#failed?`

Whether the invocation that left this record failed.

```ruby
module Kobako
  class Execution
    def failed?
    end
  end
end
```

## `Kobako::Execution#stdout`

What the guest wrote to its first descriptor, or `nil` for one the Host App piped.

```ruby
module Kobako
  class Execution
    def stdout
    end
  end
end
```

## `Kobako::Execution#stderr`

What the guest wrote to its second descriptor, or `nil` for one the Host App piped.

```ruby
module Kobako
  class Execution
    def stderr
    end
  end
end
```

## `Kobako::Execution#stdout_truncated?`

Whether the first descriptor's capture reached its cap.

```ruby
module Kobako
  class Execution
    def stdout_truncated?
    end
  end
end
```

## `Kobako::Execution#stderr_truncated?`

Whether the second descriptor's capture reached its cap.

```ruby
module Kobako
  class Execution
    def stderr_truncated?
    end
  end
end
```

## `Kobako::Context`

The invocation an override block is handed, spent once the block returns.

```ruby
module Kobako
  class Context
  end
end
```

## `Kobako::Context#bind`

Give a declared path a different object for this one invocation.

```ruby
module Kobako
  class Context
    def bind(path, object)
    end
  end
end
```

## `Kobako::Context#mount`

Give a mounted path a different Filesystem for this one invocation.

```ruby
module Kobako
  class Context
    def mount(at, filesystem, access: :read, &policy)
    end
  end
end
```

## `Kobako::Context#egress`

Give a named egress entry a different entry for this one invocation.

```ruby
module Kobako
  class Context
    def egress(name, entry = nil, &builder)
    end
  end
end
```

## `Kobako::Handle`

The name a Host App matches a Handle by when one reaches it inside a failure.

```ruby
module Kobako
  class Handle
  end
end
```

## `Kobako::Unresolved`

The object a fillable path holds until a Host App fills it.

```ruby
module Kobako
  module Unresolved
  end
end
```

## `Kobako::Extension`

A guest idiom and its optional Backend, installed as one unit.

```ruby
module Kobako
  class Extension
  end
end
```

## `Kobako::Extension#initialize`

An Extension by its name and guest source, with no Backend and no other
Extension it depends on unless given.

```ruby
module Kobako
  class Extension
    def initialize(name:, source:, backend: nil, depends_on: [])
    end
  end
end
```

## `Kobako::Extension::Backend`

The host side of an Extension, declared by the keyword that names its kind.

```ruby
module Kobako
  class Extension
    class Backend
    end
  end
end
```

## `Kobako::Extension::Backend#initialize`

A Backend at a path, holding an object or a provider, or neither for one each
invocation fills.

```ruby
module Kobako
  class Extension
    class Backend
      def initialize(path:, object: nil, provider: nil)
      end
    end
  end
end
```

## `Kobako::Error`

The root a caller rescues to catch every failure a run or a setup meets. A mistake in a call raises the class CRuby's core methods raise for it instead.

```ruby
module Kobako
  class Error
  end
end
```

## `Kobako::TrapError`

An invocation the Wasm engine stopped, or one the host could not start.

```ruby
module Kobako
  class TrapError
  end
end
```

## `Kobako::TimeoutError`

A trap the invocation's deadline caused.

```ruby
module Kobako
  class TimeoutError
  end
end
```

## `Kobako::CpuTimeoutError`

A timeout the invocation's cpu time caused, apart from one its whole run did.

```ruby
module Kobako
  class CpuTimeoutError
  end
end
```

## `Kobako::MemoryLimitError`

A trap the invocation's memory budget caused.

```ruby
module Kobako
  class MemoryLimitError
  end
end
```

## `Kobako::SandboxError`

An invocation the guest's own code, the wire, or a Mount that stands nowhere failed.

```ruby
module Kobako
  class SandboxError
  end
end
```

## `Kobako::HandleExhaustedError`

An invocation that issued more Handles than its table holds.

```ruby
module Kobako
  class HandleExhaustedError
  end
end
```

## `Kobako::BytecodeError`

Preloaded bytecode that will not load.

```ruby
module Kobako
  class BytecodeError
  end
end
```

## `Kobako::UnsupportedFlagError`

A critical Flag the Guest Binary does not recognise.

```ruby
module Kobako
  class UnsupportedFlagError
  end
end
```

## `Kobako::ExitError`

A guest that ended its own process, with the status it gave.

```ruby
module Kobako
  class ExitError
    attr_reader :status
  end
end
```

## `Kobako::UndefinedEntrypointError`

A `#run` target the guest does not define.

```ruby
module Kobako
  class UndefinedEntrypointError
  end
end
```

## `Kobako::Transport::Error`

A wire violation, raised on either side under the same name.

```ruby
module Kobako
  module Transport
    class Error
    end
  end
end
```

## `Kobako::ServiceError`

An invocation a Service call failed.

```ruby
module Kobako
  class ServiceError
  end
end
```

## `Kobako::NoServiceError`

A dispatch that reached no Service method.

```ruby
module Kobako
  class NoServiceError
  end
end
```

## `Kobako::ServiceArgumentError`

Arguments a Service method refused.

```ruby
module Kobako
  class ServiceArgumentError
  end
end
```

## `Kobako::SetupError`

A Sandbox that could not be constructed.

```ruby
module Kobako
  class SetupError
  end
end
```

## `Kobako::GuestBinaryNotFoundError`

A Guest Binary not built yet at the configured path.

```ruby
module Kobako
  class GuestBinaryNotFoundError
  end
end
```

## `Kobako::BlockError`

A guest block that failed, raised at the Service's yield site.

```ruby
module Kobako
  class BlockError
  end
end
```

## `Kobako::YieldValueError`

A yield argument the wire cannot carry.

```ruby
module Kobako
  class YieldValueError
  end
end
```

## `Kobako::UnsupportedError`

A guest that does not serve a Service's yield, raised at that yield.

```ruby
module Kobako
  class UnsupportedError
  end
end
```

## `Kobako::Egress::Credential`

What sets secret headers on a request bound to its entry's own endpoints over
HTTPS. A subclass answers `call`, as `Replace` does; any object answering
`call` plays it too.

```ruby
module Kobako
  module Egress
    class Credential
    end
  end
end
```

## `Kobako::Egress::Credential#call`

The headers to set for a Request as a Hash, or `nil` to set none. A subclass
answers it; the class's own raises `NotImplementedError`.

```ruby
module Kobako
  module Egress
    class Credential
      def call(request)
      end
    end
  end
end
```

## `Kobako::Egress::Credential::Replace`

The credential replacing its placeholder in one header with the value its block
answers. Its placement is `:bearer`, `:basic`, or a header's name.

```ruby
module Kobako
  module Egress
    class Credential
      class Replace < Credential
      end
    end
  end
end
```

## `Kobako::Egress::Credential::Replace#initialize`

A credential of a placement and a placeholder, its block answering the value
for a Request.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Egress
    class Credential
      class Replace < Credential
        def initialize(placement, placeholder:, &source)
        end
      end
    end
  end
end
```

## `Kobako::Egress::Credential::Replace#call`

The headers to set for a Request as a Hash, or `nil` to set none. The block is
asked only when the placement's header carries the placeholder once.

| Attribute | Value |
| --- | --- |
| unverifiable | the native extension defines it through magnus, beyond the Ruby reading |

```ruby
module Kobako
  module Egress
    class Credential
      class Replace < Credential
        def call(request)
        end
      end
    end
  end
end
```

## `Kobako::Egress::Builder#credential`

Set a `Replace` credential's headers on requests bound to this entry's
endpoints over HTTPS. It replaces its placeholder with the block's value.

```ruby
module Kobako
  module Egress
    class Builder
      def credential(placement, placeholder:, &source)
      end
    end
  end
end
```

## `Kobako::Egress::Builder#headers`

Rewrite the headers of requests bound to this entry's endpoints with the
block. It is handed a Request. It answers a Hash of header names to a value,
or to `nil` to remove the header.

```ruby
module Kobako
  module Egress
    class Builder
      def headers(&rewrite)
      end
    end
  end
end
```
