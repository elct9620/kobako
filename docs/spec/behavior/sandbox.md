# Sandbox

What a Sandbox is built with, what one invocation leaves for the next, and what a run hands back.

### Scenario groups

A Sandbox is set up once and run many times. So the scenarios fall into three groups. They are what construction fixes, what an invocation may not carry into the next, and what a run hands back.

The isolation half is witnessed on both verbs and on their interleaving. A mechanism that clears state on one entry and not the other passes either single-verb witness.

Captures are read after failures as often as after successes. So the trap paths carry their own scenarios rather than resting on the success ones. A Host App triaging the failure has to read exactly what a run wrote before it was cut short.

### Usage

A run's usage splits its wall time as Linux's rusage and delay accounting do. The cpu time is the time the guest ran, with kobako's work for it. The rest is a pause, and a delay names the resource a pause waited on. A guest's own sleep and the Host App's code are pauses that wait on no resource.

A cpu timeout caps the cpu time alone, as Linux's `RLIMIT_CPU` caps what a process runs. The timeout beside it still caps the whole run, so a wait ends there.

### Raised refusals

Everything that raises is a behavior too. It settles on the class a Host App rescues and where the failure is attributed. The option checks belong to the runtime that performs them and are specified there. The entrypoint, snippet, preload and flag refusals are here, each witnessed at whatever level shows it.

No public surface shows what the registries do internally. That covers how a name is normalized and what order entries keep. So it is pinned by unit tests and is not a behavior.

### Compiled snippets

A Sandbox has its preloaded source compiled once and replays the bytecode afterwards. The compile holds nothing another invocation waits on, so one stuck compile stalls no one else. The compile runs on an instance no script ever touches, so no invocation can reach what later ones replay. A compile that answers nothing leaves the source replaying, so every failed compile ends the same way.

### Output surface

The guest-side output surface is how `IO` and the Kernel writers behave inside the guest. It belongs to the capability gem that implements it. What is here is the host end: which stream bytes land in, where they stop, and what survives a failure.

## Includes

- `test/unit/values/test_sandbox_options.rb`
- `test/unit/catalog/test_services.rb`
- `test/unit/catalog/test_snippets.rb`
- `test/unit/catalog/test_snippets_compile.rb`
- `test/unit/catalog/test_flags.rb`
- `test/e2e/sandbox/test_sandbox.rb`
- `test/e2e/sandbox/test_sandbox_descriptors.rb`
- `test/e2e/sandbox/test_run.rb`
- `test/e2e/sandbox/test_run_as_eval.rb`
- `test/e2e/sandbox/test_execution_verb.rb`
- `test/e2e/sandbox/test_run_preflight.rb`
- `test/e2e/sandbox/test_host_app_errors.rb`
- `test/e2e/test_host_exception.rb`
- `test/e2e/sandbox/test_run_envelope.rb`
- `test/e2e/sandbox/test_value_budget.rb`
- `test/e2e/sandbox/test_preload.rb`
- `test/e2e/sandbox/test_flag.rb`
- `test/e2e/sandbox/test_usage*.rb`
- `test/e2e/sandbox/test_stat.rb`
- `test/e2e/test_caps.rb`
- `test/e2e/test_memory_budget.rb`
- `test/e2e/test_memory_of_reads.rb`
- `test/e2e/test_memory_full_of_garbage.rb`
- `test/e2e/test_memory_out_in_calls.rb`
- `test/e2e/test_open_file_limit.rb`
- `test/e2e/test_descriptors_let_go.rb`
- `test/e2e/test_output_cap.rb`
- `test/e2e/test_reference_memory.rb`
- `test/e2e/test_lifecycle.rb`
- `test/e2e/test_preload*.rb`
- `test/e2e/test_io_streams.rb`
- `test/e2e/test_io_dispatch.rb`
- `test/e2e/sandbox/test_deadline_host_time.rb`
- `test/e2e/sandbox/test_cpu_timeout.rb`
- `test/e2e/sandbox/test_first_run_interrupt.rb`
- `test/e2e/sandbox/test_interrupted_run.rb`
- `test/e2e/sandbox/test_interrupt_in_a_nested_block.rb`
- `test/e2e/sandbox/test_interrupt_as_a_failure_is_read.rb`
- `test/e2e/sandbox/test_service_throw.rb`
- `test/e2e/sandbox/test_yield_past_a_runs_end.rb`
- `test/e2e/sandbox/test_wakeup_during_*.rb`
- `test/e2e/sandbox/test_forked_deadline.rb`
- `test/e2e/sandbox/test_forked_thread.rb`
- `test/e2e/sandbox/test_fork_*.rb`
- `test/e2e/sandbox/test_host_fault.rb`
- `test/e2e/sandbox/test_exhausted_host.rb`
- `test/e2e/sandbox/test_interrupt_outside_run.rb`
- `test/e2e/sandbox/test_trap_during_run.rb`
- `test/e2e/sandbox/test_mn_threads.rb`
- `test/e2e/sandbox/test_raise_during_compute.rb`
- `test/e2e/sandbox/test_gvl_turns*.rb`
- `test/e2e/sandbox/test_idle_guest_threads.rb`
- `test/e2e/sandbox/test_guest_thread*.rb`
- `test/e2e/sandbox/test_run_at_exit.rb`
- `test/e2e/sandbox/test_max_guest_threads.rb`
- `test/e2e/sandbox/test_fiber_scheduler_wait.rb`
- `test/e2e/sandbox/test_fiber_scheduler_descriptors.rb`
- `test/e2e/sandbox/test_run_from_a_finalizer.rb`
- `test/e2e/sandbox/test_run_on_another_fiber.rb`
- `test/e2e/sandbox/test_run_on_a_reused_address.rb`
- `test/e2e/sandbox/test_run_beside_a_fork_wait.rb`
- `test/e2e/sandbox/test_run_inside_a_fork.rb`
- `test/e2e/test_execution.rb`
- `test/e2e/test_outcome_values.rb`
- `test/e2e/test_canonical_boot.rb`
- `test/e2e/test_journeys.rb`
- `test/parity/test_captures.rb`
- `test/parity/test_values.rb`
- `test/parity/test_isolation.rb`
- `test/parity/test_run_snippets.rb`
- `test/parity/test_caps_usage.rb`
- `test/parity/test_seal.rb`
- `test/parity/test_flags.rb`
- `test/unit/values/test_capture.rb`
- `crates/kobako-runtime/src/snapshot.rs`
- `crates/kobako-runtime/src/memcg.rs`
- `crates/kobako-wasmtime/src/trap.rs`
- `crates/kobako-wasmtime/src/limiter.rs`
- `crates/kobako-wasmtime/src/preview2/sockets.rs`
- `crates/kobako/src/sandbox.rs`
- `crates/kobako/src/snippet.rs`
- `crates/kobako/src/catalog.rs`
- `crates/kobako/tests/integration/flags.rs`
- `crates/kobako/tests/integration/snippet_compile.rs`
- `crates/kobako/tests/integration/process.rs`
- `crates/kobako/tests/integration/value_budget.rs`
- `ext/kobako/src/gvl.rs`
- `ext/kobako/src/caller.rs`
- `ext/kobako/src/runtime/bridge.rs`

## `S-001` A Sandbox names the artifact it was built over

| Step | Statement |
| --- | --- |
| Given | no Sandbox |
| When | one is constructed naming no artifact |
| Then | it reports the bundled Guest Binary's path |

## `S-002` The caps a Sandbox was given are the caps it reports

| Step | Statement |
| --- | --- |
| Given | no Sandbox |
| When | one is constructed with each cap set |
| Then | each cap reader answers the value it was given |

## `S-003` The scheduling mode a Sandbox was given is the mode it reports

| Step | Statement |
| --- | --- |
| Given | no Sandbox |
| When | one is constructed with a scheduling mode |
| Then | its mode reader answers that mode |

## `S-004` Every cap has a value nobody has to supply

| Step | Statement |
| --- | --- |
| Given | Sandbox options carrying no caps |
| When | the caps are read |
| Then | each answers its default |

## `S-005` A cap set to nothing is a cap that does not bound

| Step | Statement |
| --- | --- |
| Given | Sandbox options carrying nothing for each cap |
| When | the caps are read |
| Then | each answers as unbounded rather than as its default |

## `S-006` A cap given a value keeps it

| Step | Statement |
| --- | --- |
| Given | Sandbox options carrying a value for each cap |
| When | the caps are read |
| Then | each answers the value it was given |

## `S-007` A whole-number deadline is still a deadline in seconds

| Step | Statement |
| --- | --- |
| Given | Sandbox options carrying a deadline written as a whole number |
| When | the deadline is read |
| Then | it answers the same quantity as a fraction |

## `S-008` The memory budget is per invocation, not per Sandbox

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose memory cap is smaller than two allocations together |
| When | two invocations each allocate within the cap in turn |
| Then | both complete |

## `S-009` Disabling a cap is not requesting its default

| Step | Statement |
| --- | --- |
| Given | a Sandbox constructed with every cap set to nothing |
| When | an invocation runs past what the defaults would have allowed |
| Then | it completes |

## `S-010` A deadline reached is not a Sandbox spent

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation was cut short by its deadline |
| When | a later invocation evaluates ordinary guest source |
| Then | it answers its value |

## `S-011` A memory budget reached is not a Sandbox spent

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation was cut short by its memory budget |
| When | a later invocation evaluates ordinary guest source |
| Then | it answers its value |

## `S-012` Setup is paid once and serves every run

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service bound before its first invocation |
| When | several invocations in turn call that Service |
| Then | each reaches it |

## `S-013` What one evaluation writes to a guest global, the next cannot read

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose evaluation set a guest global |
| When | a later evaluation reads that global at entry |
| Then | it reads nothing |

## `S-014` The entrypoint verb leaks no more than the evaluation verb

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose entrypoint run set a guest global |
| When | a later entrypoint run reads that global at entry |
| Then | it reads nothing |

## `S-015` Interleaving the two verbs interleaves no state

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint |
| When | evaluations and entrypoint runs alternate on it |
| Then | each observes only its own state |

## `S-016` Both frontends leave the same nothing behind

| Step | Statement |
| --- | --- |
| Given | a scenario whose first invocation defines a global, a constant and a reopened core method |
| When | both frontends run it and a second invocation reads all three |
| Then | they observe the same absences |

## `S-017` A failure is confined to the Sandbox that had it

| Step | Statement |
| --- | --- |
| Given | one Sandbox whose invocation failed |
| When | a separate Sandbox runs the same kind of work |
| Then | it completes |

## `S-018` The declared path set is fixed at the seal

| Step | Statement |
| --- | --- |
| Given | a registry sealed with a set of bound paths |
| Given | a path bound after the seal |
| When | the declared path set is read |
| Then | the later path is absent from it |

## `S-019` Before the seal the set still grows

| Step | Statement |
| --- | --- |
| Given | an unsealed registry |
| When | a path is bound and the declared path set is read |
| Then | the new path is present in it |

## `S-020` The set is ordered by when each path was bound

| Step | Statement |
| --- | --- |
| Given | a registry with several paths bound in turn |
| When | the declared path set is read |
| Then | the paths appear in the order they were bound |

## `S-021` A Sandbox that binds nothing declares nothing

| Step | Statement |
| --- | --- |
| Given | a registry with nothing bound |
| When | the declared path set is read |
| Then | it is empty |

## `S-022` A run that wrote nothing carries nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an invocation that writes to neither standard output nor standard error completes |
| Then | both captures are empty |

## `S-023` What was written and what was returned are read separately

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an invocation both writes output and returns a value |
| Then | the capture and the value are each readable in full |

## `S-024` Output past the cap is marked as cut, not silently short

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a standard-output cap |
| When | an invocation writes past it |
| Then | the standard-output truncation predicate is true |

## `S-025` A truncation mark belongs to the run that earned it

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation truncated its standard output |
| When | a later invocation writes within the cap |
| Then | its truncation predicate is false |

## `S-026` A trap does not carry its output into the next run

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation wrote output and then trapped |
| When | a later invocation writes its own output |
| Then | the capture holds only what the later invocation wrote |

## `S-027` Each run's capture is its own

| Step | Statement |
| --- | --- |
| Given | a Sandbox that has written output on an earlier invocation |
| When | a later invocation writes different output |
| Then | the capture holds only what the later invocation wrote |

## `S-028` Standard error is a stream of its own

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | guest code writes to the error stream |
| Then | the bytes appear in the error capture |

## `S-029` A warning goes to standard error

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | guest code issues a warning |
| Then | the bytes appear in the error capture |

## `S-030` The guest may point standard output at standard error

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose guest code pointed its output stream at the error stream |
| When | guest code writes to the output stream afterward |
| Then | the bytes appear in the error capture |

## `S-031` A redirected stream is redirected for one run only

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation pointed its output stream elsewhere |
| When | a later invocation writes to the output stream |
| Then | the bytes appear in the output capture |

## `S-032` Standard error is capped like standard output

| Step | Statement |
| --- | --- |
| Given | a Sandbox with an error-output cap |
| When | an invocation writes past it |
| Then | the error truncation predicate is true |

## `S-033` An uncapped stream keeps what a capped one would have cut

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose standard-output cap is unset |
| When | an invocation writes past what the default cap would have allowed |
| Then | the capture holds every byte written |

## `S-034` Both frontends separate standard output and standard error the same way

| Step | Statement |
| --- | --- |
| Given | a scenario writing to both standard output and standard error |
| When | both frontends run it |
| Then | they observe the same two captures |

## `S-035` Both frontends cut at the same place

| Step | Statement |
| --- | --- |
| Given | a scenario writing past a stream's cap |
| When | both frontends run it |
| Then | they observe the same capture and truncation mark |

## `S-036` A deadline does not take back what was already written

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation wrote to standard output and then reached its deadline |
| When | the capture is read off the raised error's Execution |
| Then | it holds what was written before the deadline |

## `S-037` Standard error survives a deadline

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation wrote to the error stream and then reached its deadline |
| When | the capture is read off the raised error's Execution |
| Then | it holds what was written before the deadline |

## `S-038` A truncation mark survives a deadline

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation truncated its output and then reached its deadline |
| When | the truncation predicate is read off the raised error's Execution |
| Then | it is true |

## `S-039` A memory budget does not take back what was already written

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation wrote to standard output and then exceeded its memory budget |
| When | the capture is read off the raised error's Execution |
| Then | it holds what was written before the budget was reached |

## `S-040` The last expression is the answer

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation whose last expression computes a value completes |
| Then | the invocation answers that value |

## `S-041` Both frontends carry the same values out of an evaluation

| Step | Statement |
| --- | --- |
| Given | a scenario evaluating each shape the wire carries |
| When | both frontends run it |
| Then | they observe the same values |

## `S-042` Both frontends carry the same values out of a Service

| Step | Statement |
| --- | --- |
| Given | a scenario whose Service returns each shape the wire carries |
| When | both frontends run it |
| Then | they observe the same values |

## `S-043` A value sent to the guest and returned comes back unchanged on both

| Step | Statement |
| --- | --- |
| Given | a scenario passing each shape through the guest and back |
| When | both frontends run it |
| Then | they observe the same values |

## `S-044` A value the wire cannot carry is refused the same way on both

| Step | Statement |
| --- | --- |
| Given | a scenario whose evaluation returns a value with no wire representation |
| When | both frontends run it |
| Then | they refuse it the same way |

## `S-045` An entrypoint is called and its answer comes back

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint that takes no arguments |
| When | that entrypoint is run |
| Then | the invocation answers what the entrypoint returned |

## `S-046` Positional arguments reach the entrypoint

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint that reads its positional arguments |
| When | that entrypoint is run with positional arguments |
| Then | the invocation answers a value computed from them |

## `S-047` Keyword arguments reach the entrypoint as a trailing Hash

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint that reads a trailing Hash |
| When | that entrypoint is run with keyword arguments |
| Then | the invocation answers a value computed from them |

## `S-048` An entrypoint is named the same whether written as text or as a symbol

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint |
| When | it is run with its name given as text |
| Then | the invocation answers what the entrypoint returned |

## `S-049` Snippets are in place before the entrypoint is looked for

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose preloaded snippet defines the entrypoint |
| When | that entrypoint is run |
| Then | the invocation answers what it returned |

## `S-050` Both frontends run an entrypoint the same way

| Step | Statement |
| --- | --- |
| Given | a scenario running a preloaded entrypoint |
| When | both frontends run it |
| Then | they observe the same value |

## `S-051` Preloading chains

| Step | Statement |
| --- | --- |
| Given | a Sandbox before its first invocation |
| When | a snippet is preloaded onto it |
| Then | the preload answers the Sandbox |

## `S-052` A preloaded snippet is there when the guest looks

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded snippet that defines a constant |
| When | an evaluation names that constant |
| Then | it resolves |

## `S-053` A snippet replays for every invocation, not just the first

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded snippet that defines a constant |
| Given | one invocation already completed |
| When | a later evaluation names that constant |
| Then | it resolves |

## `S-054` Snippets replay in the order they were preloaded

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying several preloaded snippets whose effects depend on that order |
| When | an evaluation observes the result |
| Then | it reflects the order they were preloaded in |

## `S-055` Bytecode is a snippet as readily as source

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded bytecode snippet that defines a constant |
| When | an evaluation names that constant |
| Then | it resolves |

## `S-056` A bytecode snippet replays for every invocation

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded bytecode snippet |
| Given | one invocation already completed |
| When | a later evaluation names the constant it defines |
| Then | it resolves |

## `S-057` Bytecode without a name still carries its effects

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying preloaded bytecode compiled without debug information |
| When | an evaluation names the constant it defines |
| Then | it resolves |

## `S-058` A run reports the time it spent

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation completes and its usage is read |
| Then | the wall time is above zero |

## `S-059` The entrypoint verb reports the time it spent

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint |
| When | that entrypoint runs and the usage is read |
| Then | the wall time is above zero |

## `S-060` A run reports the memory it took

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation that allocates completes and its usage is read |
| Then | the memory peak is above the no-allocation baseline |

## `S-061` A run cut short still reports what it spent

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation reached its deadline |
| When | the usage is read off the raised error's Execution |
| Then | the wall time is above zero |

## `S-062` A refused growth never raises the reported peak past the budget

| Attribute | Value |
| --- | --- |
| relates | `S-209` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation exceeded its memory budget |
| When | the usage is read off the raised error's Execution |
| Then | the memory peak is at or below the configured budget |

## `S-063` Both frontends report usage after a run that succeeded

| Step | Statement |
| --- | --- |
| Given | a scenario whose invocation completes |
| When | both frontends run it and read the usage |
| Then | both carry a usage record |

## `S-064` A run hands back one frozen object carrying everything it produced

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation that writes output and returns a value completes |
| Then | the returned Execution is frozen and carries both |

## `S-065` A failed run hands the same object back through its error

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation failed |
| When | the raised error's Execution is read |
| Then | it carries the observables the failed run produced |

## `S-066` A value that is nothing and a run that failed are told apart

| Step | Statement |
| --- | --- |
| Given | one Execution from a run whose value was legitimately nothing, and one from a failed run |
| When | each is asked whether it failed |
| Then | only the failed one says so |

## `S-067` A trapped run says it failed

| Step | Statement |
| --- | --- |
| Given | an Execution from a run cut short by a trap |
| When | it is asked whether it failed |
| Then | it says so |

## `S-068` A failure before any run produces no Execution to carry

| Step | Statement |
| --- | --- |
| Given | a Sandbox given an input refused before the guest runs |
| When | the raised error is asked for its Execution |
| Then | there is none |

## `S-069` A run the guest failed still reports what it spent

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation raised from guest code |
| When | the usage is read off the raised error's Execution |
| Then | the wall time is above zero |

## `S-070` A run a Service failed still reports what it spent

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation raised from a bound Service |
| When | the usage is read off the raised error's Execution |
| Then | the wall time is above zero |

## `S-071` A returned value keeps its zero bytes

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation returns a String carrying a zero byte |
| Then | the host receives every byte including the zero |

## `S-072` A raised message keeps its zero bytes

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation raises with a message carrying a zero byte |
| Then | the raised error carries that message whole |

## `S-073` A value too deep or circular to encode fails cleanly

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation returns a value nested past the encoder's bound or referring to itself |
| Then | it fails as a Sandbox failure rather than the invocation trapping |

## `S-074` Nesting within the bound crosses whole

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation returns a value nested to the encoder's bound |
| Then | the host receives the structure unchanged |

## `S-075` A Float crosses at full precision

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation returns a Float needing every bit of its payload |
| Then | the host receives it with every bit intact |

## `S-076` An Integer crosses as an Integer

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation returns an Integer |
| Then | the host receives it as a whole number |

## `S-077` A guest Array arrives as an Array

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation returns an Array of mixed element types |
| Then | the host receives an Array with each element's type preserved |

## `S-078` A guest Hash arrives as a Hash, keys distinguished

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation returns a Hash keyed by both Symbols and Strings |
| Then | the host receives a map keeping that distinction |

## `S-079` An empty Array is an empty Array

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation returns an empty Array |
| Then | the host receives an empty Array |

## `S-080` An empty Hash is an empty Hash

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation returns an empty Hash |
| Then | the host receives an empty map |

## `S-081` An entrypoint that is there but cannot be called

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose preloaded snippet defines the entrypoint constant as a plain value |
| When | the entrypoint verb names that constant |
| Then | it fails as a Sandbox failure saying it does not respond to the call |

## `S-082` Both frontends attribute an entrypoint fault the same way

| Step | Statement |
| --- | --- |
| Given | a scenario running an entrypoint that is missing and one that cannot be called |
| When | both frontends run it |
| Then | they observe the same failures |

## `S-083` A snippet that will not compile is still accepted

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | a preload is given source that does not compile |
| Then | the preload answers its Sandbox |

## `S-084` A snippet's compile failure surfaces on the invocation that replays it

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding a preloaded snippet that does not compile |
| When | the first invocation runs |
| Then | it fails as a Sandbox failure carrying the guest's syntax error |

## `S-085` A snippet name that is not a constant name

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a snippet is registered under a name that is not a constant name |
| Then | the refusal names the constraint |

## `S-086` A snippet name already taken

| Step | Statement |
| --- | --- |
| Given | a snippet table holding a snippet under a name |
| When | another snippet is registered under that same name |
| Then | the refusal says the name is already preloaded |

## `S-087` A preload after the snippet table is sealed

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose first invocation has begun |
| When | a preload runs |
| Then | the refusal names the first invocation |

## `S-088` A snippet that raises at replay is attributed to the snippet

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding a preloaded snippet whose top-level expression raises |
| When | the first invocation runs |
| Then | the failure's backtrace names the snippet |

## `S-089` Bytecode that will not load is a structural failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding preloaded bytecode whose body is corrupt |
| When | the first invocation runs |
| Then | it fails as a bytecode failure |

## `S-090` Bytecode that loads and then raises is not one

| Attribute | Value |
| --- | --- |
| relates | `S-089` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding preloaded bytecode whose top-level expression raises any class, `ScriptError` itself included |
| When | the first invocation runs |
| Then | the failure carries the guest's own exception class |

## `S-091` Both frontends attribute a snippet fault the same way

| Step | Statement |
| --- | --- |
| Given | a scenario preloading a snippet that will not compile and one that raises at replay |
| When | both frontends run it |
| Then | they observe the same failures |

## `S-092` An entrypoint named as something that is not a name

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the entrypoint verb is given a target that is neither a name nor text |
| Then | the refusal names the two forms it takes |

## `S-093` An entrypoint name that is not a constant name

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the entrypoint verb is given a target that is not a constant name |
| Then | the refusal names the constraint |

## `S-094` An entrypoint is one name, not a path

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the entrypoint verb is given a target spelling a nested constant |
| Then | the refusal names the constraint |

## `S-095` A capability reference among a run's arguments

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the entrypoint verb carries a capability reference in its positional arguments |
| Then | the refusal names the reference |

## `S-096` A capability reference among a run's keyword values

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the entrypoint verb carries a capability reference in a keyword value |
| Then | the refusal names the reference |

## `S-097` A keyword key that is not a Symbol

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the entrypoint verb carries a keyword key that is not a name |
| Then | the refusal names the constraint |

## `S-098` A guest that cannot reserve the run's envelope

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose guest allocator traps for want of room |
| When | the entrypoint verb reserves the invocation envelope |
| Then | it fails as a trap carrying the allocator's own fault |

## `S-099` Both frontends refuse a registration that arrives after the seal

| Step | Statement |
| --- | --- |
| Given | a scenario whose first invocation seals the registration tables |
| Given | a binding attempted after that invocation |
| When | both frontends run it |
| Then | they observe the same refusal |

## `S-100` A capture of nothing carries no bytes

| Step | Statement |
| --- | --- |
| Given | a stream nothing was written to, under a cap |
| When | its capture's bytes are read |
| Then | they are empty |

## `S-101` A capture of nothing is not marked truncated

| Step | Statement |
| --- | --- |
| Given | a stream nothing was written to, under a cap |
| When | its capture's truncation mark is read |
| Then | it is not set |

## `S-103` A capture answers the bytes and the mark it was made with

| Step | Statement |
| --- | --- |
| Given | a capture made from bytes and a truncation mark |
| When | both are read |
| Then | each answers what it was made with |

## `S-104` A capture is frozen

| Step | Statement |
| --- | --- |
| Given | a capture made from bytes and a truncation mark |
| When | it is asked whether it is frozen |
| Then | it is |

## `S-105` Captured bytes that are text arrive as text

| Step | Statement |
| --- | --- |
| Given | a capture made from binary bytes that are valid UTF-8 |
| When | its bytes are read |
| Then | they carry the same content as UTF-8 |

## `S-106` Captured bytes that are not text still arrive

| Step | Statement |
| --- | --- |
| Given | a capture made from binary bytes that are not valid UTF-8 |
| When | its bytes are read |
| Then | they carry the same content as binary rather than raising |

## `S-107` Making a capture leaves the bytes it was given alone

| Step | Statement |
| --- | --- |
| Given | binary bytes held by the caller |
| When | a capture is made from them |
| Then | the caller's bytes are unchanged |

## `S-108` A capped stream is given room for exactly its cap

| Step | Statement |
| --- | --- |
| Given | a stream with a cap |
| When | its room is sized |
| Then | it is the cap, so the write a truncation marks is the one that raises in the guest |

## `S-109` A stream with no cap is given unbounded room

| Step | Statement |
| --- | --- |
| Given | a stream with no cap |
| When | its room is sized |
| Then | it is unbounded |

## `S-111` Output within the cap is kept whole and unmarked

| Step | Statement |
| --- | --- |
| Given | a run that wrote fewer bytes than its cap |
| When | the capture is taken |
| Then | every byte is there and no mark is set |

## `S-112` Output filling the cap exactly is kept whole and unmarked

| Step | Statement |
| --- | --- |
| Given | a run that wrote exactly as many bytes as its cap |
| When | the capture is taken |
| Then | every byte is there and no mark is set |

## `S-113` What a Guest Binary declares takes none of the memory budget

| Attribute | Value |
| --- | --- |
| relates | `S-008` |

| Step | Statement |
| --- | --- |
| Given | a Guest Binary declaring a memory and a table larger than a Sandbox's memory cap |
| When | a script runs |
| Then | it fails past instantiation, not as `Kobako::MemoryLimitError`. The first page of the heap the engine collects is counted as declared |

## `S-114` Growth within the budget is allowed

| Step | Statement |
| --- | --- |
| Given | an invocation under way with a memory budget |
| When | the guest grows its memory by less than the budget |
| Then | the growth is allowed |

## `S-115` The memory reported is the highest the invocation reached

| Step | Statement |
| --- | --- |
| Given | an invocation whose memory grew and then grew by less |
| When | the figure is read |
| Then | it is the highest the invocation reached, not the last |

## `S-116` Nothing is reported before anything has grown

| Step | Statement |
| --- | --- |
| Given | an invocation whose memory has not grown |
| When | the figure is read |
| Then | it is nothing |

## `S-117` The figure is reset for each invocation

| Step | Statement |
| --- | --- |
| Given | an invocation that grew its memory |
| When | the next invocation begins |
| Then | the figure it starts from is nothing |

## `S-118` A run with no budget still reports what it took

| Step | Statement |
| --- | --- |
| Given | an invocation with no memory budget |
| When | the guest grows its memory and the figure is read |
| Then | it is what the invocation took |

## `S-119` A run with no deadline is not cut short by the clock the engine keeps

| Step | Statement |
| --- | --- |
| Given | an engine whose clock has already moved |
| When | a run with no deadline begins |
| Then | it is not cut short |

## `S-120` Bytecode preloads stay unnamed and may repeat

| Step | Statement |
| --- | --- |
| Given | a Sandbox preloading bytecode more than once |
| When | the preloads are read back |
| Then | each is there under no name of its own |

## `S-121` Growth past the budget is stopped as the budget's own failure

| Step | Statement |
| --- | --- |
| Given | an invocation under way with a memory budget |
| When | the guest grows its memory past it |
| Then | the growth is refused as the budget's own failure |

## `S-124` A sealed registry refuses what arrives after

| Step | Statement |
| --- | --- |
| Given | a registry that has sealed |
| When | a registration is attempted afterward |
| Then | it is refused |

## `S-125` A snippet's compile failure says where the parse stopped

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding a preloaded snippet that does not compile |
| When | the first invocation runs |
| Then | the failure's message names the snippet and the line and column the parse stopped at |

## `S-127` Both frontends attribute bytecode that will not load the same way

| Step | Statement |
| --- | --- |
| Given | a scenario preloading bytecode written for another format version |
| Given | a scenario preloading bytecode whose body is corrupt |
| When | both frontends run each |
| Then | they observe the same failures |

## `S-128` A deadline is not reached early

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a deadline |
| When | an invocation loops until it is cut short and its usage is read off the raised error's Execution |
| Then | the wall time is at least the deadline |

## `S-129` Evaluated source answers to the name `(eval)`

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | source that fails to parse is evaluated |
| Then | the failure's message names the source as `(eval)` |

## `S-130` Source that is not text is refused before the guest runs

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation is given source that is not text |
| Then | it raises `TypeError` saying the source must be text, as CRuby's `eval` does |

## `S-131` Output past the cap keeps exactly what fit

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a standard-output cap |
| When | an invocation writes past it |
| Then | the capture holds exactly the leading bytes that fit, with nothing appended |

## `S-132` Error output past its cap keeps exactly what fit

| Step | Statement |
| --- | --- |
| Given | a Sandbox with an error-output cap |
| When | an invocation writes past it |
| Then | the error capture holds exactly the leading bytes that fit, with nothing appended |

## `S-133` A write past an output cap raises in the guest

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a standard-output cap |
| When | an invocation writes past it |
| Then | the write raises `Errno::EPIPE`, as CRuby's write to a pipe no one reads does. A script may rescue it and go on |

## `S-134` A trap is not a truncation

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation wrote within its standard-output cap and then reached its deadline |
| When | the truncation mark is read off the raised error's Execution |
| Then | it is not set |

## `S-135` A value the wire cannot carry fails the evaluation

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation's last expression is an object with no wire representation |
| Then | it fails as a Sandbox failure naming the type it cannot represent |

## `S-136` Usage reports time in fractional seconds

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation completes and its usage is read |
| Then | the wall time is a fractional number of seconds |

## `S-137` Usage reports memory in whole bytes

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation completes and its usage is read |
| Then | the memory peak is a whole number of bytes |

## `S-138` A failed run carries no value

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation failed |
| When | the value is read off the raised error's Execution |
| Then | it is nothing |

## `S-139` An entrypoint run without keywords is not handed an empty Hash

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint that accepts exactly two positional arguments |
| When | it is run with two positional arguments and no keywords |
| Then | the invocation answers a value computed from them |

## `S-140` A `Proc` and a class are entrypoints alike

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying one preloaded entrypoint written as a `Proc` and one written as a class answering `call` |
| When | each is run |
| Then | each invocation answers what its entrypoint returned |

## `S-141` A snippet name that is neither a name nor text

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a snippet is registered under a name that is neither a name nor text |
| Then | the refusal names the two forms it takes |

## `S-142` Snippet source that is not text

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a source snippet is registered with source that is not text |
| Then | the refusal names the constraint |

## `S-143` Bytecode that is not bytes

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a bytecode snippet is registered with something other than bytes |
| Then | the refusal names the constraint |

## `S-144` A preload naming neither form

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a snippet is registered with neither source nor bytecode |
| Then | it is refused |

## `S-145` Bytecode is not combined with source

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a snippet is registered with both bytecode and source |
| Then | the refusal says the two forms do not combine |

## `S-146` Bytecode takes no name of its own

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a bytecode snippet is registered together with a name |
| Then | the refusal says a name does not combine with bytecode |

## `S-147` Preloading takes the source as it stood

| Step | Statement |
| --- | --- |
| Given | source text held by the caller |
| When | a snippet is registered from it and the caller then alters that text |
| Then | the table still holds the source as registered |

## `S-148` Bytecode written for another format version is a structural failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding preloaded bytecode stamped with a format version the guest does not read |
| When | the first invocation runs |
| Then | it fails as a bytecode failure |

## `S-149` A deadline still fires under the strongest profile

| Step | Statement |
| --- | --- |
| Given | a Sandbox at the strongest profile with a deadline |
| When | guest code loops without end |
| Then | the deadline cuts it short |

## `S-150` An entrypoint that raises fails as the guest's failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint whose call raises |
| When | that entrypoint is run |
| Then | it fails as a Sandbox failure carrying the raised message |

## `S-151` An entrypoint that is not there

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding no constant of the name asked for |
| When | the entrypoint verb names it |
| Then | it fails as an unresolved entrypoint |

## `S-152` The correction offers only what the snippets defined

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose preloaded snippets define constants |
| Given | Services bound at single- and multi-segment paths |
| When | the entrypoint verb names a constant that is not there |
| Then | the names the failure offers are exactly those the snippets defined |

## `S-153` A dispatch leaves no bytes on either capture

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service |
| When | guest code writes to both standard output and standard error around a call to it |
| Then | each capture holds exactly what guest code wrote |

## `S-154` A failed invocation leaves nothing for the next entry

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocation wrote guest state and then failed |
| When | the next invocation reads that state |
| Then | it is gone, as after a successful invocation |

## `S-155` Bytecode frames carry the filename its compiler embedded

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a preloaded bytecode snippet that raises, compiled with debug information |
| When | an invocation replays it |
| Then | the backtrace names the filename the compiler embedded |

## `S-156` A snippet that never loaded fails with an empty backtrace

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a preloaded snippet that will not compile, names another bytecode format version, or has a corrupt body |
| When | an invocation replays it |
| Then | the failure carries an empty backtrace |

## `S-157` A structural bytecode failure repeats unchanged

| Step | Statement |
| --- | --- |
| Given | a Sandbox with preloaded bytecode that fails its structural check |
| When | two invocations replay it |
| Then | both fail the same way |

## `S-158` Bytecode without debug information keeps its failure's class, message and origin

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a preloaded bytecode snippet that raises, compiled without debug information |
| When | an invocation replays it |
| Then | the failure keeps its class, message and origin |

## `S-159` An evaluation failure names its source as `(eval)`

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | evaluated source raises |
| Then | the backtrace names that source as `(eval)` |

## `S-160` An entrypoint failure ends on the entrypoint's snippet

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose preloaded entrypoint raises |
| When | the entrypoint verb runs it |
| Then | the backtrace carries no `(eval)` frame and its last frame names the entrypoint's snippet |

## `S-161` The caps bound an entrypoint run as they bound an evaluation

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a deadline and a memory budget and an entrypoint that exceeds one |
| When | the entrypoint verb runs it |
| Then | it fails with the cap's own failure |

## `S-162` An entrypoint run captures standard output and standard error

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose entrypoint writes to both standard output and standard error |
| When | the entrypoint verb runs it |
| Then | each capture holds what was written to it |

## `S-163` A module or an instance answering call is an entrypoint

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose entrypoint is a module, or an instance, answering `call` |
| When | the entrypoint verb runs it |
| Then | it answers what its `call` returned |

## `S-164` An entrypoint run as the first invocation seals registration

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose first invocation was an entrypoint run |
| When | a Service is bound |
| Then | the bind is refused |

## `S-165` An entrypoint answer the wire cannot carry is a Sandbox failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose entrypoint returns a value with no wire representation |
| When | the entrypoint verb runs it |
| Then | it fails as a Sandbox failure |

## `S-166` Source with no expression answers nothing

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | empty source is evaluated |
| Then | the value is nil |

## `S-167` A refused late preload leaves the sealed table replaying

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a preloaded snippet whose first invocation has run |
| When | another snippet is preloaded and refused |
| Then | the earlier snippet still replays unchanged |

## `S-168` Bound Service names are in place when snippets replay

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service and a preloaded snippet calling it at its top level |
| When | an invocation replays the snippet |
| Then | the call reaches the Service |

## `S-169` The deadline never interrupts host code

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service runs past the deadline |
| When | guest code calls it |
| Then | the Service completes |

## `S-170` A Service's time counts against the deadline

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service runs past the deadline |
| When | guest code calls it and has nothing left to run |
| Then | the run is cut short once control returns to the guest |

## `S-171` An object held by reference costs the guest only the reference

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose memory budget is smaller than the host objects a Service hands out |
| When | guest code holds references to them all |
| Then | the invocation completes within the budget |

## `S-172` Constructing a Sandbox runs no guest code

| Attribute | Value |
| --- | --- |
| unverifiable | guest code that never ran leaves nothing to observe |

| Step | Statement |
| --- | --- |
| Given | no Sandbox |
| When | one is constructed |
| Then | no guest code runs until its first invocation |

## `S-173` An answer the budget cannot hold ends the invocation at the budget

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose memory budget is smaller than a value its Service answers |
| When | guest code calls that Service |
| Then | the invocation fails as the budget's own trap |

## `S-174` Source tagged as bytes is still preloaded as text

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a source snippet is registered from text tagged as binary |
| Then | the table holds it as text |

## `S-175` An entrypoint name too long to be a symbol is refused before the run

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the entrypoint verb is given a constant name longer than the interpreter can hold as a symbol |
| Then | the refusal names the constraint |

## `S-176` Bytecode without debug information leaves its frames out of the backtrace

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a preloaded bytecode snippet that raises, compiled without debug information |
| When | an invocation replays it |
| Then | the backtrace carries none of the snippet's frames |

## `S-177` A registry seals only once

| Step | Statement |
| --- | --- |
| Given | a registry that has sealed |
| When | it is sealed again |
| Then | it answers the catalog its first seal answered |

## `S-179` A Service's time counts in the wall time a run reports

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service takes a measurable time |
| When | guest code calls it |
| Then | the wall time the run reports includes that time |

## `S-180` Setting a flag chains

| Step | Statement |
| --- | --- |
| Given | a Sandbox before its first invocation |
| When | a flag is set on it |
| Then | the call answers the Sandbox |

## `S-181` A flag after the Sandbox is sealed is refused

| Attribute | Value |
| --- | --- |
| relates | `S-087` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose first invocation has begun |
| When | a flag is set |
| Then | the refusal names the first invocation |

## `S-182` A flag name set twice is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox that has set a flag |
| When | a flag of the same name is set again |
| Then | it is refused |

## `S-183` A critical flag the Guest Binary does not recognise fails each invocation

| Attribute | Value |
| --- | --- |
| refines | `MR-017` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox that set a critical flag its Guest Binary does not recognise |
| When | an invocation runs |
| Then | it raises the unsupported-flag failure naming the flag, and no script has run |

## `S-184` An advisory flag the Guest Binary does not recognise is skipped

| Attribute | Value |
| --- | --- |
| refines | `MR-018` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox that set an advisory flag its Guest Binary does not recognise |
| When | an invocation runs |
| Then | it answers as it would without the flag |

## `S-185` A flag name or value of the wrong kind is refused

| Step | Statement |
| --- | --- |
| Given | a flag whose name is neither a Symbol nor a String, or whose value is not a String |
| When | it is set |
| Then | it is refused |

## `S-186` Preloaded source is compiled once and then replayed as bytecode

| Attribute | Value |
| --- | --- |
| relates | `S-053`, `S-055`, `S-012` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with preloaded source whose guest answers its bytecode |
| When | the Sandbox is invoked several times |
| Then | the source is compiled once and every invocation after the compile replays the bytecode in its place |

## `S-187` Source the guest compiled nothing for keeps replaying

| Attribute | Value |
| --- | --- |
| refines | `S-186` |
| relates | `S-084` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with preloaded source whose guest compiles none of it |
| When | the Sandbox is invoked several times |
| Then | the source replays on every invocation and no second compile is tried |

## `S-188` The default Guest Binary compiles preloaded source

| Attribute | Value |
| --- | --- |
| relates | `S-186`, `MR-024` |

| Step | Statement |
| --- | --- |
| Given | preloaded source on the default Guest Binary |
| When | it is compiled |
| Then | one bytecode comes back for each snippet |

## `S-189` Compiling counts against no invocation

| Attribute | Value |
| --- | --- |
| relates | `S-186`, `S-060` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with preloaded source |
| When | its first and a later evaluation each report their memory |
| Then | both report the same peak |

## `S-190` Preloaded source that raises keeps its class once compiled

| Attribute | Value |
| --- | --- |
| refines | `S-186` |
| relates | `S-090` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with preloaded source whose top-level expression raises `ScriptError` itself |
| When | the first invocation runs |
| Then | the failure carries `ScriptError`, not a bytecode failure |

## `S-191` A snippet runs on the script's own top-level self

| Attribute | Value |
| --- | --- |
| refines | `S-052` |
| relates | `S-186` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded snippet that sets an instance variable at its top level |
| When | an evaluation reads that instance variable at its top level |
| Then | it reads the value the snippet set |

## `S-192` A compile cut short by a cap leaves the source replaying

| Attribute | Value |
| --- | --- |
| refines | `S-187` |
| relates | `S-008`, `S-010` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with preloaded source whose guest compiles past its deadline or memory budget |
| When | the Sandbox is invoked |
| Then | the compile is stopped at that cap and the invocation runs on the source |

## `S-193` Compiling spends none of the first invocation's deadline

| Attribute | Value |
| --- | --- |
| refines | `S-189` |
| relates | `S-192` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with preloaded source whose guest compiles until its deadline |
| When | the first evaluation runs |
| Then | it completes and reports a wall time below that deadline |

## `S-194` A snippet name too long to be a symbol is refused at registration

| Attribute | Value |
| --- | --- |
| refines | `S-085` |
| relates | `S-175` |

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a snippet is registered under a name too long to be a symbol |
| Then | the refusal names the constraint |

## `S-195` A compile that fails outright leaves the source replaying

| Attribute | Value |
| --- | --- |
| refines | `S-187` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with preloaded source whose engine fails the compile outright |
| When | the Sandbox is invoked twice |
| Then | the first invocation fails with that failure and the second runs on the source |

## `S-196` An unmet dependency is refused before any compile

| Attribute | Value |
| --- | --- |
| refines | `S-186` |
| relates | `EX-029` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with preloaded source holding an Extension whose dependency nothing installed |
| When | the first invocation begins |
| Then | it is refused without asking the engine to compile |

## `S-197` Snippet source whose bytes are not UTF-8 is refused at registration

| Attribute | Value |
| --- | --- |
| refines | `S-142` |

| Step | Statement |
| --- | --- |
| Given | a snippet table |
| When | a source snippet is registered with a String whose bytes are not UTF-8 |
| Then | the refusal names the constraint |

## `S-198` A flag whose name or value is not UTF-8 is refused when set

| Attribute | Value |
| --- | --- |
| refines | `S-185` |

| Step | Statement |
| --- | --- |
| Given | a flag whose name or value is a String whose bytes are not UTF-8 |
| When | it is set |
| Then | the refusal names the constraint |

## `S-199` Bytecode the Preamble could not carry leaves the source replaying

| Attribute | Value |
| --- | --- |
| refines | `S-187` |
| relates | `S-192` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose preloaded source fits the Preamble but whose bytecode would not |
| When | the Sandbox is invoked |
| Then | the invocation runs on the source |

## `S-200` An open past the open-file cap raises and the script goes on

| Attribute | Value |
| --- | --- |
| relates | `S-004`, `MT-007` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose open-file cap a script reaches with the files it holds open |
| When | the script opens one file more |
| Then | that open raises `Errno::EIO`, and the script goes on. WASI 0.2 names no code for EMFILE, so it answers `io`, as wasmtime-wasi does |

## `S-201` Every open descriptor counts toward the open-file cap

| Attribute | Value |
| --- | --- |
| refines | `S-200` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with one Mount whose open-file cap is one above the three standard descriptors and that Mount |
| When | the script opens two files beneath the Mount |
| Then | the first opens, and the second raises what an open past the cap raises |

## `S-202` The open-file cap is per invocation, not per Sandbox

| Attribute | Value |
| --- | --- |
| refines | `S-200` |
| relates | `S-008` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose earlier invocation reached its open-file cap |
| When | a later invocation opens a file |
| Then | the file opens |

## `S-203` An invocation may grow guest memory by 4 MiB by default

| Attribute | Value |
| --- | --- |
| refines | `S-004` |

| Step | Statement |
| --- | --- |
| Given | Sandbox options carrying no memory cap |
| When | the memory cap is read |
| Then | it answers 4 MiB |

## `S-204` A guest answer past the value budget is a Sandbox failure

| Attribute | Value |
| --- | --- |
| relates | `S-004` |

| Step | Statement |
| --- | --- |
| Given | a script answering more values than one guest payload may hold |
| When | the script is evaluated |
| Then | it fails as a Sandbox failure, whatever the memory cap |

## `S-205` A Guest Binary has 10 seconds to be set up by default

| Attribute | Value |
| --- | --- |
| refines | `S-004` |
| relates | `RT-112` |

| Step | Statement |
| --- | --- |
| Given | Sandbox options carrying no setup deadline |
| When | the setup deadline is read |
| Then | it answers 10 seconds |

## `S-206` An interrupt during a process's first run reaches the Host App as itself

| Attribute | Value |
| --- | --- |
| relates | `MT-023` |

| Step | Statement |
| --- | --- |
| Given | a process whose first Sandbox runs a guest loop without end |
| When | the process receives SIGINT during that run |
| Then | the run raises `Interrupt` in the Host App |

## `S-207` A Thread whose run was interrupted runs its next Sandbox as usual

| Attribute | Value |
| --- | --- |
| relates | `S-206` |

| Step | Statement |
| --- | --- |
| Given | a Thread whose Sandbox released the GVL and whose run a Timeout interrupted |
| When | that Thread runs a Sandbox holding the GVL that calls a Service |
| Then | the run answers what the Service returned |

## `S-208` An interrupt delivered while a run waits reaches the Host App once the run ends

| Attribute | Value |
| --- | --- |
| relates | `S-206`, `MT-030` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox waiting on a directory a mount's block holds |
| When | a Timeout fires during the wait |
| Then | the run raises `Timeout::Error` in the Host App |

## `S-209` The memory budget counts the guest's own memory alone

| Attribute | Value |
| --- | --- |
| refines | `S-121` |
| relates | `NW-116` |

| Step | Statement |
| --- | --- |
| Given | an invocation whose socket queue holds bytes its peer sent, the guest not reading them |
| When | the guest grows its memory up to its budget |
| Then | the growth is allowed. What the host holds for the guest's sockets, requests, and files counts against no budget. A virtual machine's overhead sits outside its RAM likewise |

## `S-210` Source whose bytes are not UTF-8 is refused before the guest runs

| Attribute | Value |
| --- | --- |
| refines | `S-130` |
| relates | `S-197` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation is given a String whose bytes are not UTF-8 |
| Then | it raises `ArgumentError` saying the source must be UTF-8 text, as a preloaded source's bytes are refused. UTF-8 bytes in a binary String evaluate as text |

## `S-211` A growth the engine fails to make costs the memory budget nothing

| Attribute | Value |
| --- | --- |
| refines | `S-115` |
| relates | `S-209` |

| Step | Statement |
| --- | --- |
| Given | an invocation's memory budget, and a linear memory whose declared maximum the budget would allow past |
| When | the guest grows the memory past its maximum, so the engine fails the growth the budget allowed |
| Then | what is left of the budget is as before. The peak reported keeps the growth, as `page_counter_cancel` keeps a watermark |

## `S-212` A registration the seal refuses raises FrozenError

| Attribute | Value |
| --- | --- |
| refines | `S-124` |
| relates | `S-099` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox that has run an invocation |
| When | a Service, a mount, an egress entry, a snippet, a flag, or an Extension is registered |
| Then | it raises `FrozenError`, as Ruby refuses a change to a frozen object. The Rust SDK answers `Sealed` |

## `S-213` An argument of a class a call does not take raises TypeError

| Attribute | Value |
| --- | --- |
| relates | `S-130`, `S-141`, `S-142`, `S-185` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | a registration's name or text, or a run's keyword name, is given a value of another class |
| Then | it raises `TypeError`, as CRuby's core methods do for an argument of the wrong class |

## `S-214` A cap past what the host counts raises RangeError

| Attribute | Value |
| --- | --- |
| refines | `RT-058` |

| Step | Statement |
| --- | --- |
| Given | Sandbox options |
| When | a count cap is given an Integer past what the host counts, or a deadline past what it times |
| Then | it raises `RangeError`, as CRuby does for a number too large to convert. A cap of another class raises `TypeError` |

## `S-215` An interrupt delivered while a guest keeping the GVL computes stops the run as it computes

| Attribute | Value |
| --- | --- |
| relates | `S-206`, `S-230` |

| Step | Statement |
| --- | --- |
| Given | a permissive Sandbox keeping the GVL on the main Thread whose guest computes without end, its deadline lifted |
| When | the process receives SIGINT |
| Then | the run raises `Interrupt` in the Host App within moments, not once the guest would end |

## `S-216` A deadline still fires in a forked child

| Attribute | Value |
| --- | --- |
| relates | `S-149` |

| Step | Statement |
| --- | --- |
| Given | a process that ran a Sandbox with a deadline, then forked |
| When | the child runs guest code that loops without end on that Sandbox |
| Then | the deadline cuts it short. A forked child inherits the memory but only the thread that forked, so what keeps time is the child's own |

## `S-217` An interrupt that stops a wait outside any run is raised there

| Attribute | Value |
| --- | --- |
| relates | `S-207` |

| Step | Statement |
| --- | --- |
| Given | a Thread building an Overlay whose upper Tmpfs another Thread's run holds |
| When | an interrupt is pending on the Thread as the build starts to wait |
| Then | the build raises that interrupt, and the Thread's next Sandbox runs as usual. A signal pending as a Linux task sleeps ends that sleep, and stays with that task |

## `S-218` A Service of a Sandbox releasing the GVL takes interrupts as it runs

| Attribute | Value |
| --- | --- |
| relates | `S-169` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox releasing the GVL whose Service wraps a long sleep in a short Timeout |
| When | guest code calls the Service |
| Then | the Timeout fires inside the Service. The run defers interrupts only outside its callbacks. A Service takes them as the Host App's own mask allows |

## `S-219` A map whose keys the host cannot tell apart pays for comparing them

| Attribute | Value |
| --- | --- |
| refines | `S-204` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the script answers a Hash of a thousand keys Ruby hashes alike, holding fewer values than one guest payload may. They are NaNs, or Arrays that differ only in `false` and `0.0` |
| Then | it fails as a Sandbox failure. Such a key costs its values again for each one before it, as a hash table compares them. Keys Ruby hashes apart cost nothing for one another. The Rust SDK compares no keys, so it answers the map |

## `S-221` A Service's `throw` reaches its `catch` past a Ruby Filesystem's own

| Attribute | Value |
| --- | --- |
| relates | `S-206` |

| Step | Statement |
| --- | --- |
| Given | a guest holding open a file whose Ruby Filesystem completes its own `catch` and `throw` in `close` |
| When | a Service throws to a `catch` around the invocation |
| Then | that `catch` answers the thrown value, and the file is closed |

## `S-222` A wait goes on through a wakeup that raises nothing

| Attribute | Value |
| --- | --- |
| relates | `S-208`, `RT-405` |

| Step | Statement |
| --- | --- |
| Given | a guest waiting on a name lookup, or on a directory a mount's block holds |
| When | its Thread takes `Thread#wakeup`, or a trap handler that only sets a flag |
| Then | the wait goes on until it answers. A wakeup that raises still ends the run |

## `S-223` A forked child runs a Sandbox on a Thread of its own

| Attribute | Value |
| --- | --- |
| relates | `S-216` |

| Step | Statement |
| --- | --- |
| Given | a process that ran a Sandbox, then forked outside any run |
| When | the child runs that Sandbox on a Thread it starts |
| Then | the run answers as in the parent. A forked child keeps the process's signal handlers, so the guest's faults stay its own |

## `S-224` A fault outside the guest still reaches Ruby's crash report

| Attribute | Value |
| --- | --- |
| relates | `S-223` |

| Step | Statement |
| --- | --- |
| Given | a process that ran a Sandbox |
| When | the Host App takes a `SIGSEGV` outside any guest |
| Then | Ruby reports it as its own bug and the process ends. Only a fault in guest code is a Trap |

## `S-225` Runs on two Fibers of one Thread end in either order

| Attribute | Value |
| --- | --- |
| relates | `T-291` |

| Step | Statement |
| --- | --- |
| Given | a Fiber suspended inside a Service its run called |
| When | another Fiber on the same Thread runs a Sandbox, before or after the first resumes |
| Then | both runs answer. Each run's guest stands on a guest thread of its own, so neither waits for the other to end |

## `S-226` A run whose Fiber is collected while suspended lets its locks go

| Attribute | Value |
| --- | --- |
| relates | `S-225` |

| Step | Statement |
| --- | --- |
| Given | a Fiber suspended inside a mount's block, which its run calls while holding the directory |
| When | the Host App leaves it on a Thread that ends, the collector frees it, and another run writes there |
| Then | the other run answers without waiting for its deadline. Ruby frees what a Fiber held once its Thread ends, and kobako ends the collected run's waits |

## `S-227` A trap that raises as the guest computes ends that run

| Attribute | Value |
| --- | --- |
| relates | `S-218` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox on the main Thread, keeping or releasing the GVL, whose trap handler raises |
| When | the signal arrives as the guest computes, before it calls a Service |
| Then | the run raises the handler's exception once it ends, and the next run answers. The Service never sees it. Ruby runs a trap handler on the main Thread alone |

## `S-228` Runs on Threads of Ruby's M:N scheduler answer

| Attribute | Value |
| --- | --- |
| relates | `S-225` |

| Step | Statement |
| --- | --- |
| Given | a process running Threads on Ruby's M:N scheduler, each running a Sandbox whose script calls Services |
| When | the Threads run many times at once, in rounds of Threads started after the last ended |
| Then | every run answers. A Thread waits for its guest in a wait of Ruby's own |

## `S-229` A trap that raises as the guest computes never reaches a mount's block

| Attribute | Value |
| --- | --- |
| refines | `S-227` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox on the main Thread whose mount's block rescues every error, and whose trap handler raises |
| When | the signal arrives as the guest computes, before it opens a file there |
| Then | the run raises the handler's exception once it ends, and the block never sees it |

## `S-230` A raise into a Thread whose run computes stops the guest as it computes

| Attribute | Value |
| --- | --- |
| relates | `S-227` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox keeping or releasing the GVL whose guest computes without end, calling the host no more |
| When | another Thread raises into the Thread running it |
| Then | the run raises that exception as the guest computes, before its deadline. A Linux task dies of a fatal signal on its way back to its own code |

## `S-231` A run whose Fiber is collected while suspended lets the Ruby objects it reached go

| Attribute | Value |
| --- | --- |
| refines | `S-226` |

| Step | Statement |
| --- | --- |
| Given | a Fiber suspended inside the block of a mount its Context made, the block closing over the Fiber's own scope |
| When | the Host App leaves it on a Thread that ends, and the collector runs |
| Then | the collector frees the Fiber and the mounted Filesystem too. The run marks what it reached, so nothing it holds keeps the Fiber alive |

## `S-232` A run after the guest threads were left idle still answers

| Attribute | Value |
| --- | --- |
| relates | `S-225` |

| Step | Statement |
| --- | --- |
| Given | a process whose runs at once left two guest threads waiting for the next run |
| When | no run starts for ten seconds, and then one does |
| Then | the run answers on a thread it starts, and the idle threads have ended. A run taking a thread as it ends still gets its own job run. A run started once another has returned takes the thread that run left. An idle thread is kept as long as a blocking pool keeps one |

## `S-233` A run on another Fiber of a Thread whose run is in progress holds locks as that run

| Attribute | Value |
| --- | --- |
| relates | `S-225` |

| Step | Statement |
| --- | --- |
| Given | a mount's block, run while its run holds the Tmpfs's directory, that runs another Sandbox on another Fiber |
| When | that run writes to the same Tmpfs |
| Then | the write fails at once as a deadlock, never waiting on its own run. It does on an Enumerator and on a Fiber made without storage, while no Fiber scheduler takes its waits. CRuby raises the same way for a Mutex another Fiber of the Thread holds. A run on another Thread is a run of its own |

## `S-234` A run waiting on its guest lets a Fiber scheduler run the Thread's other Fibers

| Attribute | Value |
| --- | --- |
| relates | `S-225` |

| Step | Statement |
| --- | --- |
| Given | a Fiber scheduler, on Windows one that runs a blocking operation on another thread |
| Given | Sandboxes releasing the GVL |
| When | two Fibers on one Thread each run a guest that computes until the other's has begun |
| Then | both runs finish, so the scheduler ran the other Fiber while each waited |

## `S-235` A Fiber scheduler stopping a Fiber whose run waits on its guest ends that run

| Attribute | Value |
| --- | --- |
| refines | `S-234` |

| Step | Statement |
| --- | --- |
| Given | a Fiber scheduler, on Windows one that runs a blocking operation on another thread |
| When | it stops a Fiber whose run waits on a guest computing without end, in its script or a guest block |
| Then | the run ends before its deadline raising what the scheduler raised, and the next run answers |

## `S-236` A fork beside another Thread's run raises

| Attribute | Value |
| --- | --- |
| relates | `S-223` |

| Step | Statement |
| --- | --- |
| Given | a Thread whose run is in progress, keeping or releasing the GVL |
| When | another Thread forks |
| Then | the fork raises `RuntimeError` at once, no child starts, and the run goes on. A fork after the run ended goes on, and the child runs a Sandbox |

## `S-238` A fork from a Thread inside a run raises

| Attribute | Value |
| --- | --- |
| relates | `S-236` |

| Step | Statement |
| --- | --- |
| Given | a run's callback, a trap handler interrupting a run, or a Fiber beside a run suspended on that Thread |
| Given | the callback answers the guest's script, or a guest block another callback called |
| When | it forks through `Kernel#fork`, `IO.popen("-")`, or `Process.daemon` |
| Then | the fork raises `RuntimeError` and no child starts. The class is not a `Kobako::Error`, so no rescue for a run's failure takes it |

## `S-240` A fork on macOS after a guest's HTTPS raises

| Attribute | Value |
| --- | --- |
| relates | `S-236` |

| Step | Statement |
| --- | --- |
| Given | a macOS process whose guest's HTTPS had the system verify a server's certificate |
| When | the process forks |
| Then | the fork raises `RuntimeError` naming that server. A child touching the system's certificate services after this crashes. Linux reads certificates from files, so it forks as usual |

## `S-241` A guest's HTTPS on macOS tells Pitchfork the process forks no more

| Attribute | Value |
| --- | --- |
| refines | `S-240` |

| Step | Statement |
| --- | --- |
| Given | a macOS process with `Pitchfork::Info` defined |
| When | a run's guest has the system verify a server's certificate |
| Then | `Pitchfork::Info.no_longer_fork_safe!` is called once, as that run ends. Pitchfork then picks another worker to fork from |

## `S-242` A kill of a Thread whose run computes ends that Thread as the guest computes

| Attribute | Value |
| --- | --- |
| refines | `S-230` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox keeping or releasing the GVL whose guest computes without end, calling the host no more |
| When | another Thread kills the Thread running it |
| Then | that Thread ends as the guest computes, before the run's deadline |

## `S-243` A run keeping the GVL lets another Thread run while its guest computes

| Attribute | Value |
| --- | --- |
| relates | `RT-018` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox keeping the GVL whose guest computes without end, its deadline lifted, on a Thread of its own |
| When | another Thread runs plain Ruby, or a Sandbox |
| Then | that Thread finishes while the guest still computes. A run waiting for its guest hands the GVL to a waiting Thread each quantum, as Ruby's Threads do |

## `S-244` A run keeping the GVL lets another Thread run while its guest blocks in the host

| Attribute | Value |
| --- | --- |
| refines | `S-243` |

| Step | Statement |
| --- | --- |
| Given | a Linux process whose Sandbox keeps the GVL on a Thread of its own |
| Given | its guest opens a Bind file under a lease, which only a trap handler of the main Thread drops |
| When | the lease is broken |
| Then | the guest reads the file's contents. The run hands the GVL over though its guest never comes back to it |

## `S-245` A run keeping the GVL takes what Ruby delivers while its guest blocks in the host

| Attribute | Value |
| --- | --- |
| refines | `S-244` |

| Step | Statement |
| --- | --- |
| Given | a Linux process whose Sandbox keeps the GVL on the main Thread, no other Thread waiting |
| Given | its guest opens a Bind file under a lease, which only that Thread's trap handler drops |
| When | the lease is broken |
| Then | the guest reads the file's contents. The run takes what Ruby delivered each quantum, whether or not another Thread waits |

## `S-246` Guests of runs keeping the GVL go on side by side

| Attribute | Value |
| --- | --- |
| relates | `S-243` |

| Step | Statement |
| --- | --- |
| Given | two Sandboxes keeping the GVL on two Threads, mounting one Tmpfs |
| Given | each guest writes a file and computes until the other's file appears, twice in turn |
| When | both run at once |
| Then | both answer. A guest runs on while its run hands the GVL over, so a long run no longer runs alone |

## `S-247` A run keeping the GVL hands it over at the quantum Ruby's Threads keep

| Attribute | Value |
| --- | --- |
| refines | `S-243` |

| Step | Statement |
| --- | --- |
| Given | a process started with `RUBY_THREAD_TIMESLICE` set to half a second |
| Given | a Sandbox keeping the GVL whose guest computes without end, on a Thread of its own |
| When | another Thread asks for the GVL |
| Then | it waits as long as it would beside a Thread computing in plain Ruby. A Ruby reading no such variable keeps 100 ms |

## `S-248` The default open-file cap leaves the Host App its descriptors

| Attribute | Value |
| --- | --- |
| refines | `S-004` |
| relates | `S-201`, `RT-152` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose open-file cap is its default, and a host process with room for some hundred files |
| When | the script opens files beneath a Bind until one is refused, and the Host App then opens a hundred |
| Then | the script opens twelve, and every file the Host App opens lands |

## `S-249` A run starting while a fork is under way waits for it

| Attribute | Value |
| --- | --- |
| refines | `S-236` |

| Step | Statement |
| --- | --- |
| Given | a fork stopped in a `_fork` hook prepended before the first Sandbox |
| When | another Thread starts a run |
| Then | the run waits until the fork returns. An interrupt ends that wait, as does a Fiber scheduler stopping its Fiber. A run that only waits keeps back no fork of another Thread. Nor does one waiting behind it for a guest thread |

## `S-250` A run waiting on a fork enters as that fork returns

| Attribute | Value |
| --- | --- |
| refines | `S-249` |

| Step | Statement |
| --- | --- |
| Given | a run waiting on a fork, its callback then waiting in a Service |
| When | the fork returns and the process forks again at once |
| Then | the second fork raises `RuntimeError`, as the waiting run entered when the first returned |

## `S-251` A fork whose hook raises still lets runs in

| Attribute | Value |
| --- | --- |
| refines | `S-249` |

| Step | Statement |
| --- | --- |
| Given | a `_fork` hook prepended before the first Sandbox that raises |
| When | a fork raises through it |
| Then | a later run answers, and a later fork goes on |

## `S-252` A fork while a collected run's guest still ends raises

| Attribute | Value |
| --- | --- |
| refines | `S-236` |
| relates | `S-226` |

| Step | Statement |
| --- | --- |
| Given | a run whose Fiber was collected while suspended in a callback |
| When | the process forks at once |
| Then | the fork raises `RuntimeError` until that guest ended. A fork after it goes on, and the child takes the locks the run held |

## `S-253` A run the host has no thread for raises a trap

| Attribute | Value |
| --- | --- |
| relates | `S-232` |

| Step | Statement |
| --- | --- |
| Given | a process that can start no more threads, beside a run waiting in a Service |
| Given | fewer guest threads started than the process keeps |
| When | a Sandbox runs |
| Then | the run raises `Kobako::TrapError` saying it cannot create a thread. The waiting run answers, and a run once threads are free answers |

## `S-254` A first Sandbox the host has no thread for raises a setup error

| Attribute | Value |
| --- | --- |
| relates | `RT-063` |

| Step | Statement |
| --- | --- |
| Given | a process that can start no more threads and built no Sandbox yet |
| When | a Sandbox is built |
| Then | it raises `Kobako::SetupError`. A Sandbox built once threads are free stops at its deadline |

## `S-255` A run the host has no address space for raises a trap

| Attribute | Value |
| --- | --- |
| relates | `S-253` |

| Step | Statement |
| --- | --- |
| Given | a process whose address space has no room for another instance, beside a run waiting in a Service |
| When | a Sandbox runs on an idle guest thread |
| Then | the run raises `Kobako::TrapError`. The waiting run answers, and a run once room is free answers |

## `S-256` A guest's memories add up against the memory budget

| Attribute | Value |
| --- | --- |
| refines | `S-121` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose memory cap is 1 MiB, over a Guest Binary with two memories |
| When | the guest grows each memory by 768 KiB |
| Then | the run raises `Kobako::MemoryLimitError` |

## `S-257` A rescued exception leaves the memory budget as full

| Attribute | Value |
| --- | --- |
| refines | `S-121` |
| relates | `S-256` |

| Step | Statement |
| --- | --- |
| Given | a run that grew its memory close to its cap and then rescued an exception |
| When | it grows its memory past what is left |
| Then | it raises `Kobako::MemoryLimitError` |

## `S-258` A table's growth counts against the memory budget

| Attribute | Value |
| --- | --- |
| refines | `S-121` |

| Step | Statement |
| --- | --- |
| Given | a 1 MiB memory cap, over a Guest Binary whose run grows a table by 2 MiB of entries |
| When | a script runs |
| Then | it raises `Kobako::MemoryLimitError` |

## `S-259` Growth while the guest is instantiated counts against the memory budget

| Attribute | Value |
| --- | --- |
| refines | `S-121` |
| relates | `S-113` |

| Step | Statement |
| --- | --- |
| Given | a 1 MiB memory cap, over a Guest Binary whose instantiation grows its memory by 2 MiB |
| When | a script runs |
| Then | it raises `Kobako::MemoryLimitError` |

## `S-260` A request the guest is handed counts against the memory budget

| Attribute | Value |
| --- | --- |
| refines | `S-121` |
| relates | `S-259` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose memory cap is 1 MiB |
| When | a 1.5 MB source is evaluated, so its request alone outgrows the cap |
| Then | it raises `Kobako::MemoryLimitError` |

## `S-261` A compile holds up no other invocation of its Sandbox

| Attribute | Value |
| --- | --- |
| refines | `S-186` |
| relates | `S-187` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose first invocation is still compiling its preloaded source |
| When | another invocation of that Sandbox runs |
| Then | it completes on the source without waiting for the compile, and the source is not compiled again |

## `S-262` A Call or a yield, once answered, keeps none of the memory budget

| Attribute | Value |
| --- | --- |
| refines | `S-121` |
| relates | `S-260` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answers each Call and yields to each block it is given |
| When | a run makes 180,000 Calls, or 540,000, each one yielding once |
| Then | both runs report the same memory peak, as the host's Reply and the guest's answer are freed once read |

## `S-263` A run that let go of what it built goes on past a refused growth

| Attribute | Value |
| --- | --- |
| refines | `S-121` |
| relates | `S-257` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose memory cap is 4 MiB |
| When | a run builds and drops 64 KiB Strings until it has built 13 MB |
| Then | it answers its count. The refused growth fails as `memory.grow` answering -1, and the guest collects and tries again |

## `S-264` A Sandbox counts its runs waiting now

| Attribute | Value |
| --- | --- |
| relates | `RT-336` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose run waits on a directory another run holds |
| When | the Host App reads `Sandbox#stat` while it waits, and after it ends |
| Then | `:waiting_runs` counts that run while it waits, and no run once it ends. `Sandbox#stat(:waiting_runs)` answers the count alone, as `GC.stat` does |

## `S-265` A Sandbox counts a run waiting on a fork

| Attribute | Value |
| --- | --- |
| refines | `S-264` |
| relates | `S-249` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose run waits on a fork under way |
| When | the Host App reads `Sandbox#stat(:waiting_runs)` while it waits, and after the fork returns |
| Then | the count holds that run while it waits, and no run once it enters |

## `S-266` A run on a Fiber a Fiber scheduler takes the wait of holds locks as a run of its own

| Attribute | Value |
| --- | --- |
| refines | `S-233` |
| relates | `S-234` |

| Step | Statement |
| --- | --- |
| Given | a Fiber scheduler, on Windows one that runs a blocking operation on another thread |
| Given | Sandboxes releasing the GVL |
| When | a mount's block schedules a Fiber whose Sandbox writes to the Tmpfs, then returns without waiting for it |
| Then | the write waits until the block's run lets go of the directory, then succeeds. CRuby hands a Mutex wait to the scheduler the same way. A run on a Fiber the block resumes and waits on fails only at its timeout |

## `S-267` A run reports the time its guest ran

| Attribute | Value |
| --- | --- |
| refines | `S-058` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation completes and its usage is read |
| Then | the cpu time is above zero and at most the wall time |

## `S-268` A guest's sleep counts in the wall time but not in the cpu time

| Attribute | Value |
| --- | --- |
| refines | `S-267` |
| relates | `RT-074` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox at the weaker profile |
| When | the guest sleeps for a measurable time and its usage is read |
| Then | the wall time less the cpu time is more than half that sleep |

## `S-269` A guest's sleep is no delay

| Attribute | Value |
| --- | --- |
| refines | `S-267` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox at the weaker profile that releases the GVL |
| When | the guest sleeps for a measurable time and its usage is read |
| Then | no delay counts a wait |

## `S-270` A Service's time is not cpu time

| Attribute | Value |
| --- | --- |
| refines | `S-267` |
| relates | `S-179` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service takes a measurable time |
| When | guest code calls it and the usage is read |
| Then | the wall time less the cpu time is at least that time |

## `S-271` A block a Service yields to counts in the cpu time

| Attribute | Value |
| --- | --- |
| refines | `S-270` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox at the weaker profile, and a Service that yields to a block |
| When | the block computes for a measurable time and the usage is read |
| Then | the cpu time is at least that time |

## `S-272` A wait on a socket counts as an io delay

| Attribute | Value |
| --- | --- |
| refines | `S-267` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose network answers an origin after a measurable time |
| When | the guest sends an HTTP request there and its usage is read |
| Then | the io delay counts at least one wait, and its total is above zero |

## `S-273` A wait for a lock another run holds counts as a lock delay

| Attribute | Value |
| --- | --- |
| refines | `S-267` |
| relates | `S-264` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose run waits on a directory another run holds |
| When | the other run lets it go and the usage is read |
| Then | the lock delay counts at least one wait, and its total is above zero |

## `S-274` A run keeping the GVL counts its waits to take it back

| Attribute | Value |
| --- | --- |
| refines | `S-267` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox keeping the GVL whose guest waits on the host |
| When | the run ends and its usage is read |
| Then | the GVL delay counts at least one wait |

## `S-275` The delays together never pass the paused time

| Attribute | Value |
| --- | --- |
| refines | `S-267` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox keeping the GVL whose guest waits on a socket |
| When | the run ends and its usage is read |
| Then | the delays' totals together are at most the wall time less the cpu time |

## `S-276` Only the Ruby Frontend counts the GVL delay

| Attribute | Value |
| --- | --- |
| refines | `S-063` |

| Step | Statement |
| --- | --- |
| Given | a scenario whose invocation completes |
| When | both frontends run it and read the delays |
| Then | both name the io and the lock delays, and only the Ruby Frontend names the GVL delay |

## `S-277` A wait on a socket that times out still counts as an io delay

| Attribute | Value |
| --- | --- |
| refines | `S-272` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox at the weaker profile, and a socket the guest holds that never becomes ready |
| When | the guest waits on it with a timeout and its usage is read |
| Then | the io delay counts at least one wait |

## `S-278` A Mount block's time is not cpu time

| Attribute | Value |
| --- | --- |
| refines | `S-267` |
| relates | `S-270` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Mount block takes a measurable time |
| When | the guest opens a file beneath that Mount and its usage is read |
| Then | the wall time less the cpu time is at least that time |

## `S-279` An interrupt landing as a run ends reaches the Host App once the run ends

| Attribute | Value |
| --- | --- |
| relates | `S-208` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose guest ended, its caller not yet holding the GVL again |
| When | another Thread raises into the caller |
| Then | the run holds the exception and raises it in the Host App once it ends |

## `S-280` A Thread of Ruby's M:N scheduler builds an Overlay through a lock wait

| Attribute | Value |
| --- | --- |
| refines | `S-228` |
| relates | `S-217`, `RT-431` |

| Step | Statement |
| --- | --- |
| Given | a process running Threads on Ruby's M:N scheduler, some writing a Tmpfs through their runs |
| When | other Threads each build many Overlays over that Tmpfs, in two rounds of Threads |
| Then | every build answers an Overlay, as the Thread holds the lock it waited for wherever Ruby goes on with it |

## `S-281` A Service of a Thread of Ruby's M:N scheduler builds an Overlay through a lock wait

| Attribute | Value |
| --- | --- |
| refines | `S-228` |
| relates | `S-280`, `RT-405` |

| Step | Statement |
| --- | --- |
| Given | a process running Threads on Ruby's M:N scheduler, some writing a Tmpfs through their runs |
| When | two rounds of Threads run Sandboxes whose Service builds an Overlay over that Tmpfs, each woken as it waits |
| Then | every run answers, as each build a wakeup ended is made again |

## `S-282` A build outside any run goes on past what Ruby wakes it for that raises nothing

| Attribute | Value |
| --- | --- |
| refines | `S-217` |
| relates | `S-222`, `RT-432`, `RT-433` |

| Step | Statement |
| --- | --- |
| Given | a Thread building an Overlay whose upper Tmpfs another Thread's run holds |
| When | Ruby wakes it for what raises nothing, as `Thread#wakeup` or its timer asking for a turn |
| Then | the build answers an Overlay once the Tmpfs is free, as a Thread waiting for a Ruby `Mutex` waits on |

## `S-283` An exception the Host App defers stays deferred across a build

| Attribute | Value |
| --- | --- |
| refines | `S-282` |
| relates | `S-217` |

| Step | Statement |
| --- | --- |
| Given | a Thread building an Overlay over a held Tmpfs, outside any run or in a Service |
| Given | a `Thread.handle_interrupt` of the Host App deferring one exception around it |
| When | another Thread raises that exception into it, then one the mask lets through |
| Then | the build raises the second alone, and the first as the mask lifts, as a Ruby `Mutex` waits |

## `S-284` Runs at once on a host out of descriptors each answer

| Attribute | Value |
| --- | --- |
| relates | `S-228`, `FS-217` |

| Step | Statement |
| --- | --- |
| Given | a host process with no descriptor free, and a Sandbox releasing the GVL |
| When | two Threads each run it, both runs standing in a Service at once |
| Then | each run answers |

## `S-285` A run past the guest threads answers once one is free

| Attribute | Value |
| --- | --- |
| relates | `S-232` |

| Step | Statement |
| --- | --- |
| Given | a process whose guest threads each carry a run standing in a Service |
| When | another Thread runs a Sandbox, and one of those runs then ends |
| Then | the run answers on the thread that run left. It waits until then, holding none |

## `S-286` A process keeps a guest thread for each CPU, and never fewer than two

| Attribute | Value |
| --- | --- |
| refines | `S-285` |

| Step | Statement |
| --- | --- |
| Given | a Linux process allowed three CPUs, or one |
| When | Threads run a Sandbox at once, each run standing in a Service |
| Then | three runs stand there at once, or two, and the next one waits |

## `S-287` A Sandbox counts a run waiting for a guest thread

| Attribute | Value |
| --- | --- |
| refines | `S-264` |
| relates | `S-285` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose run waits for a guest thread |
| When | the Host App reads `Sandbox#stat(:waiting_runs)` while it waits, and after it starts |
| Then | the count holds that run while it waits, and no run once it starts |

## `S-288` A wait for a guest thread is no part of a run's timeout

| Attribute | Value |
| --- | --- |
| refines | `S-285` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a timeout, whose run waits for a guest thread longer than that |
| When | a guest thread is free and the run starts |
| Then | the run answers. Its timeout counts from the guest's start |

## `S-289` A run nested in a callback raises a trap while no guest thread is free

| Attribute | Value |
| --- | --- |
| relates | `S-285`, `S-253` |

| Step | Statement |
| --- | --- |
| Given | a process whose guest threads each carry a run standing in a Service |
| When | one of those Services runs a Sandbox |
| Then | that run raises `Kobako::TrapError` saying no guest thread is free. Its outer run holds a thread until it ends, so waiting would never end |

## `S-290` A run on another Fiber no scheduler waits for raises a trap while no guest thread is free

| Attribute | Value |
| --- | --- |
| refines | `S-289` |
| relates | `S-225` |

| Step | Statement |
| --- | --- |
| Given | a process whose guest threads each carry a run, one of them on a Fiber suspended inside a Service |
| When | another Fiber of that Thread runs a Sandbox, while no Fiber scheduler takes its wait for a guest thread |
| Then | that run raises `Kobako::TrapError` saying no guest thread is free. The suspended run goes on only once this Fiber returns |

## `S-291` A Fiber waiting for a guest thread lets a Fiber scheduler run the Thread's other Fibers

| Attribute | Value |
| --- | --- |
| relates | `S-285`, `S-234` |

| Step | Statement |
| --- | --- |
| Given | a Fiber scheduler, on Windows one that runs a blocking operation on another thread |
| Given | Fibers of one Thread whose runs, keeping or releasing the GVL, hold every guest thread, each sleeping in a Service |
| When | another Fiber of that Thread runs such a Sandbox |
| Then | every run answers, so the scheduler ran the sleeping Fibers while that one waited |

## `S-292` An interrupt ends a wait for a guest thread

| Attribute | Value |
| --- | --- |
| refines | `S-285` |

| Step | Statement |
| --- | --- |
| Given | a Thread whose run waits for a guest thread |
| When | another Thread raises into it, or a Fiber scheduler stops the Fiber it waits on |
| Then | the run raises that exception and never starts. A run after it takes the next free thread |

## `S-293` A Fiber collected as it waits for a guest thread gives its place up

| Attribute | Value |
| --- | --- |
| refines | `S-292` |
| relates | `S-226` |

| Step | Statement |
| --- | --- |
| Given | a Fiber whose run waits for a guest thread, suspended by a Fiber scheduler that never resumes it |
| When | its Thread ends and the collector frees the Fiber |
| Then | the Sandbox counts that run waiting no more, and the runs after it each take a thread in turn |

## `S-294` A Host App sets how many guest threads carry a run at once

| Attribute | Value |
| --- | --- |
| refines | `S-286` |

| Step | Statement |
| --- | --- |
| Given | a process whose Host App set `Kobako.max_guest_threads` to three |
| When | Threads run a Sandbox at once, each run standing in a Service |
| Then | three runs stand there at once, and the next one waits. `Kobako.max_guest_threads` answers three |

## `S-295` A higher `Kobako.max_guest_threads` starts the waiting runs at once

| Attribute | Value |
| --- | --- |
| refines | `S-294` |
| relates | `S-285` |

| Step | Statement |
| --- | --- |
| Given | a process whose `Kobako.max_guest_threads` is two, two runs standing in a Service and two more waiting |
| When | the Host App sets `Kobako.max_guest_threads` to four |
| Then | both waiting runs reach the Service, though no run ended |

## `S-296` A lower `Kobako.max_guest_threads` ends no run

| Attribute | Value |
| --- | --- |
| refines | `S-294` |

| Step | Statement |
| --- | --- |
| Given | a process whose `Kobako.max_guest_threads` is four, four runs standing in a Service |
| When | the Host App sets `Kobako.max_guest_threads` to two, and another Thread runs a Sandbox |
| Then | the four runs go on, and the new one starts only once fewer than two are left |

## `S-297` A `Kobako.max_guest_threads` below two is refused

| Attribute | Value |
| --- | --- |
| refines | `S-294` |
| relates | `S-289` |

| Step | Statement |
| --- | --- |
| Given | a process whose `Kobako.max_guest_threads` is four |
| When | the Host App sets `Kobako.max_guest_threads` to one, or to `nil` |
| Then | it raises `ArgumentError`, or `TypeError`, and the most stays four. A run and a run nested in its callback each stand on a thread |

## `S-298` A cpu timeout ends a guest that computes past it

| Attribute | Value |
| --- | --- |
| refines | `S-267` |
| relates | `S-128` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose cpu timeout is shorter than its timeout |
| When | an invocation loops until it is cut short and its usage is read off the raised error's Execution |
| Then | it raises `Kobako::CpuTimeoutError`, a `Kobako::TimeoutError`. The cpu time is at least the cpu timeout |

## `S-299` A pause spends none of the cpu timeout

| Attribute | Value |
| --- | --- |
| refines | `S-298` |
| relates | `S-268`, `S-270` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox at the weaker profile, its Service and its guest's sleep together longer than its cpu timeout |
| When | guest code calls the Service, sleeps, and answers |
| Then | the run answers, and its wall time is more than the cpu timeout |

## `S-300` A block a Service yields to spends the cpu timeout

| Attribute | Value |
| --- | --- |
| refines | `S-298` |
| relates | `S-271` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a cpu timeout, and a Service that yields to a block and rescues what it raises |
| When | the block loops without end |
| Then | the run raises `Kobako::CpuTimeoutError`, and the guest runs nothing after the block |

## `S-301` A timeout still ends a run under a cpu timeout

| Attribute | Value |
| --- | --- |
| refines | `S-298` |
| relates | `S-170` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a cpu timeout, and a Service that runs past its timeout |
| When | guest code calls it |
| Then | the run raises a `Kobako::TimeoutError` that is no `Kobako::CpuTimeoutError` |

## `S-302` A timeout's message carries no quantity

| Attribute | Value |
| --- | --- |
| refines | `S-298` |

| Step | Statement |
| --- | --- |
| Given | two Sandboxes whose timeouts and cpu timeouts differ |
| When | each has a run cut short by each cap |
| Then | each cap's message is the same on both. A message relayed to a script's author so tells nothing of the host |

## `S-303` A run a trap handler starts as the guest computes is refused

| Attribute | Value |
| --- | --- |
| relates | `S-227`, `S-289` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox on the main Thread, keeping or releasing the GVL, whose trap handler runs another Sandbox |
| When | the signal arrives as the guest computes, in its script or in a block a Service calls |
| Then | the handler's run raises `Kobako::TrapError`, and the run it landed on answers. No callback holds that run's guest, so the new one nests in nothing. CRuby refuses a Mutex in a trap handler the same way |

## `S-304` A `throw` from a Service a guest block calls reaches its `catch` through the yielding Service

| Attribute | Value |
| --- | --- |
| refines | `S-221` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Service yields to the guest's block. The block calls a Service that throws |
| When | the guest calls the yielding Service with that block, inside a `catch` around the invocation |
| Then | that `catch` answers the thrown value. The `throw` passes through the yielding Service as Ruby would pass it, so the Service's `ensure` runs |

## `S-305` A Service that rescues an interrupt passed through its yield keeps it, and the run still ends

| Attribute | Value |
| --- | --- |
| refines | `T-282` |
| relates | `S-304` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Service yields to the guest's block and rescues `Exception`. The block calls a Service that raises `Interrupt` |
| When | the guest calls the yielding Service with that block |
| Then | the yielding Service rescues the `Interrupt`, as Ruby passes it through the frames between. The run still ends, as a `Kobako::TrapError`, since the guest cannot go on. Its message says the host abandoned the invocation |

## `S-306` A callback that rescues what ended a run nested in it lets its own run go on

| Attribute | Value |
| --- | --- |
| relates | `RT-438`, `S-289`, `S-305` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Ruby Filesystem or mount's block runs another Sandbox |
| When | that nested run ends with `Interrupt`, which the callback rescues before it answers |
| Then | the outer run goes on with the callback's answer. The nested run's ending stays its own |

## `S-307` A held exception whose message runs another Sandbox stays the outer run's

| Attribute | Value |
| --- | --- |
| relates | `S-306`, `OB-102`, `RF-014` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Ruby Filesystem raises an `Interrupt` whose `message` runs another Sandbox |
| When | the guest reaches that Filesystem |
| Then | the nested run answers, and the outer run raises that `Interrupt`. Neither waits on the other |

## `S-308` An interrupt while another run's Service calls a guest block stops that block's run

| Attribute | Value |
| --- | --- |
| relates | `S-208`, `S-305`, `T-087` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Service hands the guest's block to another Sandbox's Service. That Service calls the block, which calls a Service in a loop |
| When | the Host App raises `Interrupt` into the Thread while the block runs |
| Then | the block's guest stops at its next Service call, and the outer `Sandbox#eval` raises that `Interrupt`. The run whose guest runs the block holds it |

## `S-309` A `throw` from a guest block another run's Service calls reaches its `catch`

| Attribute | Value |
| --- | --- |
| refines | `S-221` |
| relates | `S-304`, `S-308` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Service hands the guest's block to another Sandbox's Service. That Service calls the block, which calls a Service that throws |
| When | the guest calls the first Service with that block, inside a `catch` around the invocation |
| Then | that `catch` answers the thrown value, and the Sandbox's next run answers |

## `S-310` A `StandardError` raised into a yielded block reaches the yielding Service, and the run ends

| Attribute | Value |
| --- | --- |
| refines | `S-305` |
| relates | `S-230` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Service yields to the guest's block and raises what its yield raises. The block computes without end |
| When | another Thread raises a `RuntimeError` into the Thread running it |
| Then | the Service's yield raises that `RuntimeError`, as Ruby passes it through the frames between. The run ends as a `Kobako::TrapError`, since the guest cannot go on |

## `S-311` A run its host ends keeps the host's reason past a growth the guest let go

| Attribute | Value |
| --- | --- |
| refines | `OC-054` |
| relates | `S-263`, `S-305` |

| Step | Statement |
| --- | --- |
| Given | a sandbox, keeping or releasing the GVL, whose memory cap is 4 MiB. Its guest rescued a refused growth and let go of what it built |
| When | the guest then runs the yield of `S-305`, whose service rescues the `Interrupt` |
| Then | the run ends as a `Kobako::TrapError` saying the host abandoned the invocation, not as a `Kobako::MemoryLimitError` |

## `S-312` A run refused before it starts names its verb and keeps its caller's cause

| Attribute | Value |
| --- | --- |
| refines | `S-068` |

| Step | Statement |
| --- | --- |
| Given | a sandbox, and run arguments past the message cap |
| When | `Sandbox#run` is called with them, inside the host app's own rescue or outside any |
| Then | it raises a `Kobako::TrapError` naming `Sandbox#run`. Its cause is what the host app was handling, as a trap after the guest ran has |

## `S-313` A run's delays cannot be changed

| Attribute | Value |
| --- | --- |
| refines | `S-267` |
| relates | `S-275` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation completes and its usage's delays are read |
| Then | the delays, and the count and total each resource keeps, cannot be changed |

## `S-314` An execution names the verb that ran it

| Attribute | Value |
| --- | --- |
| relates | `S-312`, `PS-001` |

| Step | Statement |
| --- | --- |
| Given | a sandbox with an entrypoint loaded |
| When | the host app evaluates a script, runs the entrypoint, opens a script, and evaluates one that raises |
| Then | each execution names its verb: `eval`, `run`, `open`, and `eval` on the raised error's execution |

## `S-315` A process waits for a guest thread as any run

| Attribute | Value |
| --- | --- |
| refines | `S-287` |
| relates | `PS-011` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose guest threads each carry a run standing in a service, and a run waiting for one |
| When | the host app opens a process on it, and then those runs end |
| Then | `Sandbox#stat(:waiting_runs)` counts the process beside the run. The process ends with status 0 once a guest thread is free |

## `S-316` A sandbox whose registrations pass the cap names them on every invocation

| Attribute | Value |
| --- | --- |
| refines | `S-068` |
| relates | `S-312` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose preloaded snippets pass the message cap |
| When | it is invoked twice, each time with a small argument |
| Then | each invocation raises a `Kobako::TrapError` before anything runs. The message names the preloaded snippets, bound Services, and flags, not the argument |

## `S-317` A run on a Fiber with no descriptor to wait on raises a trap

| Attribute | Value |
| --- | --- |
| refines | `S-234` |
| relates | `S-284`, `S-290`, `S-291` |

| Step | Statement |
| --- | --- |
| Given | a Fiber scheduler, whether or not it runs a blocking operation on another thread, on a host other than Windows |
| Given | a host process with no descriptor free, garbage collected once |
| When | Fibers of one Thread each run a Sandbox, waiting for a guest thread or releasing the GVL to their guest |
| Then | each run answers, or raises `Kobako::TrapError` naming the host's refusal before its guest starts. None keeps the Thread from the Fibers it waits on |

## `S-318` A fork beside a run queued for a guest thread raises

| Attribute | Value |
| --- | --- |
| refines | `S-236` |
| relates | `S-291` |

| Step | Statement |
| --- | --- |
| Given | a Fiber scheduler, and a Fiber whose run waits for a guest thread |
| When | the same Thread forks before that run starts, every other run having ended |
| Then | the fork raises `RuntimeError` and no child starts. The guest thread would stay behind while the child went on with the run. A fork after the run answered goes on |

## `S-319` A forked child holds no pipe its parent's runs waited on

| Attribute | Value |
| --- | --- |
| relates | `S-223`, `S-293` |

| Step | Statement |
| --- | --- |
| Given | a process whose runs waited for a guest thread and all ended |
| When | it forks before collecting them, and the child collects them |
| Then | the child holds none of the descriptors those runs waited on. So neither process takes a wake meant for the other |

## `S-320` A forked child counts none of its parent's runs waiting

| Attribute | Value |
| --- | --- |
| refines | `S-264` |
| relates | `S-249`, `S-265` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose runs wait on a fork under way, one of them behind the others for a guest thread |
| When | another fork goes on, and the child reads `Sandbox#stat(:waiting_runs)` before and after it collects garbage |
| Then | the child counts no run waiting each time. The parent goes on counting its own |

## `S-321` A fork by the Thread whose run waits on a fork raises

| Attribute | Value |
| --- | --- |
| refines | `S-236` |
| relates | `S-249`, `S-318` |

| Step | Statement |
| --- | --- |
| Given | a Thread whose run waits for another Thread's fork to return |
| When | a trap handler on that Thread forks |
| Then | the fork raises `RuntimeError` and no child starts. The run would wait in the child for a fork that stayed behind. The run answers once the first fork returns, and a fork after it goes on |

## `S-322` A run a trap handler starts leaves the run waiting on a fork its place

| Attribute | Value |
| --- | --- |
| refines | `S-249` |
| relates | `S-321` |

| Step | Statement |
| --- | --- |
| Given | a Thread whose run waits for another Thread's fork to return |
| When | a trap handler on that Thread starts a run, which answers or is stopped as it waits |
| Then | the waiting run answers once the fork returns, and a fork after both goes on |

## `S-323` A trap handler's run with no guest thread left raises

| Attribute | Value |
| --- | --- |
| refines | `S-322` |
| relates | `S-292` |

| Step | Statement |
| --- | --- |
| Given | runs waiting for a fork that hold every guest thread |
| When | a trap handler on the Thread of one starts a run |
| Then | it raises `TrapError`, as the run it interrupts keeps its thread until the handler returns. The waiting runs answer once the fork returns |

## `S-324` A Fiber collected as its run waits for a fork gives back what it holds

| Attribute | Value |
| --- | --- |
| refines | `S-249` |
| relates | `S-226`, `S-293` |

| Step | Statement |
| --- | --- |
| Given | a Fiber whose run waits for a fork, suspended by a trap handler that switches away for good |
| When | the fork returns and the collector frees the Fiber |
| Then | the Sandbox counts that run waiting no more. Its guest thread carries a later run, and a later fork goes on |

## `S-325` A run on a Fiber where a collected one stood is its own

| Attribute | Value |
| --- | --- |
| refines | `S-226` |
| relates | `S-231` |

| Step | Statement |
| --- | --- |
| Given | a Fiber collected while suspended in its run, which Ruby has yet to free |
| When | a new Fiber Ruby made at the same address runs a Sandbox, and the collector runs again |
| Then | the new Fiber's run answers and shares nothing with the collected one |

## `S-326` A trap handler's run raises while the run it interrupts waits for a guest thread

| Attribute | Value |
| --- | --- |
| refines | `S-289` |
| relates | `S-323`, `S-292` |

| Step | Statement |
| --- | --- |
| Given | a Thread whose run waits for a guest thread |
| When | a trap handler on that Thread starts a run |
| Then | it raises `Kobako::TrapError` saying no guest thread is free, as the interrupted run is handed the next one first. The interrupted run answers once another run ends |

## `S-327` A Fiber collected as its run waits leaves no descriptor open

| Attribute | Value |
| --- | --- |
| refines | `S-324` |
| relates | `S-226` |

| Step | Statement |
| --- | --- |
| Given | Fibers whose runs wait for a fork, or for a guest that computes. A trap handler switches away from each for good |
| When | the collector frees them |
| Then | the process holds no descriptor more than before those runs |

## `S-328` A finalizer's run answers while the run it interrupts looks for a descriptor

| Attribute | Value |
| --- | --- |
| refines | `S-317` |
| relates | `S-326` |

| Step | Statement |
| --- | --- |
| Given | a host process with one guest thread free, and no descriptor but those garbage holds |
| When | a run under a Fiber scheduler has Ruby collect that garbage, and a finalizer starts a run |
| Then | the finalizer's run answers, and then the interrupted one does. Neither waits for a guest thread the other holds |

## `S-329` A run on the Thread whose fork is under way raises

| Attribute | Value |
| --- | --- |
| refines | `S-249` |
| relates | `S-321`, `S-326` |

| Step | Statement |
| --- | --- |
| Given | a Thread whose fork stands in a `_fork` hook prepended before the first Sandbox |
| When | a trap handler, a finalizer, or the hook itself starts a run on that Thread |
| Then | it raises `Kobako::TrapError`, as the fork goes on only once that run returns. The fork goes on, and a later run answers. A run on another Fiber a scheduler runs waits for the fork instead |

## `S-330` A run takes the guest thread a Fiber of an ended Thread keeps

| Attribute | Value |
| --- | --- |
| refines | `S-285` |
| relates | `S-226`, `S-290`, `S-293` |

| Step | Statement |
| --- | --- |
| Given | runs that hold every guest thread, each on a Fiber a Service suspended, whose Thread then ended |
| Given | the Service answers the guest's script, or a guest block another Service called |
| When | a run starts on another Thread |
| Then | it answers, as those Fibers never go on. Where their Threads are living, it waits for them and has Ruby collect nothing |

## `S-331` A run from a finalizer at exit leaves the run it stands in alone

| Attribute | Value |
| --- | --- |
| refines | `S-289` |
| relates | `S-330`, `S-328` |

| Step | Statement |
| --- | --- |
| Given | an exiting process, one of its two guest threads kept by a suspended Fiber |
| When | a finalizer runs a Sandbox whose Service runs another |
| Then | the inner run raises `Kobako::TrapError` saying no guest thread is free. The outer one answers, and the process exits cleanly |

## `S-332` A run whose Fiber never returns to a guest block ends

| Attribute | Value |
| --- | --- |
| refines | `S-226` |
| relates | `S-330` |

| Step | Statement |
| --- | --- |
| Given | a Fiber suspended in a Service that a guest block called, the block standing in another Service |
| When | its Thread ends and the collector frees the Fiber |
| Then | that run ends and gives its guest thread back, however many blocks stand inside one another. A run after it answers |

## `S-333` A run yet to start on an ended Thread keeps no guest thread

| Attribute | Value |
| --- | --- |
| refines | `S-330` |
| relates | `S-293`, `S-324` |

| Step | Statement |
| --- | --- |
| Given | Fibers a Fiber scheduler never resumes, whose runs wait for a guest thread or a fork |
| When | their Threads end, each run is handed what it waited for, and a run starts on another Thread |
| Then | that run answers before Ruby collects those Fibers |

## `S-334` A fork left on an ended Thread holds no run back

| Attribute | Value |
| --- | --- |
| refines | `S-249` |
| relates | `S-330` |

| Step | Statement |
| --- | --- |
| Given | a `_fork` hook that suspends its Fiber, whose Thread then ends |
| When | a run starts on another Thread |
| Then | it answers, as that fork never goes on |

## `S-335` A run waiting for a fork leaves its Thread to other Fibers

| Attribute | Value |
| --- | --- |
| refines | `S-317` |
| relates | `S-249` |

| Step | Statement |
| --- | --- |
| Given | a Fiber scheduler, another Thread's fork under way, and a host with no descriptor free |
| When | a Fiber runs a Sandbox keeping the GVL, and another Fiber of that Thread lets the fork go on |
| Then | the fork goes on. The run answers, or raises `Kobako::TrapError` naming the host's refusal, and never keeps the other Fiber from running |

## `S-336` A run at exit raises behind the main Thread's Fibers

| Attribute | Value |
| --- | --- |
| refines | `S-285` |
| relates | `S-330`, `S-331` |

| Step | Statement |
| --- | --- |
| Given | an exiting process, every guest thread kept by a suspended Fiber of its main Thread |
| When | another Thread's `ensure` starts a run, and a finalizer then resumes those Fibers |
| Then | the run raises `Kobako::TrapError` saying no guest thread is free. Each Fiber's run answers, and the process exits cleanly |

## `S-337` A run at exit raises behind the main Thread's fork

| Attribute | Value |
| --- | --- |
| refines | `S-249` |
| relates | `S-334`, `S-336` |

| Step | Statement |
| --- | --- |
| Given | an exiting process, a `_fork` hook having suspended the main Thread's Fiber that forks |
| When | another Thread's `ensure` starts a run |
| Then | it raises `Kobako::TrapError`, as that fork goes on only once every other Thread ended. The process exits |

## `S-338` A run at exit waits for a guest thread that comes free

| Attribute | Value |
| --- | --- |
| refines | `S-285` |
| relates | `S-330`, `S-336` |

| Step | Statement |
| --- | --- |
| Given | an exiting process, a guest thread kept by a run going on, or by a Fiber whose Thread then ends |
| When | another Thread's `ensure` starts a run that waits for it |
| Then | the run answers, and the process exits |

## `S-339` A run reads more than its memory holds

| Attribute | Value |
| --- | --- |
| refines | `S-263` |

| Step | Statement |
| --- | --- |
| Given | a file, a socket, or responses holding far more than the default memory cap |
| When | a run reads them to the end, letting go of each read |
| Then | its memory peak stays within that cap |

## `S-340` What a script let go of unclosed takes no open file for long

| Attribute | Value |
| --- | --- |
| refines | `S-200` |
| relates | `NW-252` |

| Step | Statement |
| --- | --- |
| Given | a script that let go of more files or sockets than its caps hold, closing none |
| When | it opens a file, lists a directory, looks a name up, connects a socket, or sends an HTTP request |
| Then | the call lands, as CRuby collects and opens again |

## `S-341` A descriptor stays open while anything stands for it

| Attribute | Value |
| --- | --- |
| relates | `S-340` |

| Step | Statement |
| --- | --- |
| Given | a file or a socket, and a `dup` of it or an `IO` made from its number |
| When | either is let go of and collected |
| Then | the other still reads and writes |

## `S-342` Memory full of what a script let go of stops no call

| Attribute | Value |
| --- | --- |
| refines | `S-263` |
| relates | `S-339` |

| Step | Statement |
| --- | --- |
| Given | a run whose memory cap is full of Strings it let go of |
| When | it calls a Service, takes what one yields, or reads or writes a file, a socket, or a response |
| Then | the call lands. The guest collects and asks for the room again, as mruby does for its own. A Reply or a yielded value has room for a quarter of the run's growth, up to 256 KiB |

## `S-343` An interrupt landing as a yielded block answers is raised at the yield

| Attribute | Value |
| --- | --- |
| refines | `S-305` |
| relates | `S-242`, `S-304`, `S-310` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Service yields to the guest's block |
| When | a `Thread#kill`, a `throw`, or an exception reaches the Thread as the block runs. The block answers before it notices |
| Then | the Service's yield raises it in place of the answer, as it does for a block it stopped. The run ends there too, so when it landed changes nothing |

## `S-344` A run with an interrupt pending calls no Service

| Attribute | Value |
| --- | --- |
| relates | `S-343`, `S-230` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Thread took an interrupt as the guest computed |
| When | the guest calls a Service before it notices |
| Then | the Service never runs, as Ruby takes an interrupt before a method starts. The run ends and raises the interrupt |

## `S-345` An interrupt landing as a host object is asked is never lost

| Attribute | Value |
| --- | --- |
| relates | `S-307`, `S-343` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose host object raises an error, or stands for a Filesystem, an address, or an errno |
| When | an interrupt lands as kobako reads that error's class or message, or asks what the object answers |
| Then | the run ends and raises the interrupt, and outside a run the call given the object raises it. Neither reads it as an object that answers nothing |

## `S-346` A map key pays again for the values it holds

| Attribute | Value |
| --- | --- |
| refines | `S-204` |
| relates | `S-219` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the script answers a Hash whose key is an Array of more than half the values a payload may hold |
| Then | it fails as a Sandbox failure. Ruby hashes what a key holds for each map the key is nested through. The Rust SDK hashes no key, so it answers the map |

## `S-347` A Reply memory cannot hold is refused, never cut short

| Attribute | Value |
| --- | --- |
| relates | `S-342`, `JS-069` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose memory cap is 4 MiB, a Service answering a Hash, and one answering new Symbols |
| When | guest code calls either over and over, keeping every answer |
| Then | each Hash holds every pair and each Symbol stays one, until the run is refused more memory |

## `S-348` A map key pays for its bytes at each map it is nested through

| Attribute | Value |
| --- | --- |
| refines | `S-346` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the script answers a Hash keyed by an Array of a long String, nested as a key through more maps |
| Then | it fails as a Sandbox failure once the bytes hashed again pass what one message holds. The Rust SDK hashes no key, so it answers the map |

## `S-349` A Service yielding again as it unwinds keeps the exception that ended the run

| Attribute | Value |
| --- | --- |
| refines | `S-343` |
| relates | `S-304`, `S-305` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox, keeping or releasing the GVL, whose Service yields to the guest's block, and once more in its `ensure` |
| When | an exception that is no `StandardError`, a `throw`, or a `Thread#kill` ends the run in the first yield |
| Then | the second yield raises that exception again, so the caller gets it. After a `throw` or a kill it raises a `Kobako::TrapError`. That takes their place, as an error raised in a Ruby `ensure` does |

## `S-350` Memory running out ends an entrypoint and a block as it ends a script

| Attribute | Value |
| --- | --- |
| refines | `S-121` |
| relates | `S-263` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose memory cap is 4 MiB, and a script filling it while `any?` goes through an Array |
| When | an entrypoint does so, and a block a Service yields to |
| Then | each run raises `Kobako::MemoryLimitError`, at whichever element the memory ran out. A script rescuing it around the Service meets no other error |

## `S-351` A process exits cleanly past a run its Fiber left

| Attribute | Value |
| --- | --- |
| refines | `S-226` |
| relates | `S-331`, `S-336` |

| Step | Statement |
| --- | --- |
| Given | a Fiber of the main Thread suspended in a Service a run called, never resumed |
| When | the process exits |
| Then | it exits with the status it would have without that run |

## `S-352` A Fiber collected as its run waits leaves the process's own IO working

| Attribute | Value |
| --- | --- |
| refines | `S-324` |
| relates | `S-327` |

| Step | Statement |
| --- | --- |
| Given | Fibers on the main Thread whose runs wait for a fork, or for a guest that computes. A trap handler switches away from each for good |
| When | the collector frees them, and the Host App opens and closes pipes of its own |
| Then | each pipe closes without an error |
