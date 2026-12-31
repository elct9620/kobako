# Observability

This document is for whoever changes what a run records of itself. It holds the decisions the code cannot show, and what breaks without them.

What each span carries is in the [specification](../spec/behavior/observability.md). What a Host App reads is in the [traces guide](../guides/traces.md).

## The Problem

A Host App wants to know where a run spent its time and why it failed. Three things must hold while kobako tells it:

1. A trace reads the same whichever frontend or Wasm Driver ran the script.
2. An untrusted script cannot forge, flood, or detect the trace.
3. Recording never changes how a run ends.

## The Whole Path

A run writes events while it works, and the Host App gets them once it ends. An event is the entry or the exit of a span, and the two share an id. An event with no length, such as a refusal, is an instant under the span open around it.

```
┌────────────┐ writes ┌─────────────┐ read by ┌───────────┐ handed ┌────────────┐
│ Tracepoint │───────▶│ TraceBuffer │────────▶│ Execution │───────▶│ Subscriber │
└────────────┘        └─────────────┘         └───────────┘        └────────────┘
```

Tracing and usage are apart, as in Linux. A run left out of the sample writes no events, yet its time and memory are still counted.

kobako ships one subscriber, for OpenTelemetry. The Rust SDK has none, so its Host App reads the events itself.

## One Run

Each run is the root of its own trace. A script that calls a service and sends a request leaves this tree:

```
sandbox:invocation           the frontend
├─ sandbox:instantiate       the Wasm Driver
└─ sandbox:guest             the Wasm Driver
   ├─ service:call           kobako-runtime
   │  └─ service:yield       kobako-runtime
   ├─ net:http_request       kobako-runtime
   ├─ egress:policy          the Ruby frontend
   └─ guest:instrument       kobako-runtime
```

The right column says who writes the span. A prefix names who did the work: `net:` is kobako moving bytes, while `egress:`, `mount:`, and `filesystem:` are the Host App's own objects being asked.

## Recording Rules

Breaking one of these makes two traces of one script read differently, or makes one cost too much.

1. A span is written where its work happens. That is `kobako-runtime` for all beneath the guest, so each frontend gets those spans without writing them.
2. Every Wasm Driver writes `sandbox:instantiate` and `sandbox:guest`. A tree that changed with the engine could not be compared.
3. A run is recorded whole or not at all, decided as it starts. Half a trace would read as a run that did less.
4. Each span name has a fixed room, which keeps its first events, since a run's start explains the rest. An entry needs room for its exit too, so every span closes.
5. An access the egress rules or a policy refuse is one `net:deny_access` instant, with its reason. The script reads the same error for every reason, so it learns nothing of the rules.

## Guest Rules

The script marks spans of its own with `Kobako.instrument`. Breaking one of these lets it deceive whoever reads the trace.

1. A script never learns whether its run is recorded. Every span it opens gets an id, recorded or not. Otherwise it could behave only while watched.
2. Repeating one act fills only that name's room, and instants have their own. In a shared one, a flood of refused connects would hide a later service call. A script never chooses a span's name, so it cannot add rooms.
3. It cannot write a key kobako writes, or close a span it did not open. Its spans also take a tracer name of their own.

## Privacy Rules

A trace often leaves for another service. Breaking one of these sends out what the Host App never meant to share.

1. Arguments, results, and output stay out unless the sandbox asks for them. They hold whatever the Host App handed the script.
2. A credential's span says whether a value came, never the value.
3. A request carries no `traceparent` header. The script chooses whom it reaches, so a trace id is not theirs to learn.
4. A URL loses its credentials and sensitive query values before it reaches OpenTelemetry.

## Ending Rules

Breaking one of these loses a trace, or changes the error a Host App rescues.

1. Every run that started reaches the subscribers, even one ended by `throw` or by a killed `Thread`. A run that never started reaches none.
2. The subscribers are called first, and then what ended the run is raised again. It is the same object, so a `throw` keeps its target.
3. A subscriber's `StandardError` stops neither the other subscribers nor the run's own error. After a success, it is raised itself. Anything else, such as an `Interrupt`, is meant for the process and is raised at once.
4. A span still open when the one around it closes is closed too, marked `forced`. A reader can then tell it from work that finished.

## OpenTelemetry

Events follow no exporter's model, so a change in OpenTelemetry touches the subscriber alone. It picks each name this way:

| The span or value | Is named by |
|---|---|
| one OpenTelemetry's conventions hold at release candidate or stable | those conventions |
| a run's input and output | OpenInference, which trace viewers read |
| any other of kobako's | `kobako.` and its own key |
| one the script marked | the script |

An instant becomes an event on the span it stands under. Those alike there become one, with their count, since a span holds few events and repeats bury the rest.

A trace viewer is read to learn what the script did, and one file read asks a Ruby Filesystem many times. So a short callback or yield becomes a count and a total on the span around it. One that failed, refused, was forced, or was slow stays a span, as only its span tells which one it was. What stands under a compressed one moves up, so nothing is orphaned.

The events keep every one, so a Host App that wants them all writes its own subscriber.

## References

When the rules above leave a question open, answer it as the reference for that part does.

| Question | Follow |
|---|---|
| where a span is written, and what it records | Linux's tracepoints |
| when a refusal is recorded | Landlock's `landlock_deny_access_net` |
| how a script marks a span | ActiveSupport's `instrument` |
| a limit on a trace's size | Cloudflare's tail workers, Linux's `trace_marker`, OpenTelemetry's SDK |
| a name sent to OpenTelemetry | its semantic conventions |
| which spans become a count | Elastic APM's span compression |

## Code Map

Each file's own comment says how it works.

| To change | Start at |
|---|---|
| events, limits, and how spans close | `crates/kobako-runtime/src/trace.rs` |
| why an access was refused | `crates/kobako-runtime/src/net/trace.rs`, `DenyReason` in `crates/kobako-runtime/src/egress.rs` |
| what a script may mark | `crates/kobako-runtime/src/endpoint/instrument.rs` |
| a service's spans | `crates/kobako-runtime/src/endpoint/dispatch.rs` |
| the root span, and how a run ends | `ext/kobako/src/runtime.rs`, `crates/kobako/src/sandbox.rs` |
| the spans of Ruby objects | `ext/kobako/src/egress.rs`, `ext/kobako/src/filesystem/` |
| who is handed a run | `lib/kobako/subscribers.rb`, `lib/kobako/sampling.rb` |
| OpenTelemetry's names | `lib/kobako/open_telemetry/conventions.rb` |
| what OpenTelemetry gets as a count | `lib/kobako/open_telemetry/compression.rb` |
