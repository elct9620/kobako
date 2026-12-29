# kobako Benchmark

This page shows the cost of kobako for an agent framework that chooses a sandbox.
[RESULTS.md](RESULTS.md) gives all measurements.

## Summary

| Measure | kobako | Forked child | Spawned Ruby |
|---|---|---|---|
| Next script in a running sandbox | 370 µs | n/a | n/a |
| First script in a new sandbox or process | 410 µs | 1.45 ms | 121 ms |
| Memory while idle | 5.4 KiB | 4.80 MiB | 20.1 MiB |
| Compute script, one per core at once | 9 ms | 11.2 ms | n/a |

99% of next scripts take at most 720 µs.
The first sandbox in a new process takes 6.3 ms. On a new machine it takes 1.0 s, because kobako compiles the Guest Binary and caches it on disk.
The mruby VM runs the loop script in 6.2× the time of CRuby with YJIT off.

## Test Environment

The values apply only to this machine and these versions.

| Component | Version |
|---|---|
| Hardware | Apple M3 Max, 16 cores |
| Operating system | Darwin 27.3.0 |
| Ruby | 3.4.7 |
| YJIT | off |
| kobako | 0.37.0 (`2a5cea5c4`) |
| wasmtime | 51.0.2 |

## Method

The benchmark repeats one measurement cycle 10 times:

1. Start a worker process for this release.
2. Run 3 warm-up steps for each measurement. The first cold start in a process has no warm-up.
3. Before each measurement, wait until the load average is at most 0.5 per core.
4. Run each measurement for at least 1 s and at least its set number of steps. Record the time of each step.
5. If the load average was above 0.5 per core at the start or the end, do the measurement again, up to 3 times.

The values of the previous release come from its committed result, on the same machine.
If the machine or Ruby changes, `rake bench:ab` runs the two releases in one session, in alternate order.

Each value is the median of the 10 results, as `benchmark_driver --repeat-result median` gives it.
p50 and p99 are the median and the 99th percentile of the step times in one result.
The value after ± is the coefficient of variation (CV) of the 10 kobako results.
The CV sets how many significant figures a kobako value shows.
The values of the other setups have 3 significant figures.
A ratio below 1× shows that kobako uses less than the other setup.

`rake bench` writes all values to `results.json`. `rake bench:readme` writes this page from that file.

## Code Mode Step

An agent in Code Mode writes one script for each step, and the script calls tools.
All comparisons on this page run this script, unless a section gives a different one.
The tools are Services that give fixed data from memory, so no step uses the network.

```ruby
urls = ["https://docs.example.com/a", "https://docs.example.com/b"]
pages = urls.map { |url| WebFetch::Client.get(url) }

notes = pages.map do |page|
  words = page["body"].split(" ")
  {
    "url" => page["url"],
    "status" => page["status"],
    "words" => words.size,
    "top" => words.uniq.first(3)
  }
end

KV::Store.set("words", notes.inject(0) { |sum, note| sum + note["words"] })
total = KV::Store.get("words")

{
  "pages" => notes.size,
  "words" => total,
  "ok" => notes.all? { |note| note["status"] == 200 },
  "notes" => notes
}
```

## Isolation Comparison

kobako and two types of process isolation run the same work. Lower is better.

### Latency

A cold start builds a new instance and runs one Code Mode step in it. A warm start runs one more step in the same instance. The stop time is how long an infinite loop continues after the setup starts to stop it.

| Setup | Cold start | Warm start | Stop time, max |
|---|---|---|---|
| Forked child | 1.45 ms | n/a | 1.35 ms |
| Spawned Ruby process | 121 ms | n/a | 1.35 ms |
| kobako | 410 µs ± 1.6% | 370 µs ± 1.6% | 10 ms ± 14% |

A process runs only one step, so it has no warm start (n/a). For kobako, the stop time is the time after its 50 ms timeout. For a process, the stop time is from `SIGKILL` until the parent gets its exit status. The kobako cold start is in a process that already built a Sandbox. The Summary gives the first cold start. Each child process starts from a small Ruby process that has no Sandbox.

### Idle Memory

Each instance runs one Code Mode step and then stays alive with no work. The value is the memory that the instance does not share with other instances.

| Setup | Memory per idle instance |
|---|---|
| Forked child | 4.80 MiB |
| Spawned Ruby process | 20.1 MiB |
| kobako | 5.4 KiB ± 1.8% |

The measurement is `phys_footprint` on macOS and `Private_Dirty` from `smaps_rollup` on Linux. It does not include the pages that a forked child shares with its parent, or shared library code. The benchmark keeps 1000 Sandboxes, or 5 child processes, alive at the same time.

### Parallel Runs

Each setup runs one script per CPU core at the same time. The value is the time until all runs finish.

| Setup | Compute runs | Tool-call runs |
|---|---|---|
| Forked child per core | 11.2 ms | 10.1 ms |
| kobako, `gvl: :release` | 9 ms ± 23% | 7.8 ms ± 1.8% |

A compute run adds the squares of 20,000 numbers. A tool-call run makes 21 calls to the key-value tool. kobako uses one Thread and one Sandbox for each run. The time of a forked child includes its fork.

### Memory of Waiting Sessions

Each session runs one step and then waits for an answer, as an agent waits for an LLM. Each forked child does the same. The value is the memory that each session does not share while all sessions wait.

| Sessions waiting | kobako | Forked child | kobako ÷ Forked child |
|---|---|---|---|
| 10 | 515 KiB ± 0.29% | 4.97 MiB | 0.10× |
| 100 | 530 KiB ± 1.4% | 5.12 MiB | 0.10× |
| 1000 | 510 KiB ± 5.1% | 5.14 MiB | 0.098× |

### CPU of Waiting Sessions

The same sessions and forked children wait. The value is the CPU time that all of them use together in each second that they wait.

| Sessions waiting | kobako | Forked child | kobako ÷ Forked child |
|---|---|---|---|
| 10 | 3 ms ± 26% | 0 ns | — |
| 100 | 2 ms ± 33% | 0 ns | — |
| 1000 | 2 ms ± 43% | 0 ns | — |

The benchmark reads the CPU time of each forked child from outside, so the child stays asleep.

## Cost Breakdown

These tables show where the time of a step goes, and how much the step time changes.

### Step Segments

The trace of a recorded run divides each step into segments. Setup builds the instance, Guest runs the script, Service runs the tools, and Wait is time off the CPU.

| Step | Total | Setup | Guest | Service | Wait |
|---|---|---|---|---|---|
| Code Mode step | 370 µs ± 1.6% | 52.3 µs | 275 µs | 33.6 µs | 1.24 µs |
| Cold start, process already built a Sandbox | 410 µs ± 1.6% | 53.9 µs | 278 µs | 35.1 µs | 1.30 µs |
| `run` of a preloaded entry point | 100 µs ± 3.8% | 46.1 µs | 26.3 µs | 0 ns | 0 ns |
| Step that raises an error to the host | 120 µs ± 2.4% | — | — | — | — |
| Hash of 1000 entries as the result | 861 µs ± 0.84% | 57.3 µs | 657 µs | 0 ns | 0 ns |

Total is the mean time of a step without a recording. The segments are medians of 10 recorded runs. Guest includes the time of the Service calls, so the segments do not add up to Total.

### Latency Distribution

The values are the mean and two percentiles of the step times.

| Step | Mean | p50 | p99 |
|---|---|---|---|
| Code Mode step | 370 µs ± 1.6% | 360 µs ± 1.2% | 720 µs ± 2.4% |
| Cold start, process already built a Sandbox | 410 µs ± 1.6% | 400 µs ± 1.1% | 790 µs ± 2.2% |
| `run` of a preloaded entry point | 100 µs ± 3.8% | 98 µs ± 2.5% | 200 µs ± 11% |
| Step that raises an error to the host | 120 µs ± 2.4% | 110 µs ± 1.5% | 300 µs ± 16% |
| Hash of 1000 entries as the result | 861 µs ± 0.84% | 850 µs ± 0.54% | 1.1 ms ± 5.3% |

Each worker start gives its own p50 and p99. The table shows the median of the 10 starts.

## Scaling

These tables show how time and memory increase with more runs, larger payloads, and more instances. Other setups have no equivalent values, so the tables compare them with the previous release.

### Compute Scaling

Each compute run adds the squares of 20,000 numbers. The value is the time until all runs finish.

| Runs | Sequential | `gvl: :release` | vs. previous | `gvl: :hold` | vs. previous |
|---|---|---|---|---|---|
| 1 | 4.63 ms | 4.7 ms ± 1.7% | 1.0× | 4.7 ms ± 1.1% | 0.99× |
| 2 | 9.24 ms | 4.81 ms ± 0.43% | 0.99× | 9.4 ms ± 1.2% | 0.99× |
| 4 | 18.5 ms | 5.1 ms ± 3.9% | 1.0× | 18.7 ms ± 0.63% | 1.0× |
| 8 | 37.2 ms | 5 ms ± 15% | 0.95× | 37.4 ms ± 0.61% | 1.0× |
| One per core | 74.2 ms | 9 ms ± 23% | 0.95× | 75.0 ms ± 0.79% | 1.0× |
| One per core, one shared Sandbox | n/a | 9 ms ± 26% | 0.96× | n/a | n/a |

Sequential runs use one Thread. The other runs use one Thread for each run, and one Sandbox for each run unless the Sandbox is shared.

### Tool-Call Scaling

Each tool-call run makes 21 calls to the key-value tool. The value is the time until all runs finish.

| Runs | Sequential | `gvl: :release` | vs. previous | `gvl: :hold` | vs. previous |
|---|---|---|---|---|---|
| 1 | 506 µs | 546 µs ± 0.87% | 0.97× | 330 µs ± 1.6% | 0.99× |
| 2 | 1.02 ms | 700 µs ± 1.1% | 0.99× | 640 µs ± 1.1% | 0.98× |
| 4 | 2.02 ms | 1.3 ms ± 1.1% | 0.97× | 1.27 ms ± 0.92% | 0.98× |
| 8 | 4.10 ms | 3.0 ms ± 1.1% | 0.97× | 2.5 ms ± 1.1% | 1.0× |
| One per core | 8.21 ms | 7.8 ms ± 1.8% | 0.99× | 5.1 ms ± 8.0% | 1.0× |
| One per core, one shared Sandbox | n/a | 7.7 ms ± 1.5% | 0.99× | n/a | n/a |

Sequential runs use one Thread. The other runs use one Thread for each run, and one Sandbox for each run unless the Sandbox is shared.

### Payload Size

The time that one String argument or result adds to a step.

| String size | Argument | vs. previous | Result | vs. previous |
|---|---|---|---|---|
| 64 B | 400 ns ± 94% | unstable | 1 µs ± 110% | unstable |
| 1 KiB | 500 ns ± 69% | unstable | 2 µs ± 44% | unstable |
| 64 KiB | 21 µs ± 8.0% | 0.91× | 20 µs ± 3.9% | 0.60× |
| 1 MiB less 1 KiB | 230 µs ± 3.3% | 0.95× | 250 µs ± 3.2% | unstable |

### Instance Count

The memory that each idle Sandbox does not share.

| Idle Sandboxes | Memory per Sandbox | vs. previous |
|---|---|---|
| 10 | 0 B ± 170% | — |
| 100 | 6.1 KiB ± 5.0% | 1.1× |
| 1000 | 5.4 KiB ± 1.8% | 1.0× |

### Noisy Neighbor

One Thread runs Code Mode steps. Another Thread runs a loop that stops at its 500 ms timeout. The value is the time of one step.

| GVL mode | No loop | Loop on another Thread | vs. previous |
|---|---|---|---|
| `gvl: :hold` | 402 µs | 430 µs ± 4.7% | 1.0× |
| `gvl: :release` | 453 µs | 460 µs ± 2.7% | 1.0× |

## mruby VM vs. CRuby

The mruby VM of the guest and CRuby run the same script. The last column is kobako divided by CRuby.

### Execution Time

Each script runs in a reused Sandbox and in CRuby. The value is the time of the script less the time of an empty script.

| Script | kobako | CRuby | kobako ÷ CRuby |
|---|---|---|---|
| Loop script | 4.53 ms ± 1.0% | 733 µs | 6.2× |
| String script | 210 µs ± 1.5% | 74.7 µs | 2.9× |
| `puts` of one line | 2.8 µs ± 1.6% | 199 ns | 14× |
| Raise and rescue of one exception | 1.7 µs ± 3.6% | 813 ns | 2.1× |
| One Regexp match | 8.8 µs ± 1.1% | 561 ns | 16× |
| One `JSON.generate` of a small document | 4.5 µs ± 1.0% | 482 ns | 9.3× |
| One `JSON.parse` of the same document | 3.80 µs ± 0.89% | 689 ns | 5.5× |

The loop script adds the squares of 20,000 numbers. The string script changes and joins 200 lines of text. A row for one operation runs the operation K times in a script and divides the value by K. In CRuby, `puts` writes to a StringIO. CRuby runs with YJIT off. CRuby uses C extensions for Regexp and JSON, so those rows compare two implementations.
