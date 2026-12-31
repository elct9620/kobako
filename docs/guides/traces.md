# Traces

A trace shows each step of a run and how long it took. Use it to find a slow service or a failed request.

kobako records every run unless you say otherwise.

## Send to OpenTelemetry

Add the `opentelemetry-sdk` gem, configure it as usual, and subscribe once as your app starts:

```ruby
OpenTelemetry::SDK.configure
Kobako.subscribe(Kobako::OpenTelemetry::Subscriber.new)
```

Each run then appears inside the span it was called from, such as your web request. The [opentelemetry example](../../examples/opentelemetry/) shows the result in Jaeger.

## Read a Trace

Without OpenTelemetry, read the events yourself:

```ruby
execution = sandbox.eval('KV::Store.get("a")')

execution.events.each do |event|
  puts "#{event.time} #{event.phase} #{event.name} #{event.payload}"
end
# 0.0001 entry service:call {target: "KV::Store", method: "get"}
# 0.0002 exit service:call {}
```

An `:entry` and an `:exit` with the same `id` make one span. `time` counts seconds from the start of the run, and `parent_id` says which span holds this one.

A failed span has `exception` in its exit's `payload`: the class and the message.

### Span Names

The first part of a name tells who did the work:

| Name | Is |
|---|---|
| `sandbox:invocation` | the whole run |
| `sandbox:instantiate`, `sandbox:guest` | starting the guest, then running the script |
| `service:call`, `service:yield` | your service, and the script's block it calls |
| `net:connect`, `net:name_lookup`, `net:http_request` | the network |
| `egress:*`, `mount:policy`, `filesystem:call` | your own rule or filesystem being asked |
| `guest:instrument` | a step the script marked |

### Short Callbacks

One file read may ask your filesystem many times. OpenTelemetry gets no span for each short one, but two attributes on the span around them:

| Attribute | Is |
|---|---|
| `kobako.filesystem.call.count` | how many times it was asked |
| `kobako.filesystem.call.total` | the seconds they took together |

This holds for `egress:*`, `mount:policy`, `filesystem:call`, and `service:yield`. One that failed, refused, was cut off, or took over 50 milliseconds keeps its span.

`events` always holds every one. With [content](#record-the-content) on, that is also where a short yield's arguments and result are.

### Refused Access

When the network rules refuse the script, it reads only a general error. The trace says why, in one event named `net:deny_access`:

```ruby
execution.events.select { |event| event.name == "net:deny_access" }.each { |event| p event.payload }
# {host: "db.example.com", port: 5432, protocol: "tcp", reason: "address"}
```

Its `phase` is `:instant`: it has no length and no exit. A refused name lookup has no `port` or `protocol`.

| `reason` | Means |
|---|---|
| `endpoint` | no endpoint names this host, port, and protocol |
| `rule` | no rule of the endpoint allows this request |
| `denied` | a `deny` rule matches this request |
| `address` | the name leads to an address the endpoint does not allow |
| `policy` | your `policy` block answered false |

A run keeps its first 128 of these and counts the rest in `dropped_events`. OpenTelemetry gets the same refusal on one span once, with `kobako.count`.

## Record Fewer Runs

On a busy server, record a share of the runs, from 0 to 1:

```ruby
Kobako.sample_rate = 0.1                   # every sandbox
Kobako::Sandbox.new(sample_rate: 1.0)      # this one alone
```

A run left out has `nil` for `events` and reaches no subscriber. Its [usage](limits.md#measure-a-run) is still measured.

### Long Runs

A run keeps the first 1,024 spans of each name. A script that repeats one step never pushes out the others:

```ruby
execution.dropped_events                   # 0 when nothing is missing
execution.events.select { |event| event.phase == :entry }.map(&:name).tally
# {"net:connect" => 1024, "service:call" => 1, ...}
```

A name with 1,024 spans is full, and its later ones may be missing. What ran inside a missing span shows under the one around it.

## Record the Content

A trace leaves out the script, the arguments, and the results, since they may hold private data. Turn them on where that is safe:

```ruby
Kobako.trace_content = true                # every sandbox
Kobako::Sandbox.new(trace_content: true)   # this one alone
```

Only the first 4,096 bytes of a script or an output are kept. Larger arguments or results are left out.

In `events`, arguments and results are MessagePack bytes. OpenTelemetry gets them as JSON, in `input.value` and `output.value`.

## Write a Subscriber

A subscriber is any object with `emit`. kobako calls it as each recorded run ends:

```ruby
class LogsRuns
  def emit(execution, error)
    Rails.logger.info("kobako: #{execution.usage.wall_time}s #{error&.class}")
  rescue => failure
    Rails.logger.warn("could not log a run: #{failure.message}")
  end
end

Kobako.subscribe(LogsRuns.new)                    # every sandbox
Kobako::Sandbox.new(subscribers: [LogsRuns.new])  # this one, in place of those
Kobako.unsubscribe(LogsRuns)                      # by its class
```

Rescue inside `emit`, as above. An error that leaves it is raised from `eval`, even when the script succeeded.

### Keep the Context

With `Sandbox#open`, `emit` runs on another `Thread`, where your request's own values are gone. Capture them as the run starts:

```ruby
class TagsRuns
  def capture_context = Current.request_id
  def emit(execution, error, context:) = Rails.logger.info("run for #{context}")
end
```

## Mark Script Steps

A script can mark its own work, and add what it learned:

```ruby
Kobako.instrument("parse", rows: rows.size) do |payload|
  payload[:parsed] = parse(rows).size
end
```

It answers what the block does. Numbers, text, `true`, `false`, and `nil` are kept, and anything else becomes its `inspect`.

The script cannot tell whether it is being recorded. Treat what it writes as untrusted text.

## Errors

Each of these says which part of a trace needs a fix:

| You see | When |
|---|---|
| `ArgumentError` | a rate is outside 0 to 1, or a subscriber has no `emit` |
| `TypeError` | a rate is no number, or `trace_content` is no `true` or `false` |
| your subscriber's error | it left `emit` after the script succeeded |
| the script's error, with yours as its `cause` | it left `emit` after the script failed |
| `ArgumentError` in the script | `instrument` has no block, or a key kobako uses, such as `exception` |
| `dropped_fields` in a payload | a value was too large, or used such a key inside the block |

## Rust SDK

The Rust SDK records the same spans, but has no subscribers. Read the events from the execution:

```rust
let mut options = Options::default();
options.sample_rate = 0.1;
let sandbox = Sandbox::new("kobako.wasm", options)?;

let execution = sandbox.eval("Kobako.instrument('parse') { 1 }")?;
for event in execution.events().unwrap_or_default() {
    println!("{:?} {}", event.phase, event.name);
}
```

`event.parent` is Ruby's `parent_id`, and `event.time` is a `Duration`. Rules and filesystems written in Rust leave no span of their own.
