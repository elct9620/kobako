# Observability

A sampled run records what it did as events, and hands the record to subscribers once it ends. Observability spans the Host and Isolation Contexts, so its design lives here. The whole map is in [`architecture.md`](../architecture.md).

| Document | Holds |
|---|---|
| this one | the recording model, the spans, sampling, how a run's ending reaches subscribers |
| [`architecture.md`](../architecture.md) | the parts and the seams a record crosses |
| [`locking/README.md`](../locking/README.md) | the record's lock among the others |
| [`resources/README.md`](../resources/README.md) | what a record costs a run |

## Recording Model

kobako splits observation as Linux does. A tracepoint writes events through whatever probe is attached, and resource usage is counted by the kernel itself.

```
┌────────────────┐  writes  ┌────────────────┐  read by  ┌────────────────┐  handed   ┌────────────────┐
│ Tracepoint (a) │─────────▶│ Recorder (b)   │──────────▶│ Execution (c)  │──────────▶│ Subscriber (d) │
└────────────────┘          └────────────────┘           └────────────────┘           └────────────────┘
```

- (a) A fixed point in the frontend, the Wasm Driver, or `kobako-runtime`; each writes one entry or one exit.
- (b) The trait `kobako-runtime` defines and a frontend attaches; `TraceBuffer` is the one kobako attaches.
- (c) The run's record, read through `Execution#events`; usage stays apart and is always counted.
- (d) An object answering `emit`, called in the caller's Ruby frame; kobako ships one for OpenTelemetry, and the Rust SDK has none.

## Span Tree

An entry and its exit share an id, so a subscriber pairs them into a span. The parent is the innermost span open when an entry is written. Each run is the root of its own record, so a nested run starts its own.

```
sandbox:invocation
├─ sandbox:setup
└─ sandbox:guest
   ├─ service:call
   │  └─ service:yield
   ├─ net:http_request
   └─ guest:instrument
```

| Span | Covers | Written by |
|---|---|---|
| `sandbox:invocation` | the whole run, as the frontend sees it | the frontend |
| `sandbox:setup` | entering `invoke` to calling the export | every Wasm Driver |
| `sandbox:guest` | the export running | every Wasm Driver |
| `service:call` | a Service answering one Call | `kobako-runtime` |
| `service:yield` | the guest's block a Service yields to | `kobako-runtime` |
| `net:http_request` | sending a request until the guest lets its exchange go | `kobako-runtime` |
| `guest:instrument` | a block the guest marked with `Kobako.instrument` | `kobako-runtime`, at the guest's request |

Every Wasm Driver writes both of its spans as part of what `invoke` promises. A span tree that differed by Engine could not be read the same way. The spans beneath the guest are written in `kobako-runtime`, which finds the run's `Recorder` as it finds its deadline, so every Frontend records them alike.

A failed call or request closes with its exception. A Service's class is the host's alone, so its `DispatchHandler` reports it beside the Reply and the wire stays unchanged. A span still open when the one around it closes ends with it, as `forced: true`.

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
- (c) The exit counts as dropped unless it closes the guest's innermost span, at the frame that opened it.

| Guard | Why |
|---|---|
| a room of 2048 events apart from kobako's | a guest cannot crowd out kobako's spans |
| fields up to 4096 bytes, as Linux's `trace_marker` | one event stays one bounded write |
| `label`, `exception`, `forced`, and `kobako.` keys refused | a guest cannot pass for kobako |
| a host without spans answers unsupported once | the guest runs each block unmarked |

## Sampling

A run is recorded whole or not at all. The decision is made once, before the run starts.

| Rate | A run is | Its `Execution#events` |
|---|---|---|
| 1.0, the default | always recorded | the events |
| between 0 and 1 | recorded at that share | the events, or `nil` |
| 0 | never recorded | `nil` |

A run left out answers `nil` rather than an empty list, since it measured nothing. A Sandbox's own rate and subscribers replace the process defaults.

## Run Endings

Every way a run ends reaches the subscribers once it is back in Ruby. What ended it is raised again afterwards, unchanged.

| Ending | `error` handed over | Root exit carries |
|---|---|---|
| success | `nil` | nothing |
| trap or guest failure | the raised error | the exception's class and message |
| Host App exception | that exception | its class and message |
| `throw` | `nil` | `aborted: "throw"` |

A run the Host App ends never returns its Snapshot to Ruby, so the ext ends the run and calls the subscribers before raising. A subscriber's own run is then a run of its own, and a `throw` keeps its target. A subscriber failing never stops the others. It becomes the run's error's cause, a warning after a `throw`, or the raised error after a success.

## Record Capacity

A record has a fixed room, so a long run costs no more than a short one. It keeps its first events, since a run's start explains the rest.

| Limit | Value | Precedent |
|---|---|---|
| events per run | 2048 | Cloudflare's 1024 open spans |
| guest events per run | 2048 | the same, in a room of their own |
| bytes per text | 4096 | Linux's `trace_marker` write |

An entry is kept only with room for its exit, so every span kept closes. A span still open when the run ends is closed as `forced: true`.
