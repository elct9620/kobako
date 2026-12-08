# Serverless Demo

A self-contained Rack application that dispatches `GET /:name` to an operator-supplied mruby script. Each route's script defines a named entrypoint constant. The app keeps one `Kobako::Sandbox` per route with that entrypoint preloaded, and runs it as shown below.

```
GET /hello ─> SandboxCache#fetch(:Hello) ─> #run(:Hello, GuestRequest) ─> [status, headers, body]
               (built once: Sandbox.new + #preload)       │
                                       req.params ─> Handle ─> host Rack::Request
```

It demonstrates `#preload` plus `#run(:Entrypoint, ...)` with kobako's host→guest auto-wrap. The request is a `Rack::Request` subclass with no wire form. So kobako allocates a `Kobako::Handle` for it, and each Rack call the guest makes round-trips to the host. Every invocation gets a freshly created, Wasm-isolated mruby interpreter (`mrb_state`).

## Running

The script uses `bundler/inline`, so it resolves its own dependencies on first run — no `Gemfile` is required in the working directory.

```bash
ruby examples/serverless/app.rb                # Puma (default)
ruby examples/serverless/app.rb --type falcon
ruby examples/serverless/app.rb --gvl release  # guests run in parallel across Threads
ruby examples/serverless/app.rb --cache-size 2 # keep at most 2 Sandboxes
```

From a clone of the kobako repository, prefix with `bundle exec` so the local kobako checkout is used.

First launch downloads `kobako`, `rack`, `rackup`, and the chosen server gem. CLI parsing runs before `bundler/inline` resolves the inline Gemfile, so `--type falcon` does not also pull in Puma's dependency tree.

```bash
$ ruby examples/serverless/app.rb --type puma
Serverless demo on http://127.0.0.1:9292 (handler: Rackup::Handler::Puma, gvl: hold, cache: 5)
```

## Configuration

Three flags pick the server and how Sandboxes run, and two variables pick where it listens. An unknown `--type` or `--gvl` fails at startup.

| Flag / Variable  | Purpose                            | Default     |
|------------------|------------------------------------|-------------|
| `--type TYPE`    | Rack handler: `puma` or `falcon`   | `puma`      |
| `--gvl MODE`     | Each Sandbox's `gvl:`: `hold` or `release` | `hold` |
| `--cache-size N` | Most Sandboxes kept at once        | `5`         |
| `HOST` env       | Interface the server binds to      | `127.0.0.1` |
| `PORT` env       | TCP port the server listens on     | `9292`      |

## Example Requests

Each route answers a curl with the script's own response:

```bash
# List available scripts
curl http://127.0.0.1:9292/

# Greet the world (or a named guest)
curl http://127.0.0.1:9292/hello
curl 'http://127.0.0.1:9292/hello?name=alice'

# Echo the request env the guest received
curl 'http://127.0.0.1:9292/echo?foo=bar'

# Do arithmetic
curl 'http://127.0.0.1:9292/sum?a=2&b=40'

# Shout a message back
curl 'http://127.0.0.1:9292/shout?msg=ready'
```

A request the routes do not cover, or a run that fails, gets one of these:

| Request | Response |
|---|---|
| an unknown route | `404` |
| a method other than GET | `405 Method Not Allowed` |
| a script that raised (`SandboxError`) | `500`, with the error class and message |
| a Service that failed (`ServiceError`), though none is bound here | `500`, as above |
| a run past its timeout or memory cap (`TrapError`) | `500`, as above |

## Custom Scripts

Edit the `Serverless::ROUTES` Hash in `app.rb`. Each key is the URL segment after `/`, and each value is an `[Entrypoint, source]` pair. `Entrypoint` is the constant `source` defines, both the `#preload` name and the `#run` target. It is a callable taking one argument, a `Kobako::Handle` proxy of the host-side `Rack::Request`:

```ruby
"greet" => [:Greet, <<~'MRUBY'],
  Greet = ->(req) {
    who = req.params["who"] || "stranger"
    [200, { "content-type" => "text/plain" }, ["howdy, #{who}\n"]]
  }
MRUBY
```

The script must return a Rack 3 triplet: an Integer status, a Hash of lowercase-keyed String headers, and an Array of String body parts. Anything else raises on the host side after the guest returns.

### Request Handle

The guest sees the request as a Handle, not as data. Each call on `req` is one round-trip to the real request object on the host. A Handle exposes only what its object declares, so `GuestRequest` names the callable methods through a private `respond_to_guest?`:

| Call in guest          | Runs on host                   | Returns               |
|------------------------|--------------------------------|-----------------------|
| `req.request_method`   | `Rack::Request#request_method` | `"GET"`               |
| `req.path`             | `Rack::Request#path`           | `"/hello"`            |
| `req.params`           | `Rack::Request#params`         | `Hash[String,String]` |
| `req.get_header("…")`  | `Rack::Request#get_header`     | `String` or `nil`     |

Each access costs about 5.8 µs amortised (kobako benchmark `2d-1000-calls-in-one-eval`). Nothing the script skips is marshalled, so the cost lands at access time. A script that reads the request many times keeps `req.params` in a local.

The Handle is invalidated when the invocation ends, so a script cannot stash `req` for the next request.

## Server Choice

The `--type` flag controls which Rack handler the demo starts. The CLI is parsed before `bundler/inline` runs, and the chosen gem name goes into the inline Gemfile. So only that server is installed on first launch.

```bash
ruby examples/serverless/app.rb --type puma
ruby examples/serverless/app.rb --type falcon
```

The same `Serverless::App` and the same wire path serve both — switching handlers exercises Rack 3 compatibility without changing any application code.

## Sandbox Cache

The invocation is the unit of isolation, and the Sandbox is the unit of reuse. Every `#run` executes against a fresh `mrb_state` with its own Handles. So a script's globals, instance variables, and class-level changes never reach the next request, though its Sandbox serves them all.

| Request on a route | Pays |
|---|---|
| the first | `Sandbox.new`, `#preload`, and one compile of the snippet |
| every later one | a `#run` that replays the compiled snippet |

`SandboxCache` keeps one Sandbox per route, with only that route preloaded, so a run replays one snippet. A Sandbox may serve many Threads at once, so a request takes it without a checkout, and the lock guards only the table. Past `--cache-size`, the route used longest ago gives its Sandbox up. The [multi-tenant demo](../multi-tenant/README.md) shares one Sandbox the same way, each invocation naming its own identity.

## Security Notes

Each boundary below holds by default, so a script computes over the request and nothing more:

| Boundary | In this demo |
|---|---|
| the network | the server binds to `127.0.0.1`, so nothing beyond the host reaches it |
| the guest's gems | no I/O, network, sleep, or random-seed gem; `build_config/wasi.rb` holds the allowlist |
| Services | none bound |

Binding a host object with `Sandbox#bind("MyService::KV", object)` adds a capability. From then on the operator owns that trust boundary, as [`codemode`](../codemode/README.md) shows.

## Puma vs Falcon

Falcon is a Fiber-based reactor server, and Puma is a Thread-pool server. With `--gvl release`, both reach about 5,600 req/s from `c=10`. These are perceived numbers for a sizing decision, hardware-dependent and outside the `rake bench` suite.

```bash
ruby examples/serverless/app.rb --type puma --gvl hold &    # or --type falcon, --gvl release
ab -n 500 -c 10 'http://127.0.0.1:9292/hello?name=alice'      # warm-up
ab -n 3000 -c 100 'http://127.0.0.1:9292/hello?name=alice'    # also -c 1, 10, 50
```

### Measurement

Both servers run single-process on macOS arm64, Ruby 3.4.7, YJIT off, kobako 0.34.0, with the default cache. Each request also pays one `req.params` Handle round-trip. Each cell is the median of three runs, alternating the four setups, with zero failed requests. Runs vary by up to 15% at the same setting, so read a gap smaller than that as none:

| Concurrency | Puma `hold` | Puma `release` |
|-------------|-------------|----------------|
| 1           | 4,130       | 3,510          |
| 10          | 5,150       | 5,650          |
| 50          | 5,040       | 5,390          |
| 100         | 5,210       | 6,200          |

| Concurrency | Falcon `hold` | Falcon `release` |
|-------------|---------------|------------------|
| 1           | 2,700         | 3,090            |
| 10          | 3,600         | 5,610            |
| 50          | 3,800         | 5,690            |
| 100         | 3,920         | 5,580            |

All four plateau from `c=10`, and past that more concurrency only lengthens the queue. Every p99 stays at 1 ms or less at `c=1`:

| Setup | p99 at `c=10` | p99 at `c=50` | p99 at `c=100` |
|---|---|---|---|
| Puma `hold` | 2 ms | 19 ms | 31 ms |
| Puma `release` | 3 ms | 21 ms | 22 ms |
| Falcon `hold` | 4 ms | 21 ms | 30 ms |
| Falcon `release` | 2 ms | 10 ms | 29 ms |

### GVL Modes

`gvl: :release` drops the GVL while a guest runs, so the server can use that time elsewhere:

| Server | What `release` changes |
|---|---|
| Puma | its Threads run guests in parallel, 7–19% more from `c=10` |
| Falcon | its Fibers overlap their runs, 42–56% more from `c=10` |

A guest releasing the GVL waits in a wait of Ruby's own, which a Fiber scheduler takes, so Falcon's one Thread runs other requests meanwhile. These runs are short, and a short run overlaps only in part, as the async-io demo's [Shorter Runs](../async-io/README.md#shorter-runs) measures. A single request pays a small handoff under `release` on Puma, as `c=1` shows.

These scripts do no I/O. A Service doing scheduler-aware I/O frees the Thread's other Fibers while its run waits, with either `gvl:`. The [async-io demo](../async-io/README.md) shows that case.
