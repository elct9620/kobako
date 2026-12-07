# kobako Benchmark Results

This page gives all measurements of one session, to compare each release with the one before it.
[README.md](README.md) describes the method and the workloads.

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
| Previous release | none |
| Load average | 9.25 at start, 4.29 at end; gate on |

## Value Definitions

The sentence before each table names its quantity. The CV sets how many significant figures a value shows.

| Term | Meaning |
|---|---|
| Value | Median of 10 worker starts |
| ± n% | Coefficient of variation (CV) of the 10 results |
| p50, p99 | Median and 99th percentile of the step times in one start |
| (loaded) | The load average stayed above 0.5 per core after 3 attempts, so the gate does not judge the row |
| Gate on, gate off | If the machine counts instructions, so the regression gate can run |

## Startup

A cold start builds a Sandbox and runs its first step.

The time of a cold start.

| Cold start | Time |
|---|---|
| Empty compile cache | 850 ms ± 3.8% |
| First in a new process | 10 ms ± 21% |
| Process already built a Sandbox | 460 µs ± 4.1% |

## Invocation

Steps in a Sandbox that runs again.

The time of one step.

| Step | Time per step |
|---|---|
| Code Mode step, four tool calls | 410 µs ± 1.1% |
| Script of 1 statement | 84 µs ± 2.6% |
| `run` of a preloaded entry point, 4 KiB String argument | 110 µs ± 6.1% |
| Step that raises an error to the host | 100 µs ± 4.1% |
| Step whose result is a Hash of 1000 entries | 980 µs ± 4.0% |

The time that each option adds to a step.

| Option | Time added |
|---|---|
| Mount and network grants | 10 µs ± 20% |
| Trace recording of the step | 2 µs ± 77% |

The time that each preloaded snippet adds to a run.

| Preloaded snippets | Time per snippet |
|---|---|
| 8 | 1.1 µs ± 4.7% |
| 64 | 1.5 µs ± 4.4% |

## Boundary

Calls and values that cross the Sandbox boundary.

The time of one call from the guest to the host.

| Call | Time per call |
|---|---|
| Service call | 10 µs ± 5.1% |
| Service call that yields to a guest block | 3 µs ± 13% |
| Service call that yields 1000 times, per yield | 3.2 µs ± 6.2% |
| Service yield to a block that breaks | 2.8 µs ± 6.8% |
| Call on a Handle | 9 µs ± 15% |
| Call on a Handle that a Handle call returned | 20 µs ± 19% |

The time of one call on a Handle while the run holds many Handles.

| Handles held | Time per call |
|---|---|
| 1000 | 6.8 µs ± 3.7% |
| 10000 | 7.5 µs ± 9.0% |

The time that one String argument or result adds to a step.

| String size | Argument | Result |
|---|---|---|
| 64 B | 300 ns ± 1200% | 2 µs ± 27% |
| 1 KiB | 800 ns ± 86% | 2 µs ± 93% |
| 64 KiB | 31 µs ± 7.7% | 33 µs ± 8.0% |
| 1 MiB less 1 KiB | 320 µs ± 5.1% | 370 µs ± 6.3% |

The time that each level of Array nesting adds to a 1 KiB String result.

| Arrays deep | Time per level |
|---|---|
| 1 | 2 µs ± 39% |
| 64 | 860 ns ± 3.3% |

The time that 32 bound Services add to a step.

| Names | Time added |
|---|---|
| Each at the top level | 60 µs ± 2.5% |
| All in one namespace | 67 µs ± 1.8% |
| Each in a namespace of its own | 82 µs ± 1.3% |

## Filesystem

File operations of a guest.

The time of one read of a 4 KiB file.

| Filesystem | Time per read |
|---|---|
| Bind | 25 µs ± 5.0% |
| Bind, each path checked by a policy block | 27 µs ± 3.7% |
| Filesystem written in Ruby | 16 µs ± 5.5% |

The time of one read or one write of a file on a Tmpfs.

| File size | Read | Write |
|---|---|---|
| 4 KiB | 4.5 µs ± 1.4% | 2.9 µs ± 1.2% |
| 64 KiB | 11 µs ± 2.0% | 5.3 µs ± 2.0% |
| 1 MiB less 1 KiB | 44 µs ± 2.9% | 22.7 µs ± 0.85% |

The time of one read of a 4 KiB file on an Overlay.

| Layers | Time per read |
|---|---|
| 1 | 4.2 µs ± 3.0% |
| 4 | 4.2 µs ± 4.0% |
| 16 | 4 µs ± 16% |

The time of one read of a 4 KiB file in nested directories.

| Path depth | Time per read |
|---|---|
| 1 | 5.3 µs ± 1.7% |
| 8 | 11 µs ± 5.9% |
| 32 | 29 µs ± 6.3% |

The time of one call of each file operation.

| Operation | Time per call |
|---|---|
| `File.stat` of a file | 3.6 µs ± 8.4% |
| Open and close of a file | 5.0 µs ± 2.5% |

The time of one listing of a directory.

| Entries | Time per listing |
|---|---|
| 100 | 33 µs ± 1.4% |
| 1000 | 330 µs ± 1.8% |

## Network

Network operations of a guest.

The time of one call of each network operation, to a server on the same machine.

| Operation | Time per call |
|---|---|
| TCP connection through a network entry | 200 µs ± 18% |
| UDP echo of one datagram | 200 µs ± 18% |
| HTTP GET of a small body, new connection | 300 µs ± 63% |
| Name lookup, `Network::Mock` | 5.1 µs ± 1.6% |

The time of one TCP echo on an open connection.

| Message size | Time per echo |
|---|---|
| 1 KiB | 90 µs ± 15% |
| 64 KiB | 210 µs ± 8.8% |
| 1 MiB less 1 KiB | 2.6 ms ± 6.1% |

The time of one HTTP GET. kobako checks the request against each allow rule.

| Allow rules | Time per request |
|---|---|
| 1 | 300 µs ± 12% |
| 10 | 300 µs ± 16% |
| 100 | 300 µs ± 13% |

## Memory

Memory of the process that uses kobako.

The memory that each use adds to the process and does not share.

| Use | Memory added |
|---|---|
| First Sandbox in a process | 2.3 MiB ± 3.0% |
| 10,000 more steps on one Sandbox | 5.6 MiB ± 8.5% |
| 1 MiB less 1 KiB result kept | 400 KiB ± 99% |

## Concurrency

Sessions and runs at the same time in one process.

The memory that each session does not share while all sessions wait.

| Sessions waiting | Memory per session |
|---|---|
| 10 | 200 KiB ± 14% |
| 100 | 250 KiB ± 5.0% |
| 1000 | 300 KiB ± 11% |

The CPU time that all sessions use together in each second that they wait.

| Sessions waiting | CPU time per second |
|---|---|
| 10 | 2 ms ± 36% |
| 100 | 2 ms ± 21% |
| 1000 | 2 ms ± 34% |

The memory that each idle Sandbox does not share.

| Idle Sandboxes | Memory per Sandbox |
|---|---|
| 10 | 2 KiB ± 37% |
| 100 | 4 KiB ± 34% |
| 1000 | 3.6 KiB ± 8.0% |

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

## Limits

Scripts that do not stop, and a step next to one.

The time until kobako stops each script.

| Script | Time to stop |
|---|---|
| Infinite loop, time past its 50 ms timeout, max | 12 ms ± 7.4% |
| Memory bomb, time until the memory limit stops it | 920 µs ± 5.5% |

One Thread runs Code Mode steps. Another Thread runs a loop that stops at its 500 ms timeout. The value is the time of one step.

| GVL mode | No loop | Loop on another Thread |
|---|---|---|
| `gvl: :hold` | 423 µs | 440 µs ± 5.6% |
| `gvl: :release` | 488 µs | 490 µs ± 4.5% |

## Guest

Scripts in the mruby VM of the guest.

The time of each script or operation, less the time of an empty script.

| Work | Time |
|---|---|
| Loop script | 4.5 ms ± 1.1% |
| String script | 240 µs ± 3.0% |
| `puts` of a 36-byte line | 2 µs ± 13% |
| `puts` of a line past the stdout limit | 2.2 µs ± 2.2% |
| `$stderr.puts` of a line | 1.6 µs ± 2.4% |
| Raise and rescue of one exception | 3.1 µs ± 3.7% |
| One Regexp match | 10 µs ± 2.2% |
| One `JSON.generate` of a small document | 5.93 µs ± 0.94% |
| One `JSON.parse` of the same document | 5.3 µs ± 1.2% |

The time that a longer script adds to a script of 1 statement.

| Statements | Time added |
|---|---|
| 20 | 8.4 µs ± 5.1% |
| 100 | 46 µs ± 1.8% |
| 400 | 240 µs ± 1.3% |

## Release Changes

<!-- whats-changed:begin -->
v0.33.0 is the first release that this benchmark measures.
It is the baseline, so no column compares it with a previous release.

The previous suite used benchmark-ips and measured different work, so its values do not carry over.
Its last results are in
[`benchmark/README.md` at 14d23c6e4](https://github.com/elct9620/kobako/blob/14d23c6e4/benchmark/README.md).
<!-- whats-changed:end -->
