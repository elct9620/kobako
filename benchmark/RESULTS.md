# kobako Benchmark Results

This page gives all measurements of one session, to compare each release with the one before it.
[README.md](README.md) describes the method and the workloads.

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
| Previous release | 0.36.0 (`04c6b50c9`) |
| Load average | 2.84 at start, 4.36 at end; gate on |

## Value Definitions

The sentence before each table names its quantity. The CV sets how many significant figures a value shows.

| Term | Meaning |
|---|---|
| Value | Median of 10 worker starts |
| ± n% | Coefficient of variation (CV) of the 10 results |
| p50, p99 | Median and 99th percentile of the step times in one start |
| (loaded) | The load average stayed above 0.5 per core after 3 attempts, so the gate does not judge the row |
| Gate on, gate off | If the machine counts instructions, so the regression gate can run |
| vs. previous | This release divided by the previous release; no value for a maximum |

## Startup

A cold start builds a Sandbox and runs its first step.

The time of a cold start.

| Cold start | Time | vs. previous |
|---|---|---|
| Empty compile cache | 1.0 s ± 2.5% | 1.1× |
| First in a new process | 6.3 ms ± 9.8% | 0.66× |
| Process already built a Sandbox | 410 µs ± 1.6% | 1.0× |

## Invocation

Steps in a Sandbox that runs again.

The time of one step.

| Step | Time per step | vs. previous |
|---|---|---|
| Code Mode step, four tool calls | 370 µs ± 1.6% | 1.0× |
| Script of 1 statement | 100 µs ± 1.4% | 1.1× |
| `run` of a preloaded entry point, 4 KiB String argument | 100 µs ± 3.8% | 1.1× |
| Step that raises an error to the host | 120 µs ± 2.4% | 1.1× |
| Step whose result is a Hash of 1000 entries | 861 µs ± 0.84% | 0.89× |

The time that each option adds to a step.

| Option | Time added | vs. previous |
|---|---|---|
| Mount and egress grants | 9 µs ± 20% | 0.75× |
| Trace recording of the step | 5 µs ± 92% | unstable |

The time that each preloaded snippet adds to a run.

| Preloaded snippets | Time per snippet | vs. previous |
|---|---|---|
| 8 | 910 ns ± 2.6% | 0.73× |
| 64 | 910 ns ± 1.8% | 0.72× |

## Boundary

Calls and values that cross the Sandbox boundary.

The time of one call from the guest to the host.

| Call | Time per call | vs. previous |
|---|---|---|
| Service call | 8.7 µs ± 2.8% | 0.98× |
| Service call that yields to a guest block | 3.4 µs ± 2.1% | 1.2× |
| Service call that yields 1000 times, per yield | 3.5 µs ± 3.6% | 1.1× |
| Service yield to a block that breaks | 3.9 µs ± 5.1% | 1.2× |
| Service yield to a block that calls and breaks | 4.4 µs ± 6.3% | 1.3× |
| Service yield to a block that raises | 11 µs ± 1.5% | 1.2× |
| Call on a Handle | 7.1 µs ± 2.4% | 0.98× |
| Call on a Handle that a Handle call returned | 21 µs ± 1.8% | 1.2× |

The time of one call on a Handle while the run holds many Handles.

| Handles held | Time per call | vs. previous |
|---|---|---|
| 1000 | 6.68 µs ± 0.82% | 0.97× |
| 10000 | 7.3 µs ± 1.1% | 0.97× |

The time that one String argument or result adds to a step.

| String size | Argument | vs. previous | Result | vs. previous |
|---|---|---|---|---|
| 64 B | 400 ns ± 94% | unstable | 1 µs ± 110% | unstable |
| 1 KiB | 500 ns ± 69% | unstable | 2 µs ± 44% | unstable |
| 64 KiB | 21 µs ± 8.0% | 0.91× | 20 µs ± 3.9% | 0.60× |
| 1 MiB less 1 KiB | 230 µs ± 3.3% | 0.95× | 250 µs ± 3.2% | unstable |

The time that each level of Array nesting adds to a 1 KiB String result.

| Arrays deep | Time per level | vs. previous |
|---|---|---|
| 1 | 300 ns ± 350% | unstable |
| 64 | 390 ns ± 2.9% | 0.85× |

The time that 32 bound Services add to a step.

| Names | Time added | vs. previous |
|---|---|---|
| Each at the top level | 27 µs ± 1.4% | 0.82× |
| All in one namespace | 34 µs ± 2.5% | 0.85× |
| Each in a namespace of its own | 49.0 µs ± 0.67% | 0.90× |

## Filesystem

File operations of a guest.

The time of one read of a 4 KiB file.

| Filesystem | Time per read | vs. previous |
|---|---|---|
| Bind | 25 µs ± 1.2% | 1.1× |
| Bind, each path checked by a policy block | 27 µs ± 2.3% | 1.1× |
| Filesystem written in Ruby | 20 µs ± 1.4% | 1.2× |

The time of one read or one write of a file on a Tmpfs.

| File size | Read | vs. previous | Write | vs. previous |
|---|---|---|---|---|
| 4 KiB | 6.2 µs ± 1.7% | 1.1× | 5.4 µs ± 4.6% | 1.1× |
| 64 KiB | 20 µs ± 1.6% | 1.4× | 9.0 µs ± 1.9% | 1.5× |
| 1 MiB less 1 KiB | 160 µs ± 1.1% | 3.3× | 40 µs ± 1.5% | 1.7× |

The time of one read of a 4 KiB file on an Overlay.

| Layers | Time per read | vs. previous |
|---|---|---|
| 1 | 6.3 µs ± 2.4% | 1.2× |
| 4 | 6.2 µs ± 2.4% | 1.2× |
| 16 | 6.2 µs ± 2.4% | 1.2× |

The time of one read of a 4 KiB file in nested directories.

| Path depth | Time per read | vs. previous |
|---|---|---|
| 1 | 7.0 µs ± 2.9% | 1.1× |
| 8 | 13 µs ± 1.4% | 1.1× |
| 32 | 31 µs ± 1.8% | 1.0× |

The time of one call of each file operation.

| Operation | Time per call | vs. previous |
|---|---|---|
| `File.stat` of a file | 3.2 µs ± 6.3% | 1.5× |
| Open and close of a file | 3.3 µs ± 6.1% | 0.84× |

The time of one listing of a directory.

| Entries | Time per listing | vs. previous |
|---|---|---|
| 100 | 67.9 µs ± 0.85% | 1.9× |
| 1000 | 681 µs ± 0.92% | 1.8× |

## Network

Network operations of a guest.

The time of one call of each network operation, to a server on the same machine.

| Operation | Time per call | vs. previous |
|---|---|---|
| TCP connection through an egress entry | 91 µs ± 1.1% | 1.0× |
| UDP echo of one datagram | 70 µs ± 7.3% | 0.96× |
| HTTP GET of a small body, new connection | 160 µs ± 2.0% | 0.98× |
| Name lookup, `Network::Mock` | 4.4 µs ± 1.2% | 1.0× |

The time of one TCP echo on an open connection.

| Message size | Time per echo | vs. previous |
|---|---|---|
| 1 KiB | 47 µs ± 1.8% | 0.95× |
| 64 KiB | 98.1 µs ± 0.85% | 0.49× |
| 1 MiB less 1 KiB | 770 µs ± 0.69% | 0.32× |

The time of one HTTP GET. kobako checks the request against each allow rule.

| Allow rules | Time per request | vs. previous |
|---|---|---|
| 1 | 160 µs ± 1.2% | 1.0× |
| 10 | 160 µs ± 3.7% | 1.0× |
| 100 | 180 µs ± 1.1% | 1.1× |

## Memory

Memory of the process that uses kobako.

The memory that each use adds to the process and does not share.

| Use | Memory added | vs. previous |
|---|---|---|
| First Sandbox in a process | 15.6 MiB ± 0.42% | 6.1× |
| 10,000 more steps on one Sandbox | 17 MiB ± 1.5% | 3.5× |
| 1 MiB less 1 KiB result kept | 2.05 MiB ± 0.32% | 19× |

## Concurrency

Sessions and runs at the same time in one process.

The memory that each session does not share while all sessions wait.

| Sessions waiting | Memory per session | vs. previous |
|---|---|---|
| 10 | 515 KiB ± 0.29% | 2.0× |
| 100 | 530 KiB ± 1.4% | 2.0× |
| 1000 | 510 KiB ± 5.1% | 2.0× |

The CPU time that all sessions use together in each second that they wait.

| Sessions waiting | CPU time per second | vs. previous |
|---|---|---|
| 10 | 3 ms ± 26% | 1.0× |
| 100 | 2 ms ± 33% | 0.73× |
| 1000 | 2 ms ± 43% | 1.1× |

The memory that each idle Sandbox does not share.

| Idle Sandboxes | Memory per Sandbox | vs. previous |
|---|---|---|
| 10 | 0 B ± 170% | — |
| 100 | 6.1 KiB ± 5.0% | 1.1× |
| 1000 | 5.4 KiB ± 1.8% | 1.0× |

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

## Limits

Scripts that do not stop, and a step next to one.

The time until kobako stops each script.

| Script | Time to stop | vs. previous |
|---|---|---|
| Infinite loop, time past its 50 ms timeout, max | 10 ms ± 14% | — |
| Memory bomb, time until the memory limit stops it | 880 µs ± 4.9% | 1.0× |

One Thread runs Code Mode steps. Another Thread runs a loop that stops at its 500 ms timeout. The value is the time of one step.

| GVL mode | No loop | Loop on another Thread | vs. previous |
|---|---|---|---|
| `gvl: :hold` | 402 µs | 430 µs ± 4.7% | 1.0× |
| `gvl: :release` | 453 µs | 460 µs ± 2.7% | 1.0× |

## Guest

Scripts in the mruby VM of the guest.

The time of each script or operation, less the time of an empty script.

| Work | Time | vs. previous |
|---|---|---|
| Loop script | 4.53 ms ± 1.0% | 1.0× |
| String script | 210 µs ± 1.5% | 0.92× |
| `puts` of a 36-byte line | 2.8 µs ± 1.6% | 1.5× |
| `$stderr.puts` of a line | 2.1 µs ± 1.8% | 1.5× |
| Raise and rescue of one exception | 1.7 µs ± 3.6% | 0.94× |
| One Regexp match | 8.8 µs ± 1.1% | 1.0× |
| One `JSON.generate` of a small document | 4.5 µs ± 1.0% | 1.0× |
| One `JSON.parse` of the same document | 3.80 µs ± 0.89% | 0.98× |

The time that a longer script adds to a script of 1 statement.

| Statements | Time added | vs. previous |
|---|---|---|
| 20 | 8.4 µs ± 5.0% | 0.97× |
| 100 | 45 µs ± 2.0% | 0.98× |
| 400 | 227 µs ± 0.31% | 0.95× |

## Release Changes

<!-- whats-changed:begin -->
v0.37.0 is compared with v0.36.0. A Code Mode step takes the same time in both.

These rows are faster, because a large payload crosses each boundary with fewer copies.

| Work | vs. v0.36.0 |
|---|---|
| TCP echo of 1 MiB less 1 KiB | 0.32× |
| TCP echo of 64 KiB | 0.49× |
| String result of 64 KiB | 0.60× |
| `run`, per preloaded snippet | 0.72× |

The regression gate reports 22 rows. The cost is accepted for this release.
Most of it comes from the Guest Binary, which is now a WASI 0.2 component.

| Rows | vs. v0.36.0 | Cause |
|---|---|---|
| `run`, one-statement script, failed step | 1.1× | Creating the component instance |
| File reads, writes, and `File.stat` | 1.1× to 3.3× | WASI 0.2 streams and wasi-libc |
| Directory listing | 1.9× | wasi-libc asks for the inode of each entry |
| `puts` and `$stderr.puts` | 1.5× | Each write costs 0.45 µs more; a line is two writes |
| Service yield to a block that breaks | 1.2× to 1.3× | The exit is kept from the garbage collector |
| HTTP GET with 100 allow rules | 1.1× | A rule may hold `*` within a segment, so each match does more |

The memory rows also change.

| Row | vs. v0.36.0 | Cause |
|---|---|---|
| First Sandbox in a process | 6.1× | The compiled guest is read into memory, not mapped from its file |
| Memory per waiting session | 2.0× | On macOS, each instance copies the guest's initial memory |
| 10,000 more steps on one Sandbox | 3.5× | Not a leak: both releases level off after 10,000 steps |
| 1 MiB less 1 KiB result kept | 19× | One result only; 40 kept results take 60 MiB in both releases |

Seven rows are unstable: five String rows, one level of nesting, and trace recording.
Read no change from them.
<!-- whats-changed:end -->
