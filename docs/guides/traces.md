# Traces

A sampled run records what it did as spans, and each subscriber is handed the
run once it ends. Every run is sampled unless a rate says otherwise.

```ruby
sandbox = Kobako::Sandbox.new(sample_rate: 1.0)
execution = sandbox.eval('Kobako.instrument("parse", rows: 3) { 1 + 1 }')
execution.events.map { |event| [event.phase, event.name] }
# => [[:entry, "sandbox:invocation"], [:entry, "sandbox:instantiate"], ...]
```

## Sampling

A rate from 0 to 1 decides the share of runs recorded. A run left out records
nothing, and its `events` is `nil`; its usage is still counted.

| Set it | For |
|---|---|
| `Kobako.sample_rate = 0.1` | every sandbox built without its own rate; 1.0 unless set |
| `Sandbox.new(sample_rate: 0.1)` | this sandbox alone |

## Content

A recorded run keeps its shape alone unless content is turned on. Content
holds whatever you handed the guest, so it stays off by default.

| Set it | For |
|---|---|
| `Kobako.trace_content = true` | every sandbox built without its own setting |
| `Sandbox.new(trace_content: true)` | this sandbox alone |

The root entry then carries the run's `source`, `arguments`, or `argv`, and
its exit the `result`, `stdout`, and `stderr`. Each `service:call` and
`service:yield` carries its `arguments` and `result`. Arguments and results
are binary Strings of MessagePack, as the wire carries them. Bytes past 4096
are left out and counted in `dropped_fields`. A process records only the
output it captured; output piped to you is yours to read.

## Events

`Execution#events` lists a run's `Kobako::Event`s, oldest first. An entry and
its exit share an `id`, so a pair is one span.

| Field | Holds |
|---|---|
| `name` | the span, as `"service:call"` |
| `phase` | `:entry` or `:exit` |
| `id`, `parent_id` | the span, and on an entry the span it opened in; `nil` for the root |
| `time` | `Float` seconds since the run started |
| `payload` | a frozen `Hash`; on an exit, how the span ended |

An exit's payload says how its work ended.

| Key | Means |
|---|---|
| `exception` | `[class, message]` of the failure |
| `forced` | `true`: the span closed before its call answered |
| `aborted` | on the root only: `"throw"` or `"fatal"`, for a `throw` or a killed `Thread` |
| `dropped_fields` | how many fields a guest span or its content left out |

## Span Names

A span's prefix names who did the work.

| Span | Covers |
|---|---|
| `sandbox:invocation` | the whole run, the root of its own trace |
| `sandbox:instantiate`, `sandbox:guest` | starting the guest, then the guest running |
| `service:call`, `service:yield` | a service answering one call, and the guest's block it yields to |
| `net:http_request`, `net:name_lookup`, `net:connect` | the network moving bytes for the guest |
| `egress:policy`, `egress:headers`, `egress:credential` | an egress entry's Ruby object being asked |
| `filesystem:call`, `mount:policy` | a mount's Ruby object being asked |
| `guest:instrument` | a block the guest marked |

## Subscribers

A subscriber is any object answering `emit(execution, error)`. It is called
once the run ends, with the error the run raises. That is in the caller's Ruby
frame, or on the process's own Thread for `Sandbox#open`. The error is `nil` when the
run raises none: after a success, and after a `throw` or a kill, which
`execution.failed?` tells apart.

```ruby
class LogsRuns
  def emit(execution, error)
    Rails.logger.info("kobako run: #{execution.usage.wall_time}s #{error&.class}")
  end
end

Kobako.subscribe(LogsRuns.new)                           # every sandbox without its own
Kobako::Sandbox.new(subscribers: [LogsRuns.new])         # this sandbox alone
Kobako.unsubscribe(LogsRuns)                             # every subscriber of a class
```

A subscriber raising a `StandardError` never stops the others. The first to
fail becomes the cause of the run's error, or is raised after a success. Each
later one is a warning.

### Run Context

A subscriber that also answers `capture_context` is asked for it as each run
starts, in the caller's frame. Its `emit` gets the answer back as `context:`,
wherever the run ends.

```ruby
class TagsRuns
  def capture_context = Current.request_id
  def emit(execution, error, context:) = Rails.logger.info("run for #{context}")
end
```

## OpenTelemetry

kobako ships a subscriber [turning each run into OpenTelemetry spans](../../examples/opentelemetry/). It needs
the `opentelemetry-api` gem.

```ruby
Kobako.subscribe(Kobako::OpenTelemetry::Subscriber.new)
```

The root span is a child of the span current where the run started. A run
inside a request thus joins that request's trace, a `Sandbox#open` included.
kobako's spans come from the tracer `kobako`, and the guest's from
`kobako.guest`.

A run recording content shows it under the names trace viewers such as
Langfuse read off any span.

| Content | Attribute |
|---|---|
| `source`, `arguments`, `argv` | `input.value`, as text or JSON |
| `result`, or a process's `stdout` | `output.value`, as JSON or text |
| `stdout`, `stderr` | `kobako.stdout`, `kobako.stderr` |

## Guest Spans

A script marks its own work with `Kobako.instrument`, as ActiveSupport's
`instrument` does. The payload is yielded to the block and sent with the exit.
What the block adds reaches the trace, unless it is a key kobako writes.

```ruby
Kobako.instrument("parse", rows: rows.size) do |payload|
  payload[:parsed] = parse(rows).size
end
```

| Payload value | Travels as |
|---|---|
| `nil`, `true`, `false`, `Integer`, `Float` | itself |
| `String`, `Symbol` | its text |
| anything else | its `inspect` |

The block is required. A key kobako writes on the span, as `exception`, or one
under `kobako.` raises `ArgumentError` when passed to `instrument`. Added by the block, it drops every
field of the exit, which counts them in `dropped_fields`. The guest never
learns whether its run is recorded.

## Rust SDK

The Rust SDK records the same spans, except the four a Ruby object answers. It
has no subscribers: a host app reads the events from the execution.

```rust
let mut options = Options::default();
options.sample_rate = 0.1;
let sandbox = Sandbox::new("kobako.wasm", options)?;
let execution = sandbox.eval("Kobako.instrument('parse') { 1 }")?;
for event in execution.events().unwrap_or_default() {
    println!("{:?} {}", event.phase, event.name);
}
```

| Ruby | Rust |
|---|---|
| `Sandbox.new(sample_rate:)` | `Options::sample_rate` |
| `execution.events` | `execution.events()`, an `Option<&[Event]>` |
| `Kobako::Event` | `kobako::Event`, made of `Phase`, `SpanId`, `Key`, and `Value` from `kobako::trace` |
| `event.parent_id` | `event.parent` |
| `time` in `Float` seconds | `time` as a `Duration` |
