# kobako Benchmark

This page shows what kobako costs an agent framework choosing a sandbox, measured on one machine.
`rake bench:v2` writes every number to `results.json`, and `rake bench:v2:readme` writes this page from it.

| Section | Answers |
|---|---|
| Environment | Where the numbers come from |
| Reading the Tables | What each column means |
| Headline | What a step, a session, and a runaway script cost |
| Release Changes | What moved since the previous release |

## Environment

The numbers hold only for the machine and versions below.

| Field | Value |
|---|---|
| CPU | Apple M3 Max |
| Cores | 16 |
| OS | Darwin 27.0.0 |
| Ruby | ruby 3.4.7 (2025-10-08 revision 7a5688e2a2) +PRISM [arm64-darwin24] |
| Load average | 4.61 → 3.08 |
| kobako | 0.32.0 (`45326dbd1`) |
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
| One Code Mode step | 425 µs | 4.3× cruby, 0.26× fork | new |

| Row | Measures |
|---|---|
| One Code Mode step | time per step |

| Reference | Means |
|---|---|
| cruby | CRuby running the same script, no isolation |
| fork | The same script in a forked child, process isolation |

### New Session

A new session waits from building its Sandbox to its first step, by what is already cached.

| Row | Value | Against | Previous |
|---|---|---|---|
| First session on the machine | 844 ms | 5.8× spawn | new |
| First session in a process | 3.42 ms | 0.024× spawn | new |
| Another session in the process | 458 µs | 0.0032× spawn | new |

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
| 10 sessions waiting on a model | 421 KiB resident, 3.70 ms cpu | 26× threads resident, 1.2× threads cpu | new |
| 100 sessions waiting on a model | 427 KiB resident, 2.90 ms cpu | 27× threads resident, 0.95× threads cpu | new |
| 1000 sessions waiting on a model | 425 KiB resident, 2.79 ms cpu | 26× threads resident, 1.2× threads cpu | new |
| One compute run per core at once, gvl: :hold | 75.2 ms | 1.0× single, 6.0× cruby | new |
| One compute run per core at once, gvl: :release | 9.36 ms | 0.13× single, 0.77× cruby | new |
| One tool-calls run per core at once, gvl: :hold | 5.46 ms | 1.2× single, 8.3× cruby | new |
| One tool-calls run per core at once, gvl: :release | 9.20 ms | 1.9× single, 14× cruby | new |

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
| cruby | Plain Ruby Threads running the same script |

### Runaway Script

A script that never ends is stopped, while a neighbour on another Thread keeps working.

| Row | Value | Against | Previous |
|---|---|---|---|
| A runaway loop past its timeout | 10.2 ms overshoot | 6.3× kill overshoot | new |
| A memory bomb up to its cap | 895 µs stop | — | new |
| A Code Mode step beside a runaway loop, gvl: :hold | 437 µs step | 1.0× alone step | new |
| A Code Mode step beside a runaway loop, gvl: :release | 441 µs step | 1.0× alone step | new |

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

## Release Changes

<!-- whats-changed:begin -->
The maintainer writes this section after reading the results.

| Change | Detail |
|---|---|
| Rows | none described yet |
<!-- whats-changed:end -->
