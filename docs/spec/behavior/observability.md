# Observability

What a run records of itself, when it records, and how the trace reaches a subscriber.

### Sampling

A run is recorded whole or not at all. So each sampling scenario reads one whole Execution. A run left out carries no trace, which differs from a trace that holds nothing.

### Events

An event is one point: an entry, an exit, or an instant. An entry and its exit share an id, and a subscriber pairs them into a span. An instant has no length, so it stands under the span open around it.

Each run is the root of its own events, so a nested run starts a trace of its own. A span ends with the span around it, so one left open closes as forced.

### Calls and requests

A Service call and an HTTP request are spans the guest opens. A failure closes its span with an exception, as a failed run closes the root. An HTTP request spans until the guest lets go of its response, reading the body included. Waiting on the network is in the run's usage.

A name lookup spans one query, and a TCP connect its handshake, as Linux traces a socket leaving `SYN_SENT`. Each ends as it settles, before the guest reads what came back.

An access the egress rules refuse is an instant, `net:deny_access`, as Landlock's tracepoint fires once for each denial. Its `reason` is for the host app alone. The guest reads the same error whatever refused it.

A callback other than a Service is a span the frontend writes, as Linux traces a FUSE request. It is a Ruby Filesystem's method, a Mount's block, a network policy, or a credential's `call` or block. The run pauses for the whole of each, so the trace shows where a pause went. A credential's span never carries its value.

### Guest spans

A guest marks its own spans with `Kobako.instrument`, as ActiveSupport marks them. The guest is untrusted, so it never learns whether its run is recorded. Its spans share one name, so they never crowd out kobako's.

A guest can close only its own innermost span, at the frame that opened it. A guest cannot write a key the host writes on its span, nor one under the `kobako.` prefix. So it cannot pass for kobako. A span only the host opens needs no such guard, as its name tells it apart.

### Ending a run

A run can end four ways: it succeeds, it fails, the host app stops it, or a `throw` leaves it. Each way reaches the subscribers once the run is back in Ruby; a run that never started reaches none. So each scenario reads what the subscriber received and what the caller sees afterwards.

A `throw` carries no exception. So its trace says why the run ended, and the subscriber reads that from the events.

### Capacity

A trace has a fixed room for each span name, so a long run can fill one. A full room keeps its first events, since the start of a run explains the rest. It still keeps room to close every span it kept.

A guest repeating one act fills only the room of that act's span. Within one name, early spans still crowd out later ones, and the drop count says so.

Instants fill a room of their own, so a guest refused over and over never crowds out the spans.

### OpenTelemetry

kobako ships one subscriber, which turns a trace into OpenTelemetry spans. A failure becomes an error status, as OpenTelemetry marks one. A `throw` is the host app's own flow, so its span stays unset, as OpenTelemetry's `in_span` leaves it.

A name the semantic conventions hold at release candidate or stable is theirs, as an HTTP request's is. Any other keeps kobako's under the `kobako.` prefix. A span starts with what its entry carried, since a sampler reads only that.

A process's root span carries its exit status as a command's span does, and fails on one other than 0.

A guest span is the guest's own, so it keeps the guest's names under a tracer of its own.

Instants alike on one span become one event with their count. A span holds few events there, and a reader learns nothing from the same one again. The Execution's own trace still holds each.

A short callback, a yield included, becomes a count and a total on the span around it. Elastic APM compresses short spans alike the same way. A script causes one at each read or connect, so their spans would bury what it did. One that failed or was slow stays a span.

## Includes

- `test/e2e/observability/test_*.rb`
- `crates/kobako-runtime/src/trace.rs`
- `crates/kobako-runtime/src/net/http.rs`
- `crates/kobako-runtime/src/net/lookup.rs`
- `crates/kobako-runtime/src/net/tcp.rs`
- `crates/kobako-runtime/src/endpoint/instrument.rs`
- `wasm/kobako-core/src/proxy.rs`
- `crates/kobako-wasmtime/tests/integration/trace_points.rs`
- `crates/kobako/tests/integration/observability.rs`

## `OB-001` A sampled run opens and closes its invocation as the root

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | the Execution's events start with a `sandbox:invocation` entry without a parent and end with its exit |

## `OB-002` A sampled run records its instantiation and its guest under the root

| Attribute | Value |
| --- | --- |
| refines | `OB-001` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | a `sandbox:instantiate` entry and a `sandbox:guest` entry each name the root as their parent |

## `OB-003` The instantiation closes before the guest starts

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | the `sandbox:instantiate` exit comes before the `sandbox:guest` entry |

## `OB-004` A run left out of the sample carries no trace

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is zero |
| When | the host app evaluates a script |
| Then | the Execution's events, drop count, and start time are each `nil` |

## `OB-005` A sandbox's sample rate replaces the process default

| Attribute | Value |
| --- | --- |
| relates | `OB-004` |

| Step | Statement |
| --- | --- |
| Given | a process sample rate of zero, and a sandbox built with a sample rate of one |
| When | the host app evaluates a script |
| Then | the Execution carries events |

## `OB-006` A process sample rate outside zero to one is refused

| Step | Statement |
| --- | --- |
| Given | the process default sample rate |
| When | the host app sets it to a number above one |
| Then | an `ArgumentError` is raised and the default stays as it was |

## `OB-007` A sandbox sample rate outside zero to one is refused

| Step | Statement |
| --- | --- |
| Given | no Sandbox yet |
| When | the host app builds one with a negative sample rate |
| Then | an `ArgumentError` is raised |

## `OB-008` Each exit closes an entry recorded before it

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | every exit's id is the id of exactly one earlier entry |

## `OB-009` Event times count from the start and never go back

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | each event's time is at least zero and at least the time of the event before it |

## `OB-010` A run's events cannot be changed

| Step | Statement |
| --- | --- |
| Given | an Execution that carries events |
| When | the host app reads its events |
| Then | the list and each event are frozen |

## `OB-011` A trapped run closes the root with its trap

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one and whose timeout is short |
| When | the host app evaluates a script that loops forever |
| Then | the root's exit carries the timeout error's class and the reason the run ended as its exception |

## `OB-012` A guest failure closes the root with the guest's exception

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the host app evaluates a script that raises a `RuntimeError` |
| Then | the root's exit carries `RuntimeError` and its message as its exception |

## `OB-013` A subscriber receives each sampled run once it ends

| Step | Statement |
| --- | --- |
| Given | a subscriber on the process list, and a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | the subscriber's `emit` is called once, with the run's Execution and `nil` |

## `OB-014` A subscriber hears nothing of a run left out of the sample

| Step | Statement |
| --- | --- |
| Given | a subscriber on the process list, and a sandbox whose sample rate is zero |
| When | the host app evaluates a script |
| Then | the subscriber's `emit` is not called |

## `OB-015` A sandbox's subscribers replace the process list

| Step | Statement |
| --- | --- |
| Given | one subscriber on the process list, and a sandbox built with another |
| When | the host app evaluates a script |
| Then | only the Sandbox's subscriber is called |

## `OB-016` A failed run hands its error to the subscribers

| Step | Statement |
| --- | --- |
| Given | a subscriber, and a sandbox whose sample rate is one |
| When | the host app evaluates a script that raises |
| Then | the subscriber receives the `SandboxError` the caller rescues, with that error's Execution |

## `OB-017` A run that never started reaches no subscriber

| Step | Statement |
| --- | --- |
| Given | a subscriber, and a sandbox whose Extension backend raises as it is resolved |
| When | the host app evaluates a script |
| Then | the subscriber's `emit` is not called |

## `OB-018` A subscriber that raises leaves the others to run

| Step | Statement |
| --- | --- |
| Given | two subscribers, the first of which raises |
| When | the host app evaluates a script |
| Then | the second subscriber is called, and the first one's error reaches the caller afterwards |

## `OB-019` An exception the host app raises in a run reaches the subscribers

| Step | Statement |
| --- | --- |
| Given | a subscriber, and a Service that raises `Interrupt` |
| When | the guest calls the Service |
| Then | the subscriber receives the `Interrupt`, and the caller rescues that same `Interrupt` |

## `OB-020` A subscriber failing after a host app exception is that exception's cause

| Attribute | Value |
| --- | --- |
| refines | `OB-019` |

| Step | Statement |
| --- | --- |
| Given | a subscriber that raises, and a Service that raises `Interrupt` |
| When | the guest calls the Service |
| Then | the caller rescues the `Interrupt`, whose cause is the subscriber's error |

## `OB-021` A throw out of a run reaches its catch after the subscribers ran

| Step | Statement |
| --- | --- |
| Given | a subscriber, and a Service that throws to a `catch` around the run |
| When | the guest calls the Service |
| Then | the `catch` returns the thrown value, and the subscriber received `nil` with a root exit marked `aborted: "throw"` |

## `OB-022` A subscriber failing during a throw leaves a warning

| Attribute | Value |
| --- | --- |
| refines | `OB-021` |

| Step | Statement |
| --- | --- |
| Given | a subscriber that raises, and a Service that throws to a `catch` around the run |
| When | the guest calls the Service |
| Then | the `catch` returns the thrown value, and a warning carries the subscriber's error |

## `OB-023` A run inside a subscriber leaves the outer run's exception to the outer run

| Attribute | Value |
| --- | --- |
| relates | `OB-019` |

| Step | Statement |
| --- | --- |
| Given | a subscriber that evaluates a script on another Sandbox, and a Service that raises `Interrupt` |
| When | the guest calls the Service |
| Then | the subscriber's own run succeeds, and the caller rescues the `Interrupt` |

## `OB-024` A full trace keeps its first events and counts the rest

| Step | Statement |
| --- | --- |
| Given | a trace buffer with room for a few events |
| When | more events are written than it has room for |
| Then | it keeps the first ones, and its drop count is the number refused |

## `OB-025` An entry is kept only with room for its exit

| Attribute | Value |
| --- | --- |
| refines | `OB-024` |

| Step | Statement |
| --- | --- |
| Given | a trace buffer with room for one more event |
| When | an entry is written |
| Then | the entry is refused and counted as dropped |

## `OB-026` Finishing a trace closes each open event as forced

| Step | Statement |
| --- | --- |
| Given | a trace buffer holding an entry without its exit |
| When | the buffer is finished |
| Then | it holds an exit for that entry marked `forced: true` |

## `OB-027` An OpenTelemetry subscriber turns a sampled run into spans

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber on a tracer provider, and a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | the provider ends a `sandbox:invocation` span whose children are `sandbox:instantiate` and `sandbox:guest` |

## `OB-028` Each span keeps the times its run recorded

| Attribute | Value |
| --- | --- |
| refines | `OB-027` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | each span starts at the run's start time plus its entry's time, and ends at that plus its exit's time |

## `OB-029` The root span is a child of the caller's current span

| Attribute | Value |
| --- | --- |
| refines | `OB-027` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a span the host app made current |
| When | the host app evaluates a script inside that span |
| Then | the `sandbox:invocation` span names that span as its parent |

## `OB-030` The root span carries the run's usage and drop count

| Attribute | Value |
| --- | --- |
| refines | `OB-027` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | the root span carries `kobako.usage.wall_time` and `kobako.usage.cpu_time` in seconds, `kobako.usage.memory_peak` in bytes, and `kobako.dropped_events` |

## `OB-031` A failed run's root span carries an error status and an exception event

| Attribute | Value |
| --- | --- |
| relates | `OB-012` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox whose sample rate is one |
| When | the host app evaluates a script that raises a `RuntimeError` |
| Then | the root span's status is an error, and its `exception` event names `RuntimeError` and its message |

## `OB-032` A throw out of a run leaves the root span's status unset

| Attribute | Value |
| --- | --- |
| relates | `OB-021` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a Service that throws to a `catch` around the run |
| When | the guest calls the Service |
| Then | the root span's status is unset, and it carries `kobako.aborted` as `throw` |

## `OB-033` A subscriber built without a tracer provider takes the global one

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber built with no tracer provider, and a global tracer provider |
| When | the host app evaluates a script |
| Then | the global tracer provider ends the run's spans |

## `OB-034` Building an OpenTelemetry subscriber without its API gem is refused

| Step | Statement |
| --- | --- |
| Given | a process that cannot load the `opentelemetry-api` gem |
| When | the host app builds an OpenTelemetry subscriber |
| Then | a `LoadError` is raised that names the `opentelemetry-api` gem |

## `OB-035` A Service call is recorded under the guest

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service |
| When | the guest calls the Service |
| Then | a `service:call` entry names the `sandbox:guest` entry as its parent and carries the target and the method |

## `OB-036` A Service that raises closes its call with the exception

| Attribute | Value |
| --- | --- |
| refines | `OB-035` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service that raises a `KeyError` |
| When | the guest calls the Service and rescues the failure |
| Then | the `service:call` exit carries `KeyError` and its message as its exception |

## `OB-037` A block breaking out of a Service call closes the call as a success

| Attribute | Value |
| --- | --- |
| refines | `OB-035` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service that yields to a block |
| When | the guest's block breaks out of the call |
| Then | the `service:call` exit carries no exception |

## `OB-038` A Service yielding to a block records the yield under its call

| Attribute | Value |
| --- | --- |
| refines | `OB-035` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service that yields to a block |
| When | the guest calls the Service with a block |
| Then | a `service:yield` entry names the `service:call` entry as its parent |

## `OB-039` An HTTP request is recorded with its URL and its status

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |
| relates | `NW-037` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a network that answers an origin |
| When | the guest sends an HTTP request there and reads the response |
| Then | a `net:http_request` entry carries the method and the URL, and its exit carries the response status |

## `OB-040` A refused HTTP request closes at once with its failure

| Attribute | Value |
| --- | --- |
| refines | `OB-039` |
| relates | `NW-038` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a network that allows no origin |
| When | the guest sends an HTTP request and rescues the failure |
| Then | the `net:http_request` exit carries the failure as its exception |

## `OB-041` An HTTP request the guest never lets go closes as forced with the guest, keeping its status

| Attribute | Value |
| --- | --- |
| refines | `OB-039` |
| relates | `OB-043` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a network that answers an origin |
| When | the guest sends an HTTP request there and ends without letting go of the response |
| Then | the `net:http_request` exit carries the status it received and is marked `forced: true`, before the `sandbox:guest` exit |

## `OB-042` The root span carries each delay as its count and its total

| Attribute | Value |
| --- | --- |
| refines | `OB-030` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox whose sample rate is one |
| When | the host app evaluates a script |
| Then | the root span carries `kobako.usage.delays.<resource>.count` and `kobako.usage.delays.<resource>.total` for each resource the usage names |

## `OB-043` An exit closes each span still open inside it as forced

| Attribute | Value |
| --- | --- |
| relates | `OB-026`, `OB-021` |

| Step | Statement |
| --- | --- |
| Given | a trace buffer holding an entry, and a second entry inside it without its exit |
| When | the first entry's exit is written |
| Then | the buffer holds the second entry's exit marked `forced: true`, then the first entry's exit |

## `OB-044` A guest's instrument call opens a span under the guest with its label

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the guest calls `Kobako.instrument("parse", rows: 2)` with a block |
| Then | a `guest:instrument` entry under `sandbox:guest` carries `label: "parse"` |

## `OB-045` A guest span's exit carries the payload the block left

| Attribute | Value |
| --- | --- |
| refines | `OB-044` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the guest's instrument block sets `payload[:parsed] = 3` on a payload of `rows: 2` |
| Then | the `guest:instrument` exit carries `rows: 2` and `parsed: 3` |

## `OB-046` An instrument call answers its block's value in a run left out of the sample

| Attribute | Value |
| --- | --- |
| relates | `OB-004` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is zero |
| When | the guest returns `Kobako.instrument("x") { 42 }` |
| Then | the script answers 42 |

## `OB-047` A failing instrument block closes its span with the exception

| Attribute | Value |
| --- | --- |
| refines | `OB-044` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the guest rescues a `RuntimeError` raised inside an instrument block |
| Then | the `guest:instrument` exit carries the exception's class and message |

## `OB-048` A failing instrument block raises its exception again

| Attribute | Value |
| --- | --- |
| relates | `OB-047` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the guest rescues a `RuntimeError` raised inside an instrument block |
| Then | the rescue receives that same exception |

## `OB-049` An instrument payload naming a key kobako writes is refused

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the guest calls `Kobako.instrument` with a `label`, `exception`, `forced`, `dropped_fields`, or `kobako.` key |
| Then | the call raises `ArgumentError` before its block runs |

## `OB-050` A guest span's label keeps 64 bytes

| Attribute | Value |
| --- | --- |
| refines | `OB-044` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the guest calls `Kobako.instrument` with a label of 100 bytes |
| Then | the `guest:instrument` entry's label keeps its first 64 bytes |

## `OB-051` A guest span's exit keeps its fields up to 4096 bytes

| Attribute | Value |
| --- | --- |
| refines | `OB-045` |

| Step | Statement |
| --- | --- |
| Given | an open guest span |
| When | the guest closes it with two text fields of 3000 bytes each |
| Then | the exit keeps the first field and carries `dropped_fields: 1` for the second. The run drops no event, as the span stays whole |

## `OB-052` A guest's spans fill a room apart from kobako's

| Attribute | Value |
| --- | --- |
| refines | `OB-158` |

| Step | Statement |
| --- | --- |
| Given | a trace buffer whose guest room is full |
| When | a kobako entry is written |
| Then | the buffer keeps the kobako entry |

## `OB-053` A guest exit sent inside a Service's yield is refused

| Attribute | Value |
| --- | --- |
| relates | `OB-043` |

| Step | Statement |
| --- | --- |
| Given | a guest span open, then a Service call yielding to the guest |
| When | the guest sends that span's exit from inside the yield |
| Then | the Service's spans stay open, and the run counts one event dropped |

## `OB-054` A guest exit for a span other than its innermost is refused

| Step | Statement |
| --- | --- |
| Given | two guest spans open, one inside the other |
| When | the guest sends the outer span's exit |
| Then | both spans stay open, and the run counts one event dropped |

## `OB-055` A guest span still open when the run times out closes as forced

| Attribute | Value |
| --- | --- |
| relates | `OB-043` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a timeout |
| When | the guest loops inside an instrument block until the timeout |
| Then | the `guest:instrument` exit is marked `forced: true` |

## `OB-056` A guest on a host that serves no spans runs each block and asks once

| Step | Statement |
| --- | --- |
| Given | a host that answers a span request as unsupported |
| When | the guest calls `Kobako.instrument` twice |
| Then | both blocks run, and the guest sends one span request |

## `OB-057` An HTTP request inside an instrument block closes before the block's span

| Attribute | Value |
| --- | --- |
| relates | `OB-039` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a network that answers an origin |
| When | the guest keeps a response from a request it sent inside an instrument block |
| Then | the `net:http_request` exit comes before the `guest:instrument` exit |

## `OB-058` An OpenTelemetry subscriber names a guest span by its label

| Attribute | Value |
| --- | --- |
| refines | `OB-027` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox whose sample rate is one |
| When | the guest calls `Kobako.instrument("parse", rows: 2)` with a block |
| Then | a span named `parse` from the tracer `kobako.guest` carries the attribute `rows` |

## `OB-059` An instrument field that cannot be read is left out and counted

| Attribute | Value |
| --- | --- |
| refines | `OB-045` |
| relates | `OB-051` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the guest hands an instrument `ok: 1` and a key whose `to_s` raises, or its block adds them, then returns 42 |
| Then | the script answers 42, and the `guest:instrument` exit carries `ok: 1` and `dropped_fields: 1` |

## `OB-060` A guest's name lookup is recorded from the name to its addresses

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |
| relates | `NW-025` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a resolver that answers a name an endpoint names |
| When | the guest looks the name up |
| Then | a `net:name_lookup` entry carries the name, and its exit carries the real addresses the resolver answered |

## `OB-061` A name lookup that finds no address closes with its failure

| Attribute | Value |
| --- | --- |
| refines | `OB-060` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a resolver that answers no address for a name an endpoint names |
| When | the guest looks the name up and rescues the failure |
| Then | the `net:name_lookup` exit carries the failure as its exception |

## `OB-062` A guest's TCP connect is recorded from its address until it connects

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |
| relates | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and an endpoint whose peer takes the connect |
| When | the guest opens a TCPSocket there |
| Then | a `net:connect` entry carries the address the guest named. Its exit carries the real address it dialed and no exception |

## `OB-063` A TCP connect the peer refuses closes with its errno

| Attribute | Value |
| --- | --- |
| refines | `OB-062` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and an endpoint where nothing listens |
| When | the guest opens a TCPSocket there and rescues the failure |
| Then | the `net:connect` exit's exception names the class `Errno::ECONNREFUSED`, the errno the connect answered |

## `OB-064` A Ruby Filesystem's method is recorded from the call to its answer

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |
| relates | `RF-015` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, with a Ruby Filesystem mounted whose `open` raises `Errno::EPERM` |
| When | the guest opens a file there and rescues the failure |
| Then | a `filesystem:call` entry carries the method `open`, and its exit's exception names the class `Errno::EPERM` |

## `OB-065` A Mount's block is recorded with what it was asked and its answer

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, with a Mount whose block refuses every access |
| When | the guest reads a file there and rescues the failure |
| Then | a `mount:policy` entry carries the path and the access asked, and its exit carries `allowed: false` |

## `OB-066` A network policy is recorded with the hook it answered and its answer

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |
| relates | `NW-020` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, with a `policy(:connect)` block that refuses |
| When | the guest opens a TCPSocket the endpoints allow and rescues the failure |
| Then | an `egress:policy` entry carries the hook `connect`, and its exit carries `allowed: false` |

## `OB-067` A credential's outcome is recorded without the value

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |
| relates | `NW-226` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, with a bearer credential |
| When | the guest sends a bound HTTPS request carrying the placeholder, and the block answers a value, answers `nil`, or raises |
| Then | an `egress:credential` exit carries `result` as `injected`, `none`, or `failed`, and no event carries the value |

## `OB-068` A guest span's exit keeps no more fields than its room holds

| Attribute | Value |
| --- | --- |
| refines | `OB-051` |

| Step | Statement |
| --- | --- |
| Given | an open guest span |
| When | the guest closes it with 10000 fields, each an empty key without a value |
| Then | the exit keeps only as many as 4096 bytes hold. Each field takes room of its own, so a guest cannot fill the trace with empty ones |

## `OB-069` A guest exit naming a key kobako writes closes its span without its fields

| Attribute | Value |
| --- | --- |
| refines | `OB-049` |

| Step | Statement |
| --- | --- |
| Given | an open guest span |
| When | the guest closes it with a `label`, `exception`, `forced`, `dropped_fields`, or `kobako.` key among its fields |
| Then | the span closes with none of its fields, counting each in `dropped_fields`. A later span thus never opens inside one its guest already left |

## `OB-070` A Service called while a response is held is recorded beside the request

| Attribute | Value |
| --- | --- |
| refines | `OB-039` |
| relates | `OB-008`, `OB-043` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a network that answers an origin |
| When | the guest calls a Service while it still holds a response |
| Then | the `service:call` entry names the `sandbox:guest` entry as its parent, and its exit is not forced. The request's exit thus closes nothing that never ran inside it |

## `OB-071` An OpenTelemetry span starts with what its entry carried

| Attribute | Value |
| --- | --- |
| refines | `OB-027` |
| relates | `OB-009` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber on a tracer provider whose sampler keeps what each span started with |
| When | a sampled run that called a Service is handed to it |
| Then | the `Host::Audit/call` span started with `rpc.system.name` `kobako` and `rpc.method` `Host::Audit/call` |

## `OB-072` An HTTP request becomes a client span named by its method

| Attribute | Value |
| --- | --- |
| refines | `OB-027` |
| relates | `OB-039` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sampled run whose guest sent a GET that was answered 201 |
| When | the run is handed to it |
| Then | a client span named `GET` carries the method, the server's address and port, the full URL, and the status. Its status stays unset |

## `OB-073` A response from 400 up marks its span as an error by its status

| Attribute | Value |
| --- | --- |
| refines | `OB-072` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sampled run whose guest sent a GET that was answered 404 |
| When | the run is handed to it |
| Then | the span ends with an error status without a description and `error.type` `404`. It carries no exception event |

## `OB-074` A failed span carries its exception's class as its error type

| Attribute | Value |
| --- | --- |
| refines | `OB-031` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sampled run whose script raised `RuntimeError` |
| When | the run is handed to it |
| Then | the root span carries `error.type` `RuntimeError` |

## `OB-075` A signature in a request's query stays out of its span

| Attribute | Value |
| --- | --- |
| refines | `OB-072` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sampled run whose guest sent a GET with `sig=secret` in its query |
| When | the run is handed to it |
| Then | the span's `url.full` reads `sig=REDACTED`, and the rest as the guest named it |

## `OB-076` A TCP connect's span carries its real peer's address and port

| Attribute | Value |
| --- | --- |
| refines | `OB-027` |
| relates | `OB-062` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sampled run whose guest connected a TCPSocket |
| When | the run is handed to it |
| Then | the `net:connect` span carries the real address it dialed as `network.peer.address` and `network.peer.port`. The address the guest named is `kobako.address` |

## `OB-077` A subscriber failing after a failed run is that run's error's cause

| Attribute | Value |
| --- | --- |
| refines | `OB-016` |
| relates | `OB-020` |

| Step | Statement |
| --- | --- |
| Given | a subscriber that raises, and a script that raises |
| When | the host app evaluates the script |
| Then | the caller rescues the run's `SandboxError`, whose cause is the subscriber's error. An error already caused by the run's keeps the run's error as it was |

## `OB-078` A subscriber raising an `Interrupt` ends the run at once

| Attribute | Value |
| --- | --- |
| relates | `OB-018` |

| Step | Statement |
| --- | --- |
| Given | two subscribers, the first of which raises `Interrupt` |
| When | the host app evaluates a script |
| Then | the caller rescues the `Interrupt`, and the second subscriber is not called |

## `OB-079` An object answering no `emit` is refused as a subscriber

| Attribute | Value |
| --- | --- |
| relates | `OB-013`, `OB-015` |

| Step | Statement |
| --- | --- |
| Given | an object that answers no `emit` |
| When | the host app hands it to `Kobako.subscribe`, or to a sandbox as one of its subscribers |
| Then | each raises `ArgumentError` |

## `OB-080` A TCP connect the guest gives up closes its span as it gives up

| Attribute | Value |
| --- | --- |
| refines | `OB-062` |
| relates | `RT-377` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a guest TCP connect still under way |
| When | the guest shuts the socket down, or closes it |
| Then | the `net:connect` span closes then: with `Errno::ECONNRESET` as its exception for the shutdown, as forced for the close |

## `OB-081` A name lookup the guest gives up closes its span as forced as it gives up

| Attribute | Value |
| --- | --- |
| refines | `OB-060` |
| relates | `NW-085` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a guest name lookup its resolver has not answered |
| When | the guest drops the lookup |
| Then | the `net:name_lookup` span closes then as forced |

## `OB-082` The known HTTP methods a host app lists replace the conventions' list

| Attribute | Value |
| --- | --- |
| refines | `OB-072` |

| Step | Statement |
| --- | --- |
| Given | `OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS` set to `POST`, and a sampled run whose guest sent a GET |
| When | the run is handed to an OpenTelemetry subscriber |
| Then | the span is named `HTTP`. It carries `http.request.method` `_OTHER` and `http.request.method_original` `GET` |

## `OB-083` A subscriber the host app removes hears no later run

| Attribute | Value |
| --- | --- |
| refines | `OB-013` |

| Step | Statement |
| --- | --- |
| Given | a subscriber that `Kobako.subscribe` added, and a sandbox whose sample rate is one |
| When | the host app hands it to `Kobako.unsubscribe`, then evaluates a script |
| Then | `Kobako.unsubscribe` returns the subscriber, and its `emit` is not called. Handed one no longer added, it returns `nil` |

## `OB-084` A subscriber failing after another has failed is warned of

| Attribute | Value |
| --- | --- |
| refines | `OB-018` |

| Step | Statement |
| --- | --- |
| Given | three subscribers, the first two of which raise |
| When | the host app evaluates a script |
| Then | the first one's error reaches the caller, and a warning names the second one's error |

## `OB-085` A Service that ends the run closes its call with what ended it

| Attribute | Value |
| --- | --- |
| refines | `OB-036` |
| relates | `OB-019` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service that raises `Interrupt` |
| When | the guest calls the Service |
| Then | the `service:call` exit carries `Interrupt` as its exception, as the run's root does. A Service that throws closes it as forced |

## `OB-086` A request the run cuts off carries its status without failing

| Attribute | Value |
| --- | --- |
| refines | `OB-072` |
| relates | `OB-041` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a run whose timeout passed while its guest read a body answered 200 |
| When | the run is handed to it |
| Then | the span carries the status and `kobako.forced`. Its status stays unset, with no `error.type` |

## `OB-087` A guest block that raises closes its yield with the exception

| Attribute | Value |
| --- | --- |
| refines | `OB-038` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service that yields to a block |
| When | the guest's block raises `ArgumentError`, and the guest rescues the call's failure |
| Then | the `service:yield` exit carries `ArgumentError` and its message as its exception |

## `OB-088` A guest block the run ends closes its yield as forced

| Attribute | Value |
| --- | --- |
| refines | `OB-038` |
| relates | `OB-055` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, a timeout, and a Service that yields to a block |
| When | the guest's block loops until the timeout |
| Then | the `service:yield` exit is marked `forced: true` |

## `OB-089` A Service a guest block calls that ends the run closes the yielding call with what ended it

| Attribute | Value |
| --- | --- |
| refines | `OB-085` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, a Service that yields to a block, and a Service that raises `Interrupt` |
| When | the guest's block calls the raising Service |
| Then | the yielding Service's `service:call` exit carries `Interrupt` as its exception, as the run's root does |

## `OB-090` An OpenTelemetry subscriber marks a guest span that left fields out

| Attribute | Value |
| --- | --- |
| refines | `OB-058` |
| relates | `OB-051` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox whose sample rate is one |
| When | the guest calls `Kobako.instrument` with two text fields of 3000 bytes each |
| Then | the span carries the first field and `kobako.dropped_fields` of 1. OTLP counts a span's dropped attributes on the span, and the SDK gives no way to set that count |

## `OB-091` A subscriber class the host app removes takes every subscriber of it

| Attribute | Value |
| --- | --- |
| refines | `OB-083` |

| Step | Statement |
| --- | --- |
| Given | two subscribers of one class that a dependency added with `Kobako.subscribe`, and a sandbox whose sample rate is one |
| When | the host app hands that class to `Kobako.unsubscribe`, then evaluates a script |
| Then | `Kobako.unsubscribe` returns the class, and neither subscriber's `emit` is called. Rails's reporters take a subscriber or its class too. A host app rarely holds one a dependency added |

## `OB-092` A guest block a trap ends closes the yielding call with what ended it

| Attribute | Value |
| --- | --- |
| refines | `OB-085` |
| relates | `OB-088`, `T-391` |

| Step | Statement |
| --- | --- |
| Given | a sampled Sandbox with a timeout, and a Service that yields to a block and lets its failure escape |
| When | the guest's block loops until the timeout |
| Then | the yielding Service's `service:call` exit carries the exception the run's root carries. A gRPC client span records the deadline its call ran out on the same way |

## `OB-093` A yield the guest does not serve closes its yield with the failure

| Attribute | Value |
| --- | --- |
| refines | `OB-038` |
| relates | `T-278` |

| Step | Statement |
| --- | --- |
| Given | a sampled Sandbox whose Guest Binary supports no block, and a Service that yields to a block |
| When | the Service yields |
| Then | the `service:yield` exit carries `YieldError` with `Unsupported` as its exception |

## `OB-094` A Service that rescues its block's trap closes its call as it returned

| Attribute | Value |
| --- | --- |
| refines | `OB-085` |
| relates | `OB-092`, `T-391` |

| Step | Statement |
| --- | --- |
| Given | a sampled Sandbox with a timeout, and a Service that rescues its yield's failure and returns |
| When | the guest's block loops until the timeout |
| Then | the `service:call` exit carries no exception, as the Service ended without one. The run's root still carries the timeout |

## `OB-095` A Service that rescues its block's trap and fails on its own closes its call with its own failure

| Attribute | Value |
| --- | --- |
| refines | `OB-036` |
| relates | `OB-092`, `OB-094` |

| Step | Statement |
| --- | --- |
| Given | a sampled Sandbox with a timeout, and a Service that rescues its yield's failure, then raises its own |
| When | the guest's block loops until the timeout |
| Then | the `service:call` exit carries the Service's own failure, not the timeout. The run's root still carries the timeout |

## `OB-096` An invocation the Guest Binary does not serve closes the root with the error it raises

| Attribute | Value |
| --- | --- |
| refines | `OB-012` |

| Step | Statement |
| --- | --- |
| Given | a sampled Sandbox whose Guest Binary does not serve `eval` |
| When | the host app evaluates a script |
| Then | the root's exit carries `Kobako::SandboxError` and the message of the error the evaluation raises, which names `#eval` |

## `OB-097` A failure message UTF-8 cannot spell keeps its text in the trace

| Attribute | Value |
| --- | --- |
| refines | `OB-036` |

| Step | Statement |
| --- | --- |
| Given | a sampled Sandbox, and a Service that raises with a binary message holding a byte UTF-8 cannot spell |
| When | the guest calls the Service and rescues the failure |
| Then | the `service:call` exit carries the message in UTF-8, the byte replaced and the rest kept |

## `OB-098` A guest span's exception takes its room from its exit's 4096 bytes

| Attribute | Value |
| --- | --- |
| refines | `OB-051` |
| relates | `OB-047` |

| Step | Statement |
| --- | --- |
| Given | an open guest span |
| When | the guest closes it with an exception whose message is 3000 bytes, and a text field of 3000 bytes |
| Then | the exit carries the exception whole and `dropped_fields: 1`, as the exception takes its room first. A longer message keeps only what the room holds |

## `OB-099` A Ruby Filesystem's failure with no errno records the host app's exception

| Attribute | Value |
| --- | --- |
| refines | `OB-064` |
| relates | `OB-097` |

| Step | Statement |
| --- | --- |
| Given | a sampled Sandbox, with a Ruby Filesystem mounted whose `open` raises `RuntimeError` |
| When | the guest opens a file there and rescues the failure |
| Then | the guest rescues `Errno::EIO`, and the `filesystem:call` exit names `Errno::EIO` with the `RuntimeError`'s class and message |

## `OB-100` A policy that raises closes its span with what it raised

| Attribute | Value |
| --- | --- |
| refines | `OB-065` |
| relates | `OB-066` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, with a Mount's block or a `policy(:connect)` block that raises `RuntimeError` |
| When | the guest reaches it and rescues the failure |
| Then | the guest's call is refused, and the policy's exit carries `allowed: false` and the `RuntimeError`'s class and message |

## `OB-101` An instrument label or field UTF-8 cannot spell keeps its text

| Attribute | Value |
| --- | --- |
| refines | `OB-045` |
| relates | `OB-097` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the guest instruments a label, its block adding a key and String value, each with a byte UTF-8 cannot spell |
| Then | the block runs, and the `guest:instrument` span carries that label and field in UTF-8, each such byte replaced |

## `OB-102` A callback other than a Service that ends the run closes its span with what ended it

| Attribute | Value |
| --- | --- |
| refines | `OB-085` |
| relates | `OB-099`, `OB-100`, `OB-103` |

| Step | Statement |
| --- | --- |
| Given | a sampled Sandbox, and a Ruby Filesystem, Mount block, network policy, or credential that raises `Interrupt` or throws |
| When | the guest reaches it |
| Then | its span's exit carries `Interrupt` as its exception, as the run's root does. One that throws closes as forced |

## `OB-103` A credential that raises closes its span with what it raised

| Attribute | Value |
| --- | --- |
| refines | `OB-067` |
| relates | `OB-100` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, with a bearer credential whose block raises `RuntimeError` |
| When | the guest sends a bound HTTPS request and rescues the failure |
| Then | the request is refused, and the `egress:credential` exit carries the `RuntimeError`'s class and message |

## `OB-104` An OpenTelemetry subscriber leaves out a guest field with an empty key or no value

| Attribute | Value |
| --- | --- |
| refines | `OB-090` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox whose sample rate is one |
| When | the guest calls `Kobako.instrument` with a field under an empty key, a `nil` field, and the field `rows` |
| Then | the span carries `rows` and `kobako.dropped_fields` of 2. OpenTelemetry allows no empty key, and its Ruby SDK no `nil` value |

## `OB-105` A guest failure closes the `sandbox:guest` span with the guest's exception

| Attribute | Value |
| --- | --- |
| relates | `OB-012`, `OB-031` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | the host app evaluates a script that raises a `RuntimeError` |
| Then | the `sandbox:guest` exit carries `RuntimeError` and its message as its exception, as the root's does |

## `OB-106` A trap closes the `sandbox:guest` span as forced

| Attribute | Value |
| --- | --- |
| relates | `OB-011` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one and whose timeout is short |
| When | the host app evaluates a script that loops forever |
| Then | the `sandbox:guest` exit is marked `forced: true`, since the trap ended the run around it |

## `OB-107` A host app ending the run closes the `sandbox:guest` span as forced

| Attribute | Value |
| --- | --- |
| relates | `OB-085`, `OB-106` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service that raises `Interrupt` |
| When | the guest calls that Service |
| Then | the root and the `service:call` exits carry `Interrupt`. The `sandbox:guest` exit is marked `forced: true`, since the exception never ran through the guest |

## `OB-108` A failure WASI renames for the guest records the errno answered

| Attribute | Value |
| --- | --- |
| refines | `OB-064` |
| relates | `OB-099`, `RF-016` |

| Step | Statement |
| --- | --- |
| Given | a sampled Sandbox, with a Ruby Filesystem mounted whose `open` raises `Errno::EHOSTDOWN`, which WASI has no code for |
| When | the guest opens a file there and rescues the failure |
| Then | the guest rescues `Errno::EIO`, and the `filesystem:call` exit names `Errno::EHOSTDOWN`, the errno the call answered |

## `OB-109` A kill of the `Thread` running a run reaches the subscribers

| Attribute | Value |
| --- | --- |
| relates | `OB-021`, `S-242` |

| Step | Statement |
| --- | --- |
| Given | a subscriber, and a guest that computes without end |
| When | another `Thread` kills the `Thread` running the run |
| Then | the subscriber received `nil` with a root exit marked `aborted: "fatal"`, the name Ruby gives a kill |

## `OB-110` A subscriber failing during a kill leaves a warning

| Attribute | Value |
| --- | --- |
| refines | `OB-109` |
| relates | `OB-022` |

| Step | Statement |
| --- | --- |
| Given | a subscriber that raises, and a guest that computes without end |
| When | another `Thread` kills the `Thread` running the run |
| Then | a warning carries the subscriber's error, as after a `throw` |

## `OB-111` A service answer too large for a message closes its call with that failure

| Attribute | Value |
| --- | --- |
| refines | `OB-036` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a service whose answer exceeds the message cap |
| When | the guest calls the service and rescues the failure |
| Then | the `service:call` exit carries `Kobako::SandboxError` and the reason the answer could not be written, as the guest read it |

## `OB-112` A kill of a run leaves the root span's status unset

| Attribute | Value |
| --- | --- |
| refines | `OB-032` |
| relates | `OB-109` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a guest that computes without end |
| When | another `Thread` kills the `Thread` running the run |
| Then | the root span's status stays unset, with no `exception` event, and `kobako.aborted` reads `fatal`. A kill carries no exception, as a `throw` does not |

## `OB-113` A block answer too large for a message closes its yield with that failure

| Attribute | Value |
| --- | --- |
| refines | `OB-111` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a service that yields to the guest's block |
| When | the block answers past the message cap, and the service rescues what its yield raises |
| Then | the `service:yield` exit carries `Kobako::SandboxError` and why the answer could not be read, not forced, as the block answered |

## `OB-114` A process's root span is a child of the span current where it was opened

| Attribute | Value |
| --- | --- |
| refines | `OB-029` |
| relates | `OB-119` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a span the host app made current |
| When | the host app opens a script inside that span and waits for it |
| Then | the `sandbox:invocation` span names that span as its parent, though the process ended on a Thread of its own |

## `OB-115` A process's root span carries its exit status

| Attribute | Value |
| --- | --- |
| relates | `OB-114`, `S-314` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber |
| When | the host app opens scripts exiting with 0 and with 3, and evaluates a script answering 3 |
| Then | each process's root span carries `process.exit.code`. The one of 3 has an error status and `error.type` `3`. The evaluation's root carries no code |

## `OB-116` A Service call becomes an RPC client span named by its method

| Attribute | Value |
| --- | --- |
| refines | `OB-027` |
| relates | `OB-035` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sampled run whose guest called `Host::Audit.call` |
| When | the run is handed to it |
| Then | a client span named `Host::Audit/call` carries `rpc.system.name` `kobako` and `rpc.method` `Host::Audit/call`, and no `kobako.target` or `kobako.method` |

## `OB-117` A call to a Handle becomes an RPC client span named by its system

| Attribute | Value |
| --- | --- |
| refines | `OB-116` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sampled run whose guest called `greet` on a Handle a Service answered |
| When | the run is handed to it |
| Then | the call's client span is named `kobako` and carries `rpc.method` `_OTHER` and `rpc.method_original` `greet`, since a Handle names no Service |

## `OB-118` A host app's sensitive query parameters replace the conventions' list

| Attribute | Value |
| --- | --- |
| refines | `OB-075` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber whose sensitive query parameters are `token` alone |
| When | a sampled run whose guest sent a GET with `token=secret&sig=plain` in its query is handed to it |
| Then | the span's `url.full` reads `token=REDACTED&sig=plain`, since the list replaces the conventions' one whole |

## `OB-119` A subscriber answering capture_context gets back what it captured as the run started

| Attribute | Value |
| --- | --- |
| refines | `OB-013` |

| Step | Statement |
| --- | --- |
| Given | a subscriber whose `capture_context` answers the name of the Thread it is called on |
| When | the host app opens a script on a Thread named `caller` and waits for it |
| Then | the subscriber's `emit` receives `caller` as its `context`, though the process ended on a Thread of its own |

## `OB-120` A run's content stays out of its trace unless its sandbox records content

| Attribute | Value |
| --- | --- |
| refines | `OB-001` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, left to record no content |
| When | the host app evaluates a script calling a Service with an argument |
| Then | the `service:call` entry carries its target and method alone, and the root carries no source |

## `OB-121` A sandbox recording content keeps a Service call's arguments and result

| Attribute | Value |
| --- | --- |
| refines | `OB-035` |
| relates | `OB-120` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one and that records content |
| When | the guest calls a Service with `"a"`, and the Service answers 1 |
| Then | the `service:call` entry carries `arguments`, the call's payload in wire bytes. Its exit carries `result`, the answer's wire bytes |

## `OB-122` A sandbox recording content keeps a yield's arguments and result

| Attribute | Value |
| --- | --- |
| refines | `OB-038` |
| relates | `OB-121` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one and that records content |
| When | a Service yields `"a"` to the guest's block, and the block answers 2 |
| Then | the `service:yield` entry carries `arguments` in wire bytes, and its exit carries `result`, the block's answer in wire bytes |

## `OB-123` A sandbox recording content keeps an evaluation's source and what it answered

| Attribute | Value |
| --- | --- |
| refines | `OB-001` |
| relates | `OB-120` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one and that records content |
| When | the host app evaluates a script that prints `hi` and answers 3 |
| Then | the root entry carries the script as `source`. Its exit carries `result`, 3 in wire bytes, and `stdout` `hi` |

## `OB-124` A sandbox recording content keeps a run's arguments and a process's argv

| Attribute | Value |
| --- | --- |
| refines | `OB-123` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one and that records content |
| When | the host app runs an entrypoint with 1, and opens a script with `-e` and `1` |
| Then | the run's root entry carries `arguments` in wire bytes, and the process's carries `argv` `-e` and `1` |

## `OB-125` A content field past 4096 bytes is left out of its event and counted

| Attribute | Value |
| --- | --- |
| refines | `OB-121` |
| relates | `OB-051` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one and that records content |
| When | the guest calls a Service with a 5000-byte string |
| Then | the `service:call` entry carries no `arguments` and `dropped_fields` 1, since cut wire bytes no longer decode |

## `OB-126` A source or an output past 4096 bytes keeps its first 4096

| Attribute | Value |
| --- | --- |
| refines | `OB-123` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one and that records content |
| When | the host app evaluates a 5000-byte script that prints 5000 bytes |
| Then | the root's `source` and `stdout` each keep their first 4096 bytes, cut on a character boundary |

## `OB-127` A sandbox's content setting replaces the process default

| Attribute | Value |
| --- | --- |
| relates | `OB-120` |

| Step | Statement |
| --- | --- |
| Given | a process that records content, and a sandbox built to record none |
| When | the host app evaluates a script |
| Then | the root entry carries no source |

## `OB-128` A content setting other than true or false is refused

| Attribute | Value |
| --- | --- |
| relates | `OB-127` |

| Step | Statement |
| --- | --- |
| Given | a process that records no content |
| When | the host app sets the process's content setting to `"yes"` |
| Then | a TypeError is raised, and the process still records no content |

## `OB-129` A recorded Service call shows its arguments and answer as its input and output

| Attribute | Value |
| --- | --- |
| refines | `OB-116` |
| relates | `OB-121` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox that records content |
| When | the guest calls `Host::Audit.call` with `"a"`, and the Service answers 1 |
| Then | the `Host::Audit/call` span carries `input.value` `[["a"],{}]` and `output.value` `1`, each of mime type `application/json` |

## `OB-130` A recorded evaluation shows its source and answer as the root's input and output

| Attribute | Value |
| --- | --- |
| refines | `OB-123` |
| relates | `OB-129` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox that records content |
| When | the host app evaluates a script that prints `hi` and answers 3 |
| Then | the root span carries the script as `input.value` of `text/plain`, `output.value` `3` of `application/json`, and `kobako.stdout` `hi` |

## `OB-131` A recorded process shows its argv as input and what it printed as output

| Attribute | Value |
| --- | --- |
| refines | `OB-124` |
| relates | `OB-130` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox that records content |
| When | the host app opens a script with `-e` and `print 1`, captures its output, and waits for it |
| Then | the root span carries `input.value` `["-e","print 1"]` of `application/json`, and `output.value` `1` of `text/plain`, as its exit status shows as `process.exit.code` |

## `OB-132` A value JSON cannot hold reads as its inspection

| Attribute | Value |
| --- | --- |
| refines | `OB-129` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox that records content |
| When | the guest calls a Service with `0.0 / 0` |
| Then | the call span's `input.value` reads `[["NaN"],{}]` |

## `OB-133` A value nested as deep as the wire allows shows whole

| Attribute | Value |
| --- | --- |
| refines | `OB-129` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox that records content |
| When | the guest calls a Service with 1 wrapped in 101 Arrays |
| Then | the run answers the Service's value, and the call span's `input.value` holds all 101 Arrays |

## `OB-134` A header rewrite is recorded by the names it wrote

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |
| relates | `NW-280` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, with a Ruby header rewrite setting one header and removing another |
| When | the guest sends a request the rewrite binds |
| Then | an `egress:headers` exit carries the names it set and removed, and no event carries a value |

## `OB-135` A credential whose placeholder is absent records no span

| Attribute | Value |
| --- | --- |
| refines | `OB-067` |
| relates | `NW-220` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, with a bearer credential |
| When | the guest sends a bound HTTPS request whose `authorization` header carries no placeholder |
| Then | the block is not asked, and no `egress:credential` entry is recorded, as no Ruby object was asked |

## `OB-136` A container key shows as its inspection, quoted once

| Attribute | Value |
| --- | --- |
| refines | `OB-132` |
| relates | `OB-133` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox made with `trace_content: true` |
| When | a run answers a Hash keyed by Hashes nested many levels deep |
| Then | `output.value` names the member by the key's inspection, quoted once. What it shows grows with the value, never with its depth |

## `OB-137` What lands after a run was ended takes its place

| Attribute | Value |
| --- | --- |
| refines | `OB-021` |
| relates | `OB-022`, `OB-078` |

| Step | Statement |
| --- | --- |
| Given | a run a Service ended by an `Interrupt`, a `throw`, or a kill of its `Thread` |
| When | a yielding Service's `ensure`, a file's close, or a subscriber raises an `Interrupt`, throws, or kills its `Thread`. Or an interrupt lands as the exception is read, or as the guest's files close |
| Then | the later one goes on in place of the first, as one leaving a Ruby `ensure` does |

## `OB-138` An answer the host cannot read closes the root with the error it raises

| Attribute | Value |
| --- | --- |
| refines | `OB-012` |
| relates | `OB-096` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one |
| When | a script answers a Hash the host refuses to rebuild |
| Then | the root's exit carries the class and message of the error the evaluation raises |

## `OB-139` Hash keys of one text each show their value

| Attribute | Value |
| --- | --- |
| refines | `OB-132` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox that records content |
| When | an evaluation answers a Hash keyed by a String and by a Symbol or Integer of the same text |
| Then | the first is named by the text and the later by its inspection, so neither value is lost |

## `OB-140` A subscriber failing after a frozen exception leaves a warning

| Attribute | Value |
| --- | --- |
| refines | `OB-020` |

| Step | Statement |
| --- | --- |
| Given | a subscriber that raises, and a Service that raises a frozen `Interrupt` |
| When | the guest calls the Service |
| Then | the caller rescues the `Interrupt`, which takes no cause, and a warning carries the subscriber's error |

## `OB-141` Hash keys no inspection tells apart keep the last value

| Attribute | Value |
| --- | --- |
| refines | `OB-139` |
| relates | `OB-136`, `JS-068` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a sandbox that records content |
| When | an evaluation answers a Hash keyed by twenty NaNs |
| Then | `output.value` holds the first value under the text, and the last under its inspection. The run answers all twenty |

## `OB-142` A call refused before its Service ran closes with the class the guest reads

| Attribute | Value |
| --- | --- |
| refines | `OB-035` |
| relates | `OB-036`, `T-139`, `T-288` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service |
| When | the guest calls a method the Service lacks, or passes more values than the budget allows |
| Then | the `service:call` exit carries `Kobako::NoServiceError`, or `Kobako::Transport::Error` past the budget, and its message, as the guest reads it |

## `OB-143` A Rust Service's fault closes its call with the class of its kind

| Attribute | Value |
| --- | --- |
| refines | `OB-036` |
| relates | `OB-142` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service of the Rust SDK. It fails with a `Fault` rather than an exception |
| When | the guest calls it and rescues the failure |
| Then | the `service:call` exit carries the class the guest reads for the fault's kind. A block's failure carries `Kobako::BlockError`, as a Ruby Service meets it |

## `OB-144` An exception of a class with no name records its nearest named class

| Attribute | Value |
| --- | --- |
| refines | `OB-036` |
| relates | `OB-074` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and a Service raising an exception of a class no constant reaches |
| When | the guest calls it |
| Then | the `service:call` exit names the nearest class above it that has a name. The root's exit does too when the exception ends the run |

## `OB-145` Instants fill a room apart from the spans'

| Attribute | Value |
| --- | --- |
| refines | `OB-024` |
| relates | `OB-052` |

| Step | Statement |
| --- | --- |
| Given | a trace buffer whose room for instants is full |
| When | another instant is written, then an entry |
| Then | the buffer counts the instant as dropped and keeps the entry |

## `OB-146` An instant stands under the innermost open span

| Attribute | Value |
| --- | --- |
| relates | `OB-008` |

| Step | Statement |
| --- | --- |
| Given | a trace buffer with a span open inside another |
| When | an instant is written, the inner span is detached or closes, and a second instant is written |
| Then | the first instant's parent is the inner span, and the second's the outer one. An instant naming a detached span still open stands under it |

## `OB-147` A connect no endpoint opens records one refusal

| Attribute | Value |
| --- | --- |
| refines | `OB-002` |
| relates | `NW-013`, `OB-146` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and an entry with no endpoint for an address |
| When | the guest connects a TCP or a UDP socket there and rescues the failure |
| Then | the trace carries one `net:deny_access` instant. It holds the address as `host`, the `port`, the `protocol`, and `endpoint` as its `reason`. The guest reads `Errno::EACCES` as before |

## `OB-148` A lookup no endpoint names records one refusal

| Attribute | Value |
| --- | --- |
| refines | `OB-147` |
| relates | `OB-060` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and an entry with no endpoint for a name |
| When | the guest looks the name up and rescues the failure |
| Then | the trace carries one `net:deny_access` instant. It holds the name as `host` and `endpoint` as its `reason`. A lookup asks for no port, so it holds none |

## `OB-149` A name leading where no endpoint lets it is refused for its address

| Attribute | Value |
| --- | --- |
| refines | `OB-147` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and an endpoint whose name resolves to an address outside its `addresses` |
| When | the guest connects to the name and rescues the failure |
| Then | the `net:deny_access` instant holds the name as `host` and `address` as its `reason` |

## `OB-150` An instant becomes an event on its span in OpenTelemetry

| Attribute | Value |
| --- | --- |
| relates | `OB-146`, `OB-147` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a run whose guest was refused a connect |
| When | the run's trace is exported |
| Then | the span the instant stood under carries an event named `net:deny_access`, at the time it was recorded. Its attributes are the instant's payload under the `kobako.` prefix, and a `kobako.count` of one |

## `OB-151` A refused HTTP request records which rule refused it

| Attribute | Value |
| --- | --- |
| refines | `OB-147` |
| relates | `OB-148` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and an `http` endpoint with an `allow` and a `deny` rule |
| When | the guest's request is refused, and it rescues the failure |
| Then | the trace carries one `net:deny_access` instant with `http` as its `protocol`. Its `reason` is `endpoint` for another host and `rule` for a request no rule allows. It is `denied` for one a rule denies |

## `OB-152` An HTTP request is refused for its address only when none is left

| Attribute | Value |
| --- | --- |
| refines | `OB-149` |
| relates | `OB-151` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and an `http` endpoint whose name resolves to several addresses |
| When | the guest sends a request there |
| Then | one `net:deny_access` instant holds `address` as its `reason` when no address is allowed. It stands under the request's span however long the lookup took. None is recorded while one is |

## `OB-153` An access a policy refuses records one refusal

| Attribute | Value |
| --- | --- |
| refines | `OB-147` |
| relates | `OB-148`, `OB-151` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose sample rate is one, and an entry whose `resolve`, `connect`, or `request` policy refuses |
| When | the guest asks for an access an endpoint allows, and rescues the failure |
| Then | the trace carries one `net:deny_access` instant with `policy` as its `reason`. A run on the Rust SDK records the same instant |

## `OB-154` Instants alike on one span become one event with their count

| Attribute | Value |
| --- | --- |
| refines | `OB-150` |
| relates | `OB-145` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a run whose guest was refused one lookup several times and another once |
| When | the run's trace is exported |
| Then | the span they stood under carries one event for each name, the first at the time of its first refusal. Each `kobako.count` says how many the trace kept |

## `OB-155` A short callback becomes a count on the span around it

| Attribute | Value |
| --- | --- |
| relates | `OB-027`, `OB-154` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a run whose callbacks each succeeded within 50 milliseconds |
| When | the run's trace is exported |
| Then | no callback is a span. The span around them carries `kobako.<name>.count` and `.total`, in seconds, with a dot for the name's colon |

## `OB-156` A callback worth a look stays a span

| Attribute | Value |
| --- | --- |
| refines | `OB-155` |
| relates | `OB-064`, `OB-065` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a run with a callback that raised, refused, was forced, or took over 50 milliseconds |
| When | the run's trace is exported |
| Then | that callback is a span, and no count includes it |

## `OB-157` What stands under a short callback moves to the span around it

| Attribute | Value |
| --- | --- |
| refines | `OB-155` |
| relates | `OB-150` |

| Step | Statement |
| --- | --- |
| Given | an OpenTelemetry subscriber, and a short yield whose block calls a Service and is refused a lookup |
| When | the run's trace is exported |
| Then | the block's call and refusal stand under the outer `service:call` span |

## `OB-158` A full room of one span name leaves the others free

| Attribute | Value |
| --- | --- |
| refines | `OB-024` |
| relates | `OB-145` |

| Step | Statement |
| --- | --- |
| Given | a guest that repeats one act, such as a refused connect, until its span's room is full |
| When | it calls a Service |
| Then | the trace keeps the `service:call`, and counts each entry past the full room as dropped |

## `OB-159` A span inside one the trace dropped stands under the span around it

| Attribute | Value |
| --- | --- |
| refines | `OB-158` |

| Step | Statement |
| --- | --- |
| Given | a trace whose `service:call` room is full, and an open `sandbox:guest` |
| When | another Service is called, its entry is dropped, and it yields |
| Then | the `service:yield` names the `sandbox:guest` as its parent |
