# Process

A sandbox runs the guest as a process, as `Open3.popen3` runs a command. The host app holds the far end of each standard stream.

### Why these scenarios

A script that filters its input reads the standard input and writes the standard output as it goes. Neither `eval` nor `run` hands it a stream it can wait on. So `open` runs the guest beside the caller, and the caller feeds and drains it.

The guest takes its arguments as `ruby` does. A program comes from `-e` or a path, and every word after it lands in `ARGV`. The standard input is the script's data, never its source.

`$PROGRAM_NAME` starts as the same String as `$0`, but mruby has no global alias, so assigning one leaves the other.

mruby never sets `$!`, so a bare `abort` writes nothing before it ends with status 1.

A process ends with a status, as `Process::Status` reads it. A trap, a deadline, or a guest panic is no status of the script's own. So a status always means the script ended.

A guest binary may also be a command, which starts at an entry of its own and serves no script. The host hands it the same streams, arguments, and services.

### Frontend parity

Each frontend pins the scenarios its own surface shapes, as the parity harness stages no live pipes. A stream not captured is `nil` on Ruby's `Execution` and empty on Rust's, as each language idiom leaves it. A trap, a deadline, or a guest panic raises from Ruby's waiter and leaves Rust's `ExitStatus::code` `None`. Only a Codec writes a payload, so Rust's `Execution` carries an `exit!` as `Error::Exit`, which `ExitStatus::code` reads.

## Includes

- `test/e2e/test_sandbox_open.rb`
- `crates/kobako/tests/integration/process.rs`
- `test/e2e/test_sandbox_open_forked.rb`
- `test/e2e/test_sandbox_open_stopped.rb`
- `test/e2e/test_sandbox_open_out_of_descriptors.rb`
- `test/e2e/test_command.rb`
- `crates/kobako/tests/integration/command.rs`

## `PS-001` A process reads what the host app writes and writes what it reads

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens a script that echoes its input, writes a line, and closes its stdin |
| Then | the host app reads the line from its stdout, and the waiter answers exit status 0 |

## `PS-002` The words after the program reach ARGV

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens `-e` and a script with two more words, one of them past `--` |
| Then | the script reads both words in `ARGV`, in order |

## `PS-003` A program named by its path runs from a mount

| Attribute | Value |
| --- | --- |
| relates | `PS-002` |

| Step | Statement |
| --- | --- |
| Given | a sandbox mounting a directory that holds a script |
| When | the host app opens the script's path |
| Then | the script runs, with `$0` and `$PROGRAM_NAME` its path |

## `PS-004` An exception escaping the script ends it with status 1

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens a script that raises and leaves it unrescued |
| Then | the waiter answers exit status 1, and the stderr carries the message and the class |

## `PS-005` A process naming no program ends with status 2

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens no argument, or `-`, which `ruby` reads the program from the standard input for |
| Then | each answers exit status 2, since the standard input is never the source |

## `PS-006` A null standard input reads its end at once

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens a script reading its stdin, with `in: :null` |
| Then | the stdin it is handed is `nil`, and the script reads the end at once |

## `PS-007` A captured output lands on the status's `Execution`

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens a script printing a line, with `out: :capture` |
| Then | the stdout it is handed is `nil`, and the `Execution`'s stdout holds the line |

## `PS-008` A piped output is absent from the `Execution`

| Attribute | Value |
| --- | --- |
| relates | `PS-007` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens a script printing a line, with every stream piped |
| Then | the `Execution`'s stdout and stderr are `nil` |

## `PS-009` A process past its timeout raises from the waiter

| Step | Statement |
| --- | --- |
| Given | a sandbox with a short timeout |
| When | the host app opens a script waiting on its stdin, and never closes it |
| Then | the waiter's value raises `Kobako::TimeoutError`, as `eval` raises it |

## `PS-010` The block receives the `Context` before the process starts

| Step | Statement |
| --- | --- |
| Given | a sandbox binding a fillable service |
| When | the host app opens a script calling it, filling it through the block's `Context` |
| Then | the script reaches the object the block bound |

## `PS-011` A wait on a pipe counts as an I/O delay

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens a script reading its stdin, and closes it once the run waits |
| Then | `:waiting_runs` counted the run while it waited, and its usage holds an I/O delay |

## `PS-012` The host app stops a process it gave up

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens a script waiting on its stdin, then stops it, never closing the stdin |
| Then | the run ends at once, with no exit status |

## `PS-013` A piped output is not held to the output cap

| Attribute | Value |
| --- | --- |
| relates | `S-024` |

| Step | Statement |
| --- | --- |
| Given | a sandbox with a standard-output cap |
| When | the host app opens a script printing past the cap, with its stdout piped |
| Then | the host app reads every byte, since the cap bounds a capture the run holds |

## `PS-014` A wrong argument ends the process with status 1

| Attribute | Value |
| --- | --- |
| relates | `PS-005` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens an unknown switch, `-e` with no code, a missing path, a directory, or a refused path |
| Then | each ends with exit status 1, and the stderr names the mistake after the program name `kobako`, as `ruby` does |

## `PS-015` A script's exit ends the process with the status it gives

| Attribute | Value |
| --- | --- |
| relates | `PS-004` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens scripts calling `exit(3)`, `exit(true)`, `exit(false)`, `raise SystemExit`, and `exit(2**40)` |
| Then | each ends with exit status 3, 0, 1, 0, and 1; only the last writes, its `RangeError`, as `ruby` does |

## `PS-016` A script reads the status of an exit it rescues

| Attribute | Value |
| --- | --- |
| relates | `PS-015` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| Given | a script holding an object whose `to_int` answers 7 |
| When | it rescues `exit(3)`, `raise SystemExit`, `SystemExit.new(5)`, `exit` of that object, and `SystemExit.new(2.5)`, printing each `status` and `success?` |
| Then | the statuses read 3, 0, 5, 7, and 2, and only the second succeeds, as CRuby's `SystemExit` reads them |

## `PS-017` A script's `exit!` ends the process with the status it gives

| Attribute | Value |
| --- | --- |
| relates | `PS-015` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens scripts calling `exit!(0)`, `exit!(4)`, `exit!(false)`, `exit!`, and `exit!(2**40)` |
| Then | each ends with exit status 0, 4, 1, 1, and 1, as CRuby's does. Only the first succeeds, and the last raises `RangeError` first |

## `PS-018` A write to an output the host app stopped reading raises EPIPE

| Attribute | Value |
| --- | --- |
| relates | `PS-013` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens scripts printing in a loop, one rescuing and one not, then closes the stdout it reads |
| Then | each write raises `Errno::EPIPE`, as CRuby's does, so each run ends before its timeout. The unrescued one ends with status 1 and names the error on the stderr. No signal reaches a WASI guest, where `ruby` dies of SIGPIPE |

## `PS-019` A status past one byte ends the process with its low byte

| Attribute | Value |
| --- | --- |
| relates | `PS-015`, `PS-017` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens scripts calling `exit(256)`, `exit(-1)`, and `exit!(256)` |
| Then | each ends with exit status 0, 255, and 0, as Linux's `exit_group` keeps the low byte |

## `PS-020` An `exit!` status of 126 or more ends the process with it

| Attribute | Value |
| --- | --- |
| relates | `PS-017` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens a script calling `exit!(126)` |
| Then | the process ends with exit status 126, as `ruby` does |

## `PS-021` Each `-e` adds a line to the program

| Attribute | Value |
| --- | --- |
| relates | `PS-002` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens two `-e` switches, then `-e` with its code joined to it |
| Then | the lines run as one program, as `ruby` joins them |

## `PS-022` A script redefining SystemExit#status ends with the status its exit gave

| Attribute | Value |
| --- | --- |
| relates | `PS-015` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens scripts calling `exit(3)` after redefining `SystemExit#status` to answer 9, or to raise |
| Then | each ends with exit status 3 and writes nothing, as `ruby` reads the status its exit kept |

## `PS-023` A SystemExit raised with an `@status` past an int ends with its low byte

| Attribute | Value |
| --- | --- |
| refines | `PS-019` |
| relates | `PS-022` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens scripts raising a `SystemExit` whose `@status` was set to `2**40` or `2**33 + 5` |
| Then | each ends with exit status 0 or 5, its low byte, as mruby casts the `@status` it keeps |

## `PS-024` An escaping exception reaches a rebound `$stderr`

| Attribute | Value |
| --- | --- |
| relates | `PS-004`, `IO-049` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens a script that binds `$stderr` to `$stdout`, then raises |
| Then | the error reaches the standard output and the process ends with status 1, as `ruby` writes it there |

## `PS-025` A script's abort writes its message and ends with status 1

| Attribute | Value |
| --- | --- |
| relates | `PS-015`, `PS-016` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the host app opens scripts calling `abort("bye")`, and rescuing `abort("m")` to print its status and message |
| Then | the first writes `bye` to its stderr and ends with 1; the second prints `[1, "m"]`, as `ruby` does |

## `PS-026` A child forked once a process ended holds none of its pipes

| Attribute | Value |
| --- | --- |
| relates | `FS-222`, `NW-271` |

| Step | Statement |
| --- | --- |
| Given | a process that ended with output its host app has not read yet, and a child forked after it ended |
| When | the host app reads that stdout while the child lives |
| Then | it reads every byte and then the end, as a child's ended run leaves no writer behind |

## `PS-027` A process the memory budget stops ends as the budget's, not with a status

| Attribute | Value |
| --- | --- |
| relates | `OC-027` |

| Step | Statement |
| --- | --- |
| Given | a sandbox with a memory budget, and a script allocating past it without rescuing the `NoMemoryError` |
| When | the host app opens the script and waits on it |
| Then | the wait fails at the budget, as an `eval` of the script fails, and the process ends with no status |

## `PS-028` A process the host is out of descriptors for raises the host's refusal

| Attribute | Value |
| --- | --- |
| relates | `PS-001`, `FS-229` |

| Step | Statement |
| --- | --- |
| Given | a host process with room for a pipe's two ends and no more |
| When | the host app opens a script with its stdin piped |
| Then | the call raises `Errno::EMFILE`, as `Open3.popen3` raises it from its own |

## `PS-029` A process's failure raises from its waiter alone

| Attribute | Value |
| --- | --- |
| relates | `PS-009` |

| Step | Statement |
| --- | --- |
| Given | a host app aborting on any thread's exception, and a sandbox with a short timeout |
| When | the host app opens a script waiting on its stdin, and never closes it |
| Then | the caller's thread runs on, and the waiter's value raises `Kobako::TimeoutError`, as `Process.detach`'s waiter never takes the host app down |

## `PS-030` A process writing to an output never read raises at its timeout

| Attribute | Value |
| --- | --- |
| relates | `PS-009`, `PS-013` |

| Step | Statement |
| --- | --- |
| Given | a sandbox with a short timeout |
| When | the host app opens a script writing more than a pipe holds to its stdout, and never reads it |
| Then | the guest's write waits, and the waiter's value raises `Kobako::TimeoutError`, as a Linux pipe's writer waits for room |

## `PS-031` A command reads its arguments and input and writes its output

| Attribute | Value |
| --- | --- |
| relates | `PS-001`, `PS-002` |

| Step | Statement |
| --- | --- |
| Given | a sandbox over a command built against an older WASI 0.2 than the host's |
| When | the host app opens it with arguments and writes its input |
| Then | the command reads both, the arguments past the program name `kobako`. Its output reaches the host app, and it ends with status 0 |

## `PS-032` A command ends with the status it gives

| Attribute | Value |
| --- | --- |
| relates | `PS-015` |

| Step | Statement |
| --- | --- |
| Given | a sandbox over a command |
| When | the host app opens it, and it answers a failure or exits with a status |
| Then | a failure ends it with status 1, and an exit with the status it gave |

## `PS-033` A command calls a service

| Step | Statement |
| --- | --- |
| Given | a sandbox over a command importing the ABI's `upcall`, and a service bound to it |
| When | the command calls the service |
| Then | the service runs, and the command reads what it answered |

## `PS-034` A command serves no script

| Step | Statement |
| --- | --- |
| Given | a sandbox over a command |
| When | the host app evaluates a script or runs an entrypoint |
| Then | each fails naming the operation that starts a command, and the command never starts |

## `PS-035` A guest exporting a downcall is entered through it

| Attribute | Value |
| --- | --- |
| relates | `PS-034` |

| Step | Statement |
| --- | --- |
| Given | a sandbox over a guest binary exporting a command's entry beside its downcall |
| When | the host app runs an invocation |
| Then | the downcall answers it, and the command's entry never runs |

## `PS-036` A preview1 command runs over its mount's policy

| Attribute | Value |
| --- | --- |
| relates | `PS-031`, `RT-451` |

| Step | Statement |
| --- | --- |
| Given | a sandbox over a core module exporting `_start` and no downcall, with a mount and its policy |
| When | the host app opens it, and it reads a file beneath the mount |
| Then | it reads the file where the policy allows it, and ends with status 1 where the policy refuses |

## `PS-037` A command that never asks for its Preamble refuses a critical flag

| Attribute | Value |
| --- | --- |
| relates | `RT-458` |

| Step | Statement |
| --- | --- |
| Given | a sandbox over a command importing no `preamble`, setting a critical flag |
| When | the host app opens it |
| Then | the waiter raises the unsupported-flag failure, and the command never starts |

## `PS-038` A child forked before a process starts holds none of its pipes

| Attribute | Value |
| --- | --- |
| refines | `PS-026` |
| relates | `S-249` |

| Step | Statement |
| --- | --- |
| Given | a fork under way, and a process the host app opens meanwhile, which waits for it |
| When | the fork returns, and the host app reads the process's stdout while the child lives |
| Then | it reads every byte and then the end, as `Open3.popen3` closes a child's ends before it returns |

## `PS-039` A process stopped before it starts still ends its piped outputs

| Attribute | Value |
| --- | --- |
| refines | `PS-012` |

| Step | Statement |
| --- | --- |
| Given | a process the host app opened, its waiter yet to run |
| When | the host app kills the waiter, or raises into it |
| Then | each piped output reads its end |
