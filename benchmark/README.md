# kobako Benchmark

This page shows the cost of kobako for an agent framework that chooses a sandbox.
[RESULTS.md](RESULTS.md) gives all measurements.

## Summary

- A warm start of a Code Mode step takes 410 µs. 99% of these steps take at most 640 µs.
- A cold start takes 460 µs in a process that already built a Sandbox. A forked child takes 1.49 ms, and a spawned Ruby process takes 140 ms.
- The first cold start in a new process takes 10 ms. The first on a machine takes 850 ms, because kobako compiles the Guest Binary and caches it on disk.
- An idle Sandbox uses 3.6 KiB of memory. An idle forked child uses 4.92 MiB.
- kobako stops an infinite loop at most 12 ms after its timeout. A `SIGKILL` stops a child process in 1.42 ms.
- With `gvl: :release`, one compute run per core takes 9.1 ms when all run at the same time. One forked child per core takes 11.6 ms.
- The mruby VM runs the loop script in 4.5 ms. This is 6.0× the time of CRuby with YJIT off.

## Test Environment

The values apply only to this machine and these versions.

| Component | Version |
|---|---|
| Hardware | Apple M3 Max, 16 cores |
| Operating system | Darwin 27.0.0 |
| Ruby | 3.4.7 |
| YJIT | off |
| kobako | 0.33.0 (`455a45308`) |
| wasmtime | 51.0.0 |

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
| Forked child | 1.49 ms | n/a | 1.42 ms |
| Spawned Ruby process | 140 ms | n/a | 1.42 ms |
| kobako | 460 µs ± 4.1% | 410 µs ± 1.1% | 12 ms ± 7.4% |

A process runs only one step, so it has no warm start (n/a). For kobako, the stop time is the time after its 50 ms timeout. For a process, the stop time is from `SIGKILL` until the parent gets its exit status. The kobako cold start is in a process that already built a Sandbox. The Summary gives the first cold start. Each child process starts from a small Ruby process that has no Sandbox.

### Idle Memory

Each instance runs one Code Mode step and then stays alive with no work. The value is the memory that the instance does not share with other instances.

| Setup | Memory per idle instance |
|---|---|
| Forked child | 4.92 MiB |
| Spawned Ruby process | 20.5 MiB |
| kobako | 3.6 KiB ± 8.0% |

The measurement is `phys_footprint` on macOS and `RssAnon` on Linux. It does not include the pages that a forked child shares with its parent, or shared library code. The benchmark keeps 1000 Sandboxes, or 5 child processes, alive at the same time.

### Parallel Runs

Each setup runs one script per CPU core at the same time. The value is the time until all runs finish.

| Setup | Compute runs | Tool-call runs |
|---|---|---|
| Forked child per core | 11.6 ms | 11.0 ms |
| kobako, `gvl: :release` | 9.1 ms ± 4.7% | 7.66 ms ± 0.86% |

A compute run adds the squares of 20,000 numbers. A tool-call run makes 21 calls to the key-value tool. kobako uses one Thread and one Sandbox for each run. The time of a forked child includes its fork.

### Memory of Waiting Sessions

Each session runs one step and then waits for an answer, as an agent waits for an LLM. Each forked child does the same. The value is the memory that each session does not share while all sessions wait.

| Sessions waiting | kobako | Forked child | kobako ÷ Forked child |
|---|---|---|---|
| 10 | 200 KiB ± 14% | 4.86 MiB | 0.049× |
| 100 | 250 KiB ± 5.0% | 5.20 MiB | 0.047× |
| 1000 | 300 KiB ± 11% | 6.08 MiB | 0.046× |

### CPU of Waiting Sessions

The same sessions and forked children wait. The value is the CPU time that all of them use together in each second that they wait.

| Sessions waiting | kobako | Forked child | kobako ÷ Forked child |
|---|---|---|---|
| 10 | 2 ms ± 36% | 0 ns | — |
| 100 | 2 ms ± 21% | 0 ns | — |
| 1000 | 2 ms ± 34% | 0 ns | — |

The benchmark reads the CPU time of each forked child from outside, so the child stays asleep.

## Cost Breakdown

These tables show where the time of a step goes, and how much the step time changes.

### Step Segments

The trace of a recorded run divides each step into segments. Setup builds the instance, Guest runs the script, Service runs the tools, and Wait is time off the CPU.

| Step | Total | Setup | Guest | Service | Wait |
|---|---|---|---|---|---|
| Code Mode step | 410 µs ± 1.1% | 28.6 µs | 379 µs | 92.0 µs | 15.1 µs |
| Cold start, process already built a Sandbox | 460 µs ± 4.1% | 29.5 µs | 351 µs | 61.0 µs | 15.4 µs |
| `run` of a preloaded entry point | 110 µs ± 6.1% | 18.5 µs | 64.6 µs | 0 ns | 0 ns |
| Step that raises an error to the host | 100 µs ± 4.1% | — | — | — | — |
| Hash of 1000 entries as the result | 980 µs ± 4.0% | 29.2 µs | 680 µs | 0 ns | 0 ns |

Total is the mean time of a step without a recording. The segments are medians of 10 recorded runs. Guest includes the time of the Service calls, so the segments do not add up to Total.

### Latency Distribution

The values are the mean and two percentiles of the step times.

| Step | Mean | p50 | p99 |
|---|---|---|---|
| Code Mode step | 410 µs ± 1.1% | 402 µs ± 0.67% | 640 µs ± 3.3% |
| Cold start, process already built a Sandbox | 460 µs ± 4.1% | 440 µs ± 3.0% | 810 µs ± 9.3% |
| `run` of a preloaded entry point | 110 µs ± 6.1% | 110 µs ± 3.6% | 200 µs ± 27% |
| Step that raises an error to the host | 100 µs ± 4.1% | 99 µs ± 2.6% | 300 µs ± 11% |
| Hash of 1000 entries as the result | 980 µs ± 4.0% | 970 µs ± 3.7% | 1 ms ± 10% |

Each worker start gives its own p50 and p99. The table shows the median of the 10 starts.

## Scaling

These tables show how time and memory increase with more runs, larger payloads, and more instances. Other setups have no equivalent values, so the tables compare them with the previous release.

### Compute Scaling

Each compute run adds the squares of 20,000 numbers. The value is the time until all runs finish.

| Runs | Sequential | `gvl: :release` | `gvl: :hold` |
|---|---|---|---|
| 1 | 4.58 ms | 4.7 ms ± 1.5% | 4.7 ms ± 2.7% |
| 2 | 9.21 ms | 4.8 ms ± 1.2% | 9.4 ms ± 4.7% |
| 4 | 18.4 ms | 5.0 ms ± 6.2% | 19 ms ± 1.3% |
| 8 | 37.2 ms | 5 ms ± 11% | 37 ms ± 2.3% |
| One per core | 73.0 ms | 9.1 ms ± 4.7% | 73.5 ms ± 0.71% |
| One per core, one shared Sandbox | n/a | 10 ms ± 20% | n/a |

Sequential runs use one Thread. The other runs use one Thread for each run, and one Sandbox for each run unless the Sandbox is shared.

### Tool-Call Scaling

Each tool-call run makes 21 calls to the key-value tool. The value is the time until all runs finish.

| Runs | Sequential | `gvl: :release` | `gvl: :hold` |
|---|---|---|---|
| 1 | 541 µs | 580 µs ± 3.1% | 350 µs ± 3.4% |
| 2 | 1.09 ms | 750 µs ± 5.5% | 700 µs ± 10% |
| 4 | 2.14 ms | 1.4 ms ± 5.8% | 1.4 ms ± 3.9% |
| 8 | 4.35 ms | 3.1 ms ± 3.8% | 3 ms ± 11% |
| One per core | 8.67 ms | 7.66 ms ± 0.86% | 5.5 ms ± 1.6% |
| One per core, one shared Sandbox | n/a | 7.7 ms ± 3.0% | n/a |

Sequential runs use one Thread. The other runs use one Thread for each run, and one Sandbox for each run unless the Sandbox is shared.

### Payload Size

The time that one String argument or result adds to a step.

| String size | Argument | Result |
|---|---|---|
| 64 B | 300 ns ± 1200% | 2 µs ± 27% |
| 1 KiB | 800 ns ± 86% | 2 µs ± 93% |
| 64 KiB | 31 µs ± 7.7% | 33 µs ± 8.0% |
| 1 MiB less 1 KiB | 320 µs ± 5.1% | 370 µs ± 6.3% |

### Instance Count

The memory that each idle Sandbox does not share.

| Idle Sandboxes | Memory per Sandbox |
|---|---|
| 10 | 2 KiB ± 37% |
| 100 | 4 KiB ± 34% |
| 1000 | 3.6 KiB ± 8.0% |

### Noisy Neighbor

One Thread runs Code Mode steps. Another Thread runs a loop that stops at its 500 ms timeout. The value is the time of one step.

| GVL mode | No loop | Loop on another Thread |
|---|---|---|
| `gvl: :hold` | 423 µs | 440 µs ± 5.6% |
| `gvl: :release` | 488 µs | 490 µs ± 4.5% |

## mruby VM vs. CRuby

The mruby VM of the guest and CRuby run the same script. The last column is kobako divided by CRuby.

### Execution Time

Each script runs in a reused Sandbox and in CRuby. The value is the time of the script less the time of an empty script.

| Script | kobako | CRuby | kobako ÷ CRuby |
|---|---|---|---|
| Loop script | 4.5 ms ± 1.1% | 741 µs | 6.0× |
| String script | 240 µs ± 3.0% | 73.6 µs | 3.3× |
| `puts` of one line | 2 µs ± 13% | 200 ns | 10× |
| Raise and rescue of one exception | 3.1 µs ± 3.7% | 819 ns | 3.8× |
| One Regexp match | 10 µs ± 2.2% | 570 ns | 17× |
| One `JSON.generate` of a small document | 5.93 µs ± 0.94% | 487 ns | 12× |
| One `JSON.parse` of the same document | 5.3 µs ± 1.2% | 702 ns | 7.5× |

The loop script adds the squares of 20,000 numbers. The string script changes and joins 200 lines of text. A row for one operation runs the operation K times in a script and divides the value by K. In CRuby, `puts` writes to a StringIO. CRuby runs with YJIT off. CRuby uses C extensions for Regexp and JSON, so those rows compare two implementations.
