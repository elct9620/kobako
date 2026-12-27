# Observability

A sampled run records what it did as events, and hands the trace to subscribers once it ends. Observability spans the Host and Isolation Contexts, so its design lives here. The whole map is in [`architecture.md`](../architecture.md).

| Document | Holds |
|---|---|
| this one | the recording model, the spans, sampling, how a run's ending reaches subscribers |
| [`architecture.md`](../architecture.md) | the parts and the seams a trace crosses |
| [`locking/README.md`](../locking/README.md) | the trace's lock among the others |
| [`resources/README.md`](../resources/README.md) | what a trace costs a run |

## Recording Model

kobako splits observation as Linux does. A tracepoint writes events through whatever probe is attached, and resource usage is counted by the kernel itself.

```
┌────────────────┐  writes  ┌────────────────┐  read by  ┌────────────────┐  handed   ┌────────────────┐
│ Tracepoint (a) │─────────▶│ Recorder (b)   │──────────▶│ Execution (c)  │──────────▶│ Subscriber (d) │
└────────────────┘          └────────────────┘           └────────────────┘           └────────────────┘
```

- (a) A fixed point in the frontend, the Wasm Driver, or `kobako-runtime`; each writes one entry or one exit.
- (b) The trait `kobako-runtime` defines and a frontend attaches; `TraceBuffer` is the one kobako attaches.
- (c) The run's trace, read through `Execution#events`; usage stays apart and is always counted.
- (d) An object answering `emit` once the run ends, with the context it captured as the run started. kobako ships one for OpenTelemetry, and the Rust SDK has none.

## Span Tree

An entry and its exit share an id, so a subscriber pairs them into a span. The parent is the innermost span open when an entry is written. A request, a lookup, or a connect can outlive the call that started it. It then stops being the innermost, so a span opened meanwhile stands beside it. Each run is the root of its own trace, so a nested run starts its own.

```
sandbox:invocation
├─ sandbox:instantiate
└─ sandbox:guest
   ├─ service:call
   │  └─ service:yield
   ├─ net:http_request
   ├─ net:name_lookup
   ├─ net:connect
   ├─ guest:instrument
   ├─ egress:policy, egress:headers, egress:credential
   └─ filesystem:call, mount:policy
```

### Span Names

Each span covers one piece of work, and the table names who writes it.

| Span | Covers | Written by |
|---|---|---|
| `sandbox:invocation` | the whole run, as the frontend sees it | the frontend |
| `sandbox:instantiate` | entering `invoke` to calling the export | every Wasm Driver |
| `sandbox:guest` | the export running, until its answer is read | every Wasm Driver |
| `service:call` | a Service answering one Call | `kobako-runtime` |
| `service:yield` | the guest's block a Service yields to | `kobako-runtime` |
| `net:http_request` | sending a request until the guest lets its exchange go | `kobako-runtime` |
| `net:name_lookup` | one query a guest's lookup sends, until it answers or the guest drops it | `kobako-runtime` |
| `net:connect` | a guest's TCP connect, until its handshake settles or the guest gives it up | `kobako-runtime` |
| `guest:instrument` | a block the guest marked with `Kobako.instrument` | `kobako-runtime`, at the guest's request |
| `egress:policy`, `egress:headers`, `egress:credential` | a callback an egress entry holds, until it answers | the Ruby frontend |
| `filesystem:call`, `mount:policy` | a callback a Mount holds, until it answers | the Ruby frontend |

A span's prefix names who did the work. `net:` is `kobako-runtime`'s own network stack moving bytes. `egress:`, `mount:`, and `filesystem:` are the Host App's objects being asked.

Every Wasm Driver writes both of its spans as part of what `invoke` promises. A span tree that differed by Engine could not be read the same way.

### Span Endings

A span closes with how its work ended. A Service's class is the host's alone, so its `DispatchHandler` reports it beside the Reply and the wire stays unchanged.

| Span | Closes with |
|---|---|
| a failed call or request | its exception |
| the guest's | its run's failure; forced when a trap or the Host App ends it |
| a Service or other call into Ruby that ends the run | the exception the host keeps, as the root; forced for a throw or a kill |
| a call whose block the guest trapped in | that trap |
| one still open when the one around it closes | `forced: true`, keeping what its call learned first, as a request's status |
| a call the guest gave up | `forced: true`, as it gives up |
| a yield failing on the host before its block answered | `forced: true` |
| an answer, a service's or a block's, the host cannot carry | the sandbox's failure, with why |

### Exceptions

An exception is a class and a message. kobako's own failures have no Ruby exception, so each names a class of its own.

| Failure | Class | Message |
|---|---|---|
| a run, a callback, or a guest's block | the Ruby exception's class | its message |
| a system call, as a connect or a Ruby Filesystem's method | the `Errno` class of the errno `kobako-runtime` answers, as `Errno::ECONNREFUSED` | the failure's name |
| a system call failing with no errno, as a Ruby Filesystem raising `RuntimeError` | `Errno::EIO`, the errno it answers | what the host knows, as the Host App's exception, unread by the guest |
| an HTTP request | `HttpError` | the failure's kind, as `Denied` |
| a name lookup | `LookupError` | the failure's kind, as `NoName` |
| a yield the guest does not serve | `YieldError` | `Unsupported` |
| an answer too large for a message, a service's or a block's | `Kobako::SandboxError`, in either frontend | why the answer could not be carried |

## Tracepoint Placement

A span is written where its work happens, as Linux places a tracepoint in the subsystem doing the work. It records that layer's answer, as `sys_exit` records the kernel's return value; a WASI encoding with no room for it hands the guest another. `kobako-runtime` finds the run's `Recorder` on its task, as a Linux task holds its perf context. So every Frontend records the spans beneath the guest alike.

| Span | Linux precedent |
|---|---|
| `service:call` | `binder_transaction`, an IPC call answered elsewhere |
| `net:connect` | `sock:inet_sock_set_state`, a TCP socket leaving `SYN_SENT` |
| `net:name_lookup` | none, since Linux resolves names in userspace; `kobako-runtime` is the resolver |
| `filesystem:call` and the rest of its row | `fuse_request_send` and `fuse_request_end`, a request a userspace daemon answers |

Each callback in that last row pauses the run for the whole of its span, so the trace shows where a pause went. Only the Ruby frontend has these callbacks, so the Rust SDK writes none of these spans. A credential's span says only whether a value came, never the value.

## Guest Spans

A guest marks a span of its own, as ActiveSupport's `instrument` does. Two upcalls carry it, and the endpoint records them without calling the Host App.

```
Guest                     Endpoint                  Recorder
  │  span entry (a)          │                         │
  │─────────────────────────▶│  writes entry           │
  │                          │────────────────────────▶│
  │◀─────────────────────────│                         │
  │  id (b)                  │                         │
  │  span exit (c)           │                         │
  │─────────────────────────▶│  checks, writes exit    │
  │                          │────────────────────────▶│
```

- (a) The label, cut to 64 bytes, as Cloudflare cuts a span name.
- (b) Every entry gets an id, so the guest never learns whether its run is recorded.
- (c) An exit that does not close the guest's innermost span, at the frame that opened it, counts as dropped. One that does carries `dropped_fields` when it kept only some fields, as OTLP counts a span's dropped attributes on that span. A field the guest cannot read counts there too, while the rest stand, as OpenTelemetry keeps each attribute apart.

| Guard | Why |
|---|---|
| a room of 2048 events apart from kobako's | a guest cannot crowd out kobako's spans |
| an exit's exception and fields up to 4096 bytes, as Linux's `trace_marker` | one event stays one bounded write |
| `label`, `exception`, `forced`, `dropped_fields`, and `kobako.` keys refused | a guest cannot overwrite what the host writes on its span, nor take kobako's names |
| a host without spans answers unsupported once | the guest runs each block unmarked |

## Sampling

A run is recorded whole or not at all. The decision is made once, before the run starts.

| Rate | A run is | Its `Execution#events` |
|---|---|---|
| 1.0, the default | always recorded | the events |
| between 0 and 1 | recorded at that share | the events, or `nil` |
| 0 | never recorded | `nil` |

A run left out answers `nil` rather than an empty list, since it measured nothing. A Sandbox's own rate and subscribers replace the process defaults.

## Run Content

A recorded run keeps its shape alone unless its Sandbox records content, since content holds whatever the host app handed the guest. The setting is read as the run starts, as the rate is.

| Span | Entry carries | Exit carries |
|---|---|---|
| `sandbox:invocation` | `source`, `arguments`, or `argv`, by verb | `result`, `stdout`, `stderr` |
| `service:call`, `service:yield` | `arguments` | `result` |

Arguments and results stay wire bytes, since `kobako-runtime` reads no codec; the subscriber that shows them decodes them. Bytes past 4096 leave their event and count in `dropped_fields`, since cut bytes no longer decode. A source or an output is text, cut as any text is. Output piped to the host app is the host app's to read, so only captured output is recorded.

## Run Endings

Every way a started run ends reaches the subscribers once it is back in Ruby; a run that never started reaches none. What ended it is raised again afterwards, unchanged.

| Ending | `error` handed over | Root exit carries |
|---|---|---|
| success | `nil` | nothing |
| trap or guest failure | the raised error | the exception's class and message |
| Host App exception | that exception | its class and message |
| `throw` | `nil` | `aborted: "throw"` |
| a kill of the `Thread` running it | `nil` | `aborted: "fatal"` |
| never started: setting up or writing the request failed | no subscriber is called | no trace is kept |

A run the Host App ends never returns its Snapshot to Ruby, so the ext ends the run and calls the subscribers before raising. A subscriber's own run is then a run of its own, and a `throw` keeps its target. A subscriber failing with a `StandardError` never stops the others. The first to fail becomes the run's error's cause, a warning after a `throw` or a kill, or the raised error after a success. Each later one is a warning. An error already caused by the run's keeps the run's error as it was, so no cause loops. Anything else, as an `Interrupt`, is the process's to hear, so it is raised at once.

## Trace Capacity

A trace has a fixed room, so a long run costs no more than a short one. It keeps its first events, since a run's start explains the rest.

| Limit | Value | Precedent |
|---|---|---|
| events per run | 2048 | Cloudflare's 1024 open spans, as a run's total |
| guest events per run | 2048 | the same, in a room of their own |
| bytes per text | 4096 | Linux's `trace_marker` write |

An entry is kept only with room for its exit, so every span kept closes. A span still open when the run ends is closed as `forced: true`.

## OpenTelemetry

An event is kobako's own, so it follows no exporter's model. The subscriber kobako ships is the one place a trace takes OpenTelemetry's words. Most host apps read traces through OpenTelemetry, so a name its semantic conventions hold at release candidate or stable is theirs. Any other keeps kobako's under `kobako.`.

| Span | Becomes | Why |
|---|---|---|
| `net:http_request` | a client span named by its method, with `http.request.method`, `server.address`, `server.port`, `url.full`, `http.response.status_code` | the HTTP conventions are stable, and a backend reads a dependency from them |
| `net:connect` | `network.peer.address`, `network.peer.port` of the real address it dialed, and the guest's as `kobako.address` | the network conventions are stable, and name the socket the host holds |
| `service:call` | a client span named by its `rpc.method`, with `rpc.system.name` `kobako` | the RPC conventions are stable, and a Service answers as a server does |
| a process's `sandbox:invocation` | `process.exit.code`, failing on one other than 0 with it as `error.type` | the attribute is a release candidate, and a command's span reads a status so |
| a lookup, a filesystem call, the rest | `kobako.<key>` | their conventions are still in development |
| a guest span | the guest's label and keys, under the tracer `kobako.guest` | the names are the guest's own |

A span starts with what its entry carried, since a sampler reads only that. `url.full` keeps back a URL's credentials and its sensitive query parameters. A host app's list replaces the conventions' whole, as their own setting does.

A request carries no `traceparent` header. The guest is untrusted and its peers are whatever it reaches, so a trace id is not theirs to learn.

### Span Names

A client span takes its method's name only when the conventions can name the method. Otherwise its method reads `_OTHER`, and the original stays beside it.

| Span | Named | When the method is unnamed |
|---|---|---|
| `service:call` | `Service/method` | a call to a Handle, named `kobako` with `rpc.method_original` |
| `net:http_request` | its method | one off the known list, named `HTTP` with `http.request.method_original` |

A Handle names no Service, so its call has no `Service/method`. The known list is the conventions', or the one `OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS` sets in its place.

### Content Attributes

OpenTelemetry's conventions name no input or output of a span. OpenInference's `input.value` and `output.value` do, and trace viewers such as Langfuse and Phoenix read them off any span. The run records content in kobako's words alone; the subscriber gives it these.

| Content | Becomes | Mime type |
|---|---|---|
| `arguments`, `result` | `input.value`, `output.value` | `application/json` |
| `source` | `input.value` | `text/plain` |
| `argv` | `input.value` | `application/json` |
| `stdout`, `stderr` | `kobako.stdout`, `kobako.stderr` | none |

A process answers its exit status, which `process.exit.code` shows, so its `output.value` is what it printed. Wire bytes come from the guest, so a value JSON cannot hold reads as its inspection. Bytes that do not decode leave the attribute out rather than fail the run.

### Failed Spans

A failure sets an error status, and `error.type` names what failed.

| A span failed by | `error.type` | Also |
|---|---|---|
| an exception | its class | an `exception` event |
| a response from 400 up | the status | nothing more |
| a process's status other than 0 | the status | nothing more |

The `exception` event carries no `exception.stacktrace`, since a trace's exception is a class and a message alone.
