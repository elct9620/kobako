# kobako Benchmark

This page shows what kobako costs an agent framework choosing a sandbox, measured on one machine.
`rake bench:v2` writes every number to `results.json`, and `rake bench:v2:readme` writes this page from it.

| Section | Answers |
|---|---|
| Environment | Where the numbers come from |
| Reading the Tables | What each column means |
| Headline | What a step, a session, and a runaway script cost |
| Micro | What each part of a step costs against plain Ruby |
| Release Changes | What moved since the previous release |

## Environment

The numbers hold only for the machine and versions below.

| Field | Value |
|---|---|
| CPU | Apple M3 Max |
| Cores | 16 |
| OS | Darwin 27.0.0 |
| Ruby | ruby 3.4.7 (2025-10-08 revision 7a5688e2a2) +PRISM [arm64-darwin24] |
| Load average | 3.87 → 3.95 |
| kobako | 0.32.0 (`c5b73663b`) |
| Previous release | none |
| wasmtime | 50.0.3 |
| Gated | yes |

## Reading the Tables

Each result table reads the same way.

| Term | Means |
|---|---|
| Value | The median across worker starts |
| Against | How many times each reference the value is |
| Previous | The value over the previous release's |
| new | No previous release ran the row |
| unstable | Its counts spread too far to gate |
| upper bound | The largest value, never compared |

## Headline

### Code Mode Step

One step runs an agent's script on a reused Sandbox, calling its tools four times.

| Row | Value | Against | Previous |
|---|---|---|---|
| One Code Mode step | 449 µs | 4.4× CRuby, 0.26× fork | new |

| Row | Measures |
|---|---|
| One Code Mode step | time per step |

| Reference | Means |
|---|---|
| CRuby | CRuby running the same script, no isolation |
| fork | The same script in a forked child, process isolation |

### New Session

A new session waits from building its Sandbox to its first step, by what is already cached.

| Row | Value | Against | Previous |
|---|---|---|---|
| First session on the machine | 868 ms | 6.2× spawn | new |
| First session in a process | 3.58 ms | 0.026× spawn | new |
| Another session in the process | 479 µs | 0.0035× spawn | new |

| Row | Measures |
|---|---|
| First session on the machine | time to the first step |
| First session in a process | time to the first step |
| Another session in the process | time to the first step |

| Reference | Means |
|---|---|
| spawn | Spawning `ruby -e nil` and waiting for it, a subprocess sandbox's boot |

### Sessions Together

Many sessions share one process, waiting on a model or running one per core at once.

| Row | Value | Against | Previous |
|---|---|---|---|
| 10 sessions waiting on a model | 424 KiB resident, 1.29 ms cpu | 27× threads resident, 1.5× threads cpu | new |
| 100 sessions waiting on a model | 426 KiB resident, 912 µs cpu | 26× threads resident, 1.4× threads cpu | new |
| 1000 sessions waiting on a model | 462 KiB resident, 722 µs cpu | 29× threads resident, 0.92× threads cpu | new |
| One compute run per core at once, gvl: :hold | 77.2 ms | 1.0× single, 6.0× CRuby | new |
| One compute run per core at once, gvl: :release | 10.2 ms | 0.13× single, 0.80× CRuby | new |
| One tool-calls run per core at once, gvl: :hold | 6.00 ms | 1.2× single, 8.8× CRuby | new |
| One tool-calls run per core at once, gvl: :release | 9.30 ms | 1.9× single, 13× CRuby | new |

| Row | Measures |
|---|---|
| 10 sessions waiting on a model | memory per session, CPU per second waited |
| 100 sessions waiting on a model | memory per session, CPU per second waited |
| 1000 sessions waiting on a model | memory per session, CPU per second waited |
| One compute run per core at once, gvl: :hold | time for every core's run |
| One compute run per core at once, gvl: :release | time for every core's run |
| One tool-calls run per core at once, gvl: :hold | time for every core's run |
| One tool-calls run per core at once, gvl: :release | time for every core's run |

| Reference | Means |
|---|---|
| threads | As many plain Ruby Threads waiting on the same model |
| single | The same runs one by one on one Thread |
| CRuby | Plain Ruby Threads running the same script |

### Runaway Script

A script that never ends is stopped, while a neighbour on another Thread keeps working.

| Row | Value | Against | Previous |
|---|---|---|---|
| A runaway loop past its timeout | 12.3 ms overshoot | 5.0× kill overshoot | new |
| A memory bomb up to its cap | 911 µs stop | — | new |
| A Code Mode step beside a runaway loop, gvl: :hold | 448 µs step | 1.0× alone step | new |
| A Code Mode step beside a runaway loop, gvl: :release | 432 µs step | 1.0× alone step | new |

| Row | Measures |
|---|---|
| A runaway loop past its timeout | time past the deadline |
| A memory bomb up to its cap | time until it stops |
| A Code Mode step beside a runaway loop, gvl: :hold | time per step |
| A Code Mode step beside a runaway loop, gvl: :release | time per step |

| Reference | Means |
|---|---|
| kill | A spinning child process killed, from the signal to its reaping |
| alone | The same step with no runaway beside it |

## Micro

Each micro row varies one part of a Code Mode step.

| Row | Value | Against | Previous |
|---|---|---|---|
| A Service call | 11.7 µs | 146× method | new |
| A Service yielding to the guest's block | 4.51 µs | 64× yield | new |
| A 1 KiB String as the result | 93.5 µs | 111× MessagePack | new |
| A 32 KiB String as the result | 142 µs | 68× MessagePack | new |
| A 1 MiB less 1 KiB String as the result | 513 µs | 8.5× MessagePack | new |
| Granting an invocation a mount and a network | 15.7 µs | 0.038× none | new |
| Reading a mounted 4 KiB file again | 24.4 µs | 1.2× file | new |
| A TCP connection through a network entry | 90.6 µs | 0.94× socket | new |
| Recording a Code Mode step | 946 ns | 0.0022× unrecorded | new |
| A loop-bound script | 4.83 ms | 6.5× CRuby | new |
| A string-bound script | 345 µs | 4.9× CRuby | new |

| Row | Measures |
|---|---|
| A Service call | time per call |
| A Service yielding to the guest's block | time per yield |
| A 1 KiB String as the result | time per step |
| A 32 KiB String as the result | time per step |
| A 1 MiB less 1 KiB String as the result | time per step |
| Granting an invocation a mount and a network | time added to a step |
| Reading a mounted 4 KiB file again | time per read |
| A TCP connection through a network entry | time per connection |
| Recording a Code Mode step | time added to a step |
| A loop-bound script | time per step |
| A string-bound script | time per step |

| Reference | Means |
|---|---|
| method | A Ruby method call |
| yield | A Ruby method yielding to a block |
| MessagePack | The same String packed and unpacked by MessagePack |
| none | The same step granted nothing |
| file | `File.read` of the same file on the host |
| socket | `Socket.tcp` to the same server, read and closed |
| unrecorded | The same step with `sample_rate: 0` |
| CRuby | CRuby running the same script |

## Release Changes

<!-- whats-changed:begin -->
The maintainer writes this section after reading the results.

| Change | Detail |
|---|---|
| Rows | none described yet |
<!-- whats-changed:end -->
