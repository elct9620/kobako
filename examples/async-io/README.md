# Async IO Demo

A self-contained script that overlaps many invocations' external I/O on a **single OS thread** using a Fiber scheduler (the [`async`](https://github.com/socketry/async) gem). It is the I/O-bound companion to the [serverless demo](../serverless/README.md), whose pure-compute scripts leave a Fiber server nothing to overlap. `--compute` shows the other side: what it takes for runs that compute to overlap.

| Workload | A Fiber reactor |
|---|---|
| waits on external I/O in a Service, as here | carries many in-flight requests on one thread |
| computes in the guest, with `--compute` | overlaps it only under the conditions in [Fiber Overlap](#fiber-overlap) |

## Request Shape

Each request is one `#run`. The guest plans and renders, and a Service it calls does the fetch:

```
guest  Request.(id)              ->  plan         (a)
host   Resource::Fetcher.fetch   ->  fiber yields (b)
guest  (same run)                ->  render       (c)
```

a. Decide what to fetch.
b. Another request runs while this one waits.
c. Build the final result.

Each guest runs on a thread kobako keeps. So a Fiber whose run waits inside a Service leaves its own Thread free for another Fiber's run. A Service waiting on scheduler-aware I/O thus yields the Fiber, and the reactor runs a peer meanwhile.

A run waiting in a Service still holds its guest thread. A process keeps one for each CPU unless told otherwise, and a run past them waits its turn, so the script raises the count to `--count`:

```ruby
Kobako.max_guest_threads = [Kobako.max_guest_threads, options[:count]].max
```

| `--count 40 --latency 200`, 16 CPUs | Total |
|---|---|
| the default, 16 guest threads | 615 ms, three rounds of fetches |
| raised to 40 | 208 ms, one round |

## Running

The script uses `bundler/inline`, so it resolves its own dependencies on first run — no `Gemfile` is required in the working directory.

```bash
ruby examples/async-io/app.rb                  # async reactor, single thread
ruby examples/async-io/app.rb --sequential     # blocking baseline
ruby examples/async-io/app.rb --count 8 --latency 250
ruby examples/async-io/app.rb --compute        # guests compute; runs serialize
ruby examples/async-io/app.rb --compute --gvl release  # guests release the GVL; runs overlap
```

From a clone of the kobako repository, prefix with `bundle exec` so the local checkout is used. CLI parsing runs before `bundler/inline`, so `--sequential` does not pull in the `async` dependency it would not use.

## Configuration

Five flags shape the workload. In `--compute` mode each guest loops 4 million times instead of fetching, and one run alone sets the latency the serialized total counts.

| Flag           | Purpose                                                 | Default |
|----------------|---------------------------------------------------------|---------|
| `--count N`    | Number of concurrent requests                           | `5`     |
| `--latency MS` | Simulated fetch latency per request, in milliseconds    | `300`   |
| `--sequential` | Blocking baseline: no reactor, so the requests serialize | off     |
| `--compute`    | Each guest computes instead of calling the Service      | off     |
| `--gvl MODE`   | The Sandbox's `gvl:`: `hold` or `release`               | `hold`  |

## Expected Trace

The async run starts every request and its fetch on one thread, then completes them together once the overlapped waits elapse:

```
$ ruby examples/async-io/app.rb --count 4 --latency 200
mode: async reactor (single thread), gvl: hold, ruby 3.4.7

[+    2ms] [thread 664] [req 0] run:start
[+    3ms] [thread 664] [req 0] fetch:start  resource/0
[+    3ms] [thread 664] [req 1] run:start
[+    3ms] [thread 664] [req 1] fetch:start  resource/1
[+    3ms] [thread 664] [req 2] run:start
[+    3ms] [thread 664] [req 2] fetch:start  resource/2
[+    3ms] [thread 664] [req 3] run:start
[+    3ms] [thread 664] [req 3] fetch:start  resource/3
[+  203ms] [thread 664] [req 0] fetch:done
...
total wall time:          201ms
serialized would spend:   800ms (count x latency)
```

Every line carries the same thread id, so the four requests share one OS thread. The total wall time tracks one fetch latency, not their sum, as the reactor overlapped the four waits. `--sequential` takes `count x latency`, because without a reactor each fetch blocks the thread.

## Fiber Overlap

Whether a run lets the Thread's other Fibers go on depends on what the run waits for. Five requests, each a 300 ms fetch or about 275 ms of guest compute, on Ruby 3.4 and 4.0 alike:

| Each run | `--gvl` | Total for five |
|---|---|---|
| waits in a Service | either | 302–304 ms |
| computes in the guest | `hold` | 1,370–1,415 ms |
| computes in the guest | `release` | 278–282 ms |

A guest keeping the GVL leaves the Thread's other Fibers waiting until its run ends. A guest releasing it waits in a wait of Ruby's own, which the scheduler takes, so the reactor runs the other Fibers meanwhile. Async's worker pool (`ASYNC_SCHEDULER_WORKER_POOL=true`) changes neither row. On Windows only a scheduler offering `blocking_operation_wait` takes that wait.

### Runs Taking Turns

With the guest keeping the GVL, each run starts only once the one before it ends. The total is five runs end to end:

```
$ ruby examples/async-io/app.rb --compute
mode: async reactor (single thread), gvl: hold, ruby 3.4.7

[+  269ms] [thread 672] [req 0] run:start
[+  536ms] [thread 672] [req 0] run:done     -> work/0 => 4000000
[+  536ms] [thread 672] [req 1] run:start
[+  807ms] [thread 672] [req 1] run:done     -> work/1 => 4000000
[+  807ms] [thread 672] [req 2] run:start
...
total wall time:         1332ms
serialized would spend:  1344ms (count x latency)
```

### Runs Overlapping

With the guest releasing the GVL, all five runs start at once and end together. The total is one run:

```
$ ruby examples/async-io/app.rb --compute --gvl release
mode: async reactor (single thread), gvl: release, ruby 3.4.7

[+  270ms] [thread 672] [req 0] run:start
[+  270ms] [thread 672] [req 1] run:start
...
[+  270ms] [thread 672] [req 4] run:start
[+  549ms] [thread 672] [req 3] run:done     -> work/3 => 4000000
[+  549ms] [thread 672] [req 1] run:done     -> work/1 => 4000000
...
total wall time:          280ms
serialized would spend:  1338ms (count x latency)
```

Both traces stay on one thread id: the overlap comes from the guests, never from more Ruby Threads.

### Shorter Runs

Runs shorter than these still overlap under `--gvl release`, only less. Each run keeps a part of its own on the Thread, about 40–80 µs in all, and only the rest overlaps, so the shorter the run, the more of it that part is. Eight Fibers each start one run on one Sandbox, on Ruby 3.4. Each ratio is eight runs alone over the eight together: 1 is one after another, 8 is all at once.

| One run alone | Ratio with `release` | Ratio with `hold` |
|---|---|---|
| 94 µs | 1.9 | 0.7 |
| 290 µs | 2.8–3.2 | 0.9 |
| 760 µs | 5.1–5.3 | 1.0 |
| 2.1 ms | 6.5–6.7 | 1.0 |
| 6.9 ms | 7.2–7.5 | 1.0 |
| 68 ms | 7.6–7.9 | 1.0 |

A run of `--compute`, about 275 ms, sits past the last row, so its five runs overlap almost fully.

## Shared Sandbox

All requests run on one Sandbox, with the fetching Service bound once:

```ruby
sandbox = Kobako::Sandbox.new(gvl: :hold)
sandbox.bind("Resource::Fetcher", fetcher)
sandbox.preload(code: REQUEST, name: :Request)
Async { 4.times.map { |id| Async { sandbox.run(:Request, id).value } }.map(&:wait) }
```

Each run gets its own guest, so the concurrent Fibers share no guest state. The bound `Fetcher` is reached by every run at once, so it keeps no per-request state.

## Caveat

The fetch latency is simulated with `sleep` (intercepted by the fiber scheduler), so the script demonstrates the concurrency structure and is no benchmark. Real overlap depends on the I/O library the Service calls:

| Fetch client | Under the reactor |
|---|---|
| fiber-scheduler-aware | the waits overlap |
| blocking, ignoring the scheduler | the waits serialize |
