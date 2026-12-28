# OpenTelemetry

A self-contained script that exports every run a Sandbox makes as spans,
through the real OpenTelemetry SDK, to any OTLP collector. A run called
inside a span of yours joins that span's trace, so a request's trace shows
what its guest did.

```
POST /orders (a)
└─ sandbox:invocation (b)
   ├─ sandbox:instantiate
   └─ sandbox:guest
      ├─ catalog.read (c) ─┬─ mount:policy
      │                    └─ filesystem:call
      ├─ Shop::Pricing/total (d) ─ service:yield
      ├─ egress:policy, net:name_lookup, net:connect
      └─ POST (e) ─┬─ egress:policy
                   └─ egress:credential
```

a. The Host App's span, from its own tracer.
b. kobako's root, a child of whatever span is current where the run is called.
c. The guest's own `Kobako.instrument` block, on the tracer `kobako.guest`.
d. A Service call, named by its service and method as the RPC conventions do.
e. An HTTPS request, named by its method as the HTTP conventions do.

## Running

Start any OTLP collector on port 4318. Jaeger answers OTLP and shows the
traces in one container:

```bash
docker run --rm -d --name jaeger -p 16686:16686 -p 4318:4318 jaegertracing/jaeger:2.23.0
ruby examples/opentelemetry/app.rb
open http://localhost:16686   # service "kobako-example"
docker stop jaeger
```

From a clone of the kobako repository, prefix with `bundle exec` so the local
kobako checkout is used. First launch downloads `kobako`,
`opentelemetry-sdk`, and `opentelemetry-exporter-otlp`.

```bash
$ ruby examples/opentelemetry/app.rb
paid         {"total" => 1520, "status" => "201"}
unknown sku  Kobako::SandboxError: Key not found: "scone"
slow         Kobako::TimeoutError: Sandbox#run failed: wall-clock deadline exceeded
refund 500   exit 0 refunded 500
refund 5000  exit 3
payment API saw the real token: [true, true]
spans sent to http://localhost:4318
```

| Variable | Purpose | Default |
|---|---|---|
| `OTEL_EXPORTER_OTLP_ENDPOINT` | Where the SDK sends spans | `http://localhost:4318` |
| `OTEL_SERVICE_NAME` | The service the traces list under | `kobako-example` |

## Subscriber

`Kobako.subscribe` hands each run's events to the subscriber once the run
ends, in the caller's frame. The OpenTelemetry subscriber turns them into
spans on the global tracer provider, so configuring the SDK is all it needs.

```ruby
OpenTelemetry::SDK.configure { |c| c.add_span_processor(processor) }
Kobako.subscribe(Kobako::OpenTelemetry::Subscriber.new)

tracer.in_span("POST /orders", kind: :server) do
  sandbox.run(:Checkout, order)   # its root span is this span's child
end
```

## Run Endings

Each order ends a run a different way, and each ending reads differently in
the trace.

| Order | The run | Its trace shows |
|---|---|---|
| paid | returns a value | every span closed, the POST with status 201 |
| unknown sku | raises `KeyError` in the block a Service yields to | the exception on the yield, the call, the guest, and the root |
| slow | spins past `timeout:` | `report.build` and the guest's span closed `kobako.forced`, the root's `TimeoutError` |
| refund | runs through `Sandbox#open` and exits | a trace of its own, the root carrying `process.exit.code` |

A process runs beside its caller rather than inside a span of the caller's,
so its root has no parent.

## Guest Reach

Everything the guest reaches is local, so the script runs offline.

| The guest | Reaches | Recorded as |
|---|---|---|
| `File.read("/catalog/...")` | a Filesystem written in Ruby, behind a mount policy | `filesystem:call`, `mount:policy` |
| `Shop::Pricing.total { ... }` | a Service that yields each line back | `Shop::Pricing/total`, `service:yield` |
| `TCPSocket.new("ledger.example.com", 7000)` | a name the Mock answers and a port it refuses | `net:name_lookup`, `net:connect` with `Errno::ECONNREFUSED` |
| `Net::HTTP#post` to `api.example.com` | a TLS server on loopback, through the Mock | `POST`, `egress:policy`, `egress:credential` |

The guest sends `Bearer API_TOKEN`, a placeholder; the host swaps the real
token in on the way out, so the guest never holds it. The script's last line
shows the payment API received the real one.
