# Guest IO

The three standard descriptors guest code reaches, and the surface it reads and writes them through.

### Why these scenarios

Guest code reads the standard input and writes the captured outputs and its own files, and reaches no others. The constraint is witnessed twice: where a stream is opened and where it is written through. A copy of a stream keeps its descriptor after the original closes it. The opening check alone is therefore only a courtesy.

The rest is fidelity. Bytes go out as bytes: inline and heap strings alike, zero bytes included. A String goes out unchanged, and anything else goes out through its string form.

The supplementary surface is spelled out one member at a time. A script written against the mruby IO it mirrors expects each member. A single collective assertion would let any one of them drift.

The host end of this surface belongs with the Sandbox behaviors. It covers which stream bytes land in, where they stop, and what survives a failed run.

## Includes

- `test/e2e/test_io_write.rb`
- `test/e2e/test_io_kernel.rb`
- `test/e2e/test_io_writers.rb`
- `test/e2e/test_io_rebound.rb`
- `test/e2e/test_io_state.rb`
- `test/e2e/test_io_access.rb`
- `test/e2e/test_io_wait.rb`
- `test/e2e/test_io_position.rb`
- `test/e2e/test_io_stdin.rb`
- `test/e2e/test_io_closed_standard.rb`
- `test/e2e/test_io_argf.rb`
- `test/e2e/test_network_socket_nonblock.rb`

## `IO-001` Only the standard descriptors and the guest's own files may be opened

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code constructs an IO over a descriptor that is neither standard nor one it opened |
| Then | the invocation fails with a message naming the descriptor constraint |

## `IO-002` Only writing is offered on a captured output descriptor

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code constructs an IO over a captured descriptor in a mode other than write |
| Then | the invocation fails with a message naming the mode constraint |

## `IO-003` The descriptor is checked where it is used, not only where it was given

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| Given | guest code that copied an opened file and closed the original |
| When | it writes through the copy |
| Then | the invocation fails with a message naming the descriptor constraint |

## `IO-004` The standard output stream reports its descriptor

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code reads the standard output stream's descriptor number |
| Then | it is 1 |

## `IO-005` The standard error stream reports its descriptor

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code reads the standard error stream's descriptor number |
| Then | it is 2 |

## `IO-006` Appending answers the stream, so it chains

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code appends to the standard output stream |
| Then | the append answers that same stream |

## `IO-007` A captured stream is not a terminal

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code asks the standard output stream whether it is a terminal |
| Then | it is not |

## `IO-008` Only standard error is synchronous to begin with

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code reads the sync flag of standard output and of standard error |
| Then | it is false for standard output and true for standard error, as CRuby's |

## `IO-009` Setting the sync flag answers what was assigned

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code assigns the standard output stream's sync flag |
| Then | the assignment answers the value assigned |

## `IO-010` The sync flag keeps what it was set to

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| Given | guest code that turned the standard output stream's sync flag off |
| When | it reads the flag back |
| Then | it is false |

## `IO-011` Flushing answers the stream

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code flushes the standard output stream |
| Then | the flush answers that same stream |

## `IO-012` A captured stream is open until the script closes it

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code asks the standard output stream whether it is closed |
| Then | it is not |

## `IO-013` The integer conversion is the descriptor number

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code converts the standard output stream to an Integer |
| Then | it is the stream's descriptor number |

## `IO-014` Appended bytes are captured like written ones

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code appends bytes to the standard output stream |
| Then | those bytes appear in the output capture |

## `IO-015` A short string reaches the capture whole

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code prints a string short enough to be stored inline |
| Then | the capture holds it byte for byte |

## `IO-016` A long string reaches the capture whole

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code prints a string too long to be stored inline |
| Then | the capture holds it byte for byte |

## `IO-017` A payload is bytes, not text up to the first zero

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code prints a string containing a zero byte |
| Then | the capture holds every byte including the zero |

## `IO-018` A string is written as it stands

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code prints a String |
| Then | the capture holds its bytes unchanged |

## `IO-019` Anything else is written as its string form

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code prints a value that is not a String |
| Then | the capture holds that value's string form |

## `IO-020` Formatting applies width and precision

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code formats a number with width and precision specifiers |
| Then | the invocation answers the formatted String |

## `IO-021` A String formats against a list of arguments

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code formats a String against an Array of arguments |
| Then | the invocation answers the interpolated String |

## `IO-022` Formatted printing reaches the capture

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code prints with a format string |
| Then | the capture holds the formatted bytes |

## `IO-023` Putting a character number writes that byte

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code puts a character by its number |
| Then | the capture holds that one byte |

## `IO-024` Putting a character does not touch standard error

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code puts a character |
| Then | the error capture is empty |

## `IO-025` A character number above a byte is taken modulo a byte

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code puts a character by a number larger than a byte |
| Then | the capture holds the low byte of that number |

## `IO-026` Putting a character answers that character

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code's last expression puts a character |
| Then | the invocation answers that character, as CRuby's `Kernel#putc` does |

## `IO-027` The Kernel writers are not callable on a receiver

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code calls a Kernel writer with an explicit receiver |
| Then | the invocation fails with the guest's no-method error |

## `IO-028` A refused Kernel writer writes nothing on its way out

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code calls a Kernel writer with an explicit receiver |
| Then | the output capture is empty |

## `IO-029` Putting a string writes its first character

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code puts a multi-character String |
| Then | the capture holds only its first character |

## `IO-030` Inspecting writes the inspect form, not the string form

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code inspects a Hash to the output stream |
| Then | the capture holds the Hash's inspect form |

## `IO-031` A long argument list is written to the end

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code writes a hundred and fifty arguments in one call |
| Then | the capture holds a line for every one of them |

## `IO-032` A list is flattened by what it is, not by its class

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code writes an instance of an Array subclass |
| Then | the capture holds one line per element |

## `IO-033` Putting nothing writes a line break

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code puts to the output stream with no arguments |
| Then | the capture holds a single line break |

## `IO-034` Writing several values writes each in order

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code writes several values to the output stream in one call |
| Then | the capture holds each value's string form in the order given |

## `IO-035` A mode neither a String nor an Integer raises TypeError

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code constructs an IO with a Symbol naming the write mode |
| Then | a type error is raised |

## `IO-036` A value written in one call is let go once it is written

| Attribute | Value |
| --- | --- |
| unverifiable | the arena grows on demand, so holding shows only in the memory peak |
| refines | `IO-034` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code writes many values to the output stream in one call |
| Then | each value's string form is released for collection once it is written |

## `IO-037` A stream shows no instance variable of its own

| Attribute | Value |
| --- | --- |
| relates | `IO-003` |

| Step | Statement |
| --- | --- |
| Given | a sandbox with a Mount |
| When | guest code lists the instance variables of the output stream and of an opened file |
| Then | both lists are empty |

## `IO-038` The sync flag reads back as the truth of what was set

| Attribute | Value |
| --- | --- |
| refines | `IO-010` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| Given | guest code that set the standard output stream's sync flag to a truthy value other than true |
| When | it reads the flag back |
| Then | it is true |

## `IO-039` A character number past a C int raises RangeError

| Attribute | Value |
| --- | --- |
| refines | `IO-025` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code puts a character by a number past a C `int`, through `Kernel` and through `$stdout` |
| Then | each raises `RangeError` and the capture holds nothing |

## `IO-040` An IO over a file this guest opened reads its mode as File.open does

| Attribute | Value |
| --- | --- |
| refines | `IO-035` |
| relates | `FL-026`, `FL-027` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose script opened a file beneath a read-write Mount |
| When | the script wraps that file's descriptor with `File::RDWR`, then with `zz` |
| Then | the first IO is built, and the second raises `ArgumentError` |

## `IO-041` An IO asking an access its file lacks raises EINVAL

| Attribute | Value |
| --- | --- |
| refines | `IO-040` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose script opened a file only to read |
| When | the script wraps that file's descriptor in a mode that writes |
| Then | the wrap raises `Errno::EINVAL` |

## `IO-042` An IO given no mode takes the access its file holds

| Attribute | Value |
| --- | --- |
| refines | `IO-040` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose script opened a file only to write |
| When | the script wraps that descriptor with no mode and with `nil`, then reads and writes |
| Then | each IO writes, and each read raises `IOError` |

## `IO-043` An IO given no mode over a captured descriptor writes

| Attribute | Value |
| --- | --- |
| refines | `IO-002` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code wraps the output descriptor with no mode and with `nil`, then writes |
| Then | the capture holds both writes |

## `IO-044` A script waits on a file and a captured stream as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `IO-042` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose script opened a file to read and another only to write |
| When | the script calls `wait_readable` and `wait_writable` on each file, on `$stdout`, and on a closed file |
| Then | a wait its stream is opened for answers the IO at once, as a file is always ready. A wait it is not opened for raises `IOError`, as `$stdout` does to read. The closed file raises `IOError` |

## `IO-045` A captured stream has no position

| Attribute | Value |
| --- | --- |
| relates | `IO-012` |

| Step | Statement |
| --- | --- |
| Given | a script writing to the standard output or error stream |
| When | it seeks, rewinds, reads the stream's position, or sets it |
| Then | each raises `Errno::ESPIPE`, as CRuby's does on a pipe |

## `IO-046` A copy whose original closed closes quietly

| Attribute | Value |
| --- | --- |
| relates | `IO-003` |

| Step | Statement |
| --- | --- |
| Given | a script holding a copy of a file whose original it closed |
| When | it closes the copy |
| Then | the close answers `nil` and the copy is closed, as CRuby's close does |

## `IO-047` A timeout CRuby refuses raises as CRuby's does

| Attribute | Value |
| --- | --- |
| refines | `IO-044` |

| Step | Statement |
| --- | --- |
| Given | a script waiting on `$stdout`, through `wait_writable` and `IO.select` |
| When | it gives a timeout of NaN, a negative number, infinity, a Float past 2 ** 63, or the Integer just below |
| Then | NaN, infinity, and the large Float raise `RangeError`, and the negative one `ArgumentError`, as CRuby's `rb_time_interval` refuses each. The Integer waits, as CRuby reads an Integer as itself. `IO.select` reads the timeout before the IOs it is given. It so refuses a bad one even over a socket holding buffered bytes |

## `IO-048` A character is read from a Float, and nothing else that is no number

| Attribute | Value |
| --- | --- |
| refines | `IO-025` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code puts a character by `65.0`, then by `:a` and by `nil` |
| Then | the first writes `A`, and the others raise `TypeError`, as CRuby's `NUM2CHR` reads one |

## `IO-049` The Kernel writers reach a rebound stream through its write

| Attribute | Value |
| --- | --- |
| relates | `IO-027` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose script rebinds `$stdout` and `$stderr` to objects answering only `write` |
| When | the script calls `print`, `printf`, `p`, `warn`, `puts`, and `putc` |
| Then | each reaches the rebound object's `write`, as CRuby's `rb_io_write` does. A `puts` or `putc` of the object's own is called instead |

## `IO-050` printf and warn take their arguments as CRuby's do

| Attribute | Value |
| --- | --- |
| refines | `IO-049` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | the script calls `printf` and `warn` bare, `printf` with `$stderr` first, and `warn` with `uplevel:` |
| Then | the bare calls write nothing, `printf` writes to standard error, and `warn` writes its message alone |

## `IO-051` An IO answers no p

| Attribute | Value |
| --- | --- |
| relates | `IO-027` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code calls `p` on `$stdout` |
| Then | it raises `NoMethodError`, as CRuby's IO defines no `p` |

## `IO-052` A closed IO answers nothing of its descriptor

| Attribute | Value |
| --- | --- |
| relates | `IO-012` |

| Step | Statement |
| --- | --- |
| Given | a sandbox with a Mount, and a file the script opened and closed |
| When | the script asks it for `fileno`, `tty?`, `sync`, `sync=`, and `flush` |
| Then | each raises `IOError`, as CRuby's `GetOpenFile` refuses a closed stream |

## `IO-053` An Array holding itself is put as a placeholder

| Attribute | Value |
| --- | --- |
| refines | `IO-032` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code puts an Array that holds itself |
| Then | the capture holds `[...]` on its own line, as CRuby's `rb_exec_recursive` writes |

## `IO-054` Putting a character converts as CRuby's NUM2CHR does

| Attribute | Value |
| --- | --- |
| refines | `IO-026` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code puts an object answering `to_int`, then `true` |
| Then | the capture holds that object's character, and `true` raises `TypeError` |

## `IO-055` warn writes a Hash it is handed as a message

| Attribute | Value |
| --- | --- |
| refines | `IO-050` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code warns with a Hash, then with a keyword `warn` does not take |
| Then | standard error holds the Hash, and the keyword raises `ArgumentError` |

## `IO-056` A count given as a Float drops its fraction, and NaN raises RangeError

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code writes a character by `65.9`, then by NaN and by an infinity |
| Then | the first writes `A`, and each other raises `RangeError`, as CRuby's `NUM2INT` reads a Float |

## `IO-057` A written value's string form is what its own `to_s` answers

| Attribute | Value |
| --- | --- |
| refines | `IO-019` |

| Step | Statement |
| --- | --- |
| Given | a guest whose `Integer#to_s` and `Symbol#to_s` answer `X` and `Y`, and an object whose `to_s` answers no String |
| When | guest code writes, prints, and puts them, and writes them to a file |
| Then | the Integers and the Symbol are written as `X` and `Y`. The object is written as its default description, as CRuby's `rb_obj_as_string` renders it |

### Standard input

A host app hands the standard input in through `Sandbox#open`; an invocation given none reads its end at once. The input is a pipe, so it answers as a pipe's read end does on Linux. A line read past its line keeps the rest for the next read, as CRuby's read buffer does.

A script may close a standard stream, as CRuby lets it. Its descriptor stays open, as CRuby keeps 0 to 2, so its reader sees the end once the process ends.

## `IO-058` The standard input stream reports descriptor 0

| Attribute | Value |
| --- | --- |
| relates | `IO-004` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code reads the standard input stream's descriptor number |
| Then | it is 0 |

## `IO-059` An invocation given no input reads its end at once

| Step | Statement |
| --- | --- |
| Given | a sandbox run with no input |
| When | guest code reads the standard input to its end |
| Then | it answers an empty String |
## `IO-060` An IO over the standard input reads

| Step | Statement |
| --- | --- |
| Given | a sandbox run with no input |
| When | guest code constructs an IO over descriptor 0 in mode `r` and reads a line |
| Then | the read answers nil |

## `IO-061` An IO over the standard input asked to write raises EINVAL

| Attribute | Value |
| --- | --- |
| refines | `IO-041` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code constructs an IO over descriptor 0 in mode `w` |
| Then | it raises `Errno::EINVAL` |

## `IO-062` The standard input has no position

| Attribute | Value |
| --- | --- |
| relates | `IO-045` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code asks the standard input for its position |
| Then | it raises `Errno::ESPIPE` |

## `IO-063` The standard input is not a terminal

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code asks the standard input whether it is a terminal |
| Then | it is not |

## `IO-064` A closed standard stream keeps its descriptor

| Attribute | Value |
| --- | --- |
| relates | `IO-076` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| Given | guest code that closed the standard input, output, and error |
| When | it opens a file, constructs an IO over each standard descriptor, and raises past its end |
| Then | the file takes none of the standard numbers and each IO reaches its stream, as CRuby keeps them open. The error reaches the standard error |

## `IO-069` The Kernel readers reach a rebound `$stdin`

| Attribute | Value |
| --- | --- |
| relates | `IO-049` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| Given | guest code that bound `$stdin` to an object answering `gets` |
| When | it calls `gets` |
| Then | the answer is that object's |

## `IO-070` gets reads the next line of `$stdin` and keeps it in `$_`

| Step | Statement |
| --- | --- |
| Given | a sandbox opened with two lines of input |
| When | guest code calls `gets` and reads `$_` |
| Then | both answer the first line |

## `IO-071` A line read leaves what followed it for the next read

| Step | Statement |
| --- | --- |
| Given | a sandbox opened with two lines of input |
| When | guest code reads a line, then reads the standard input to its end |
| Then | the second read answers the second line |

## `IO-072` readline at the end of the standard input raises EOFError

| Step | Statement |
| --- | --- |
| Given | a sandbox opened with one line of input |
| When | guest code calls `readline` twice |
| Then | the second call raises `EOFError` |

## `IO-073` readlines reads every line of `$stdin`

| Step | Statement |
| --- | --- |
| Given | a sandbox opened with two lines of input |
| When | guest code calls `readlines` |
| Then | it answers both lines in order |

## `IO-074` The end of the standard input is seen once its writer closes

| Step | Statement |
| --- | --- |
| Given | a sandbox opened with one line of input whose writer the host app closed |
| When | guest code reads the line, then asks whether the standard input is at its end |
| Then | it is |

## `IO-075` IO.select waits on the standard input

| Attribute | Value |
| --- | --- |
| relates | `RT-285` |

| Step | Statement |
| --- | --- |
| Given | a sandbox opened with a piped standard input the host app has not written yet |
| When | guest code selects the standard input, and the host app then writes to it |
| Then | the select waits until the bytes arrive, then answers it ready, and the read takes them |

## `IO-076` A closed standard output writes no more

| Attribute | Value |
| --- | --- |
| relates | `IO-012` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| When | guest code closes the standard output, then writes to it |
| Then | the stream reads closed and the write raises `IOError`, as CRuby's does |

## `IO-077` A copy never follows its descriptor into a later opening

| Attribute | Value |
| --- | --- |
| relates | `IO-003` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| Given | guest code that copied a file's stream, closed the original, and opened a file under its number |
| When | it writes through the copy |
| Then | the write raises naming the descriptor constraint, and the file stays empty |

## `IO-078` The Kernel readers read the files ARGV names, as ARGF does

| Attribute | Value |
| --- | --- |
| relates | `IO-070`, `PS-002` |

| Step | Statement |
| --- | --- |
| Given | a sandbox mounting two files |
| When | the host app opens a script calling `gets`, `readlines`, and `readline`, with the files and `-` after the program |
| Then | the lines come from each file in turn and `-` reads the standard input. Each name leaves `ARGV` as its file opens, and `readline` raises `EOFError` at the end. A name a script adds after reading the standard input is read next |

## `IO-079` warn reaches the standard error after `$stderr` closes

| Attribute | Value |
| --- | --- |
| relates | `IO-064` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| Given | guest code that closed `$stderr` |
| When | it warns, then rebinds `$stderr` to an object answering `write` and warns again |
| Then | both messages reach the standard error, as CRuby writes past its closed original to descriptor 2 |

## `IO-080` IO.select refuses an IO whose fileno no int holds

| Attribute | Value |
| --- | --- |
| relates | `IO-075` |

| Step | Statement |
| --- | --- |
| Given | a sandbox |
| Given | guest code whose `$stdout` answers a `fileno` of its own, past the largest `int` |
| When | it selects `$stdout` to write |
| Then | the select raises `RangeError`, as CRuby's `NUM2INT` refuses the number, and waits on no descriptor the number would wrap to |

## `IO-081` A wait on the standard input sees what a read already took

| Attribute | Value |
| --- | --- |
| refines | `IO-075` |

| Step | Statement |
| --- | --- |
| Given | a sandbox opened with a piped standard input holding two lines, its writer still open |
| When | guest code reads one line, then waits on the standard input |
| Then | the wait answers at once, as CRuby's asks its read buffer first, and the next read takes the second line |

## `IO-082` A writer refuses a stream with no write

| Attribute | Value |
| --- | --- |
| refines | `IO-049` |

| Step | Statement |
| --- | --- |
| Given | a script that set `$stdout` or `$stderr` to an object with no `write` |
| When | it calls a Kernel writer over that stream |
| Then | the call raises the `TypeError` CRuby raises at the assignment, since mruby assigns a global unasked |

## `IO-083` print with no argument writes the last line read

| Attribute | Value |
| --- | --- |
| relates | `IO-070` |

| Step | Statement |
| --- | --- |
| Given | a script whose `$_` holds a String, then `nil` |
| When | it calls `print` with no argument, through `Kernel` and through a stream |
| Then | the String is written, and `nil` writes nothing, as CRuby's `rb_io_print` does |

## `IO-084` puts takes apart what answers to_ary

| Attribute | Value |
| --- | --- |
| relates | `IO-053` |

| Step | Statement |
| --- | --- |
| Given | an object whose `to_ary` answers an Array |
| When | guest code puts it |
| Then | each element is written on its own line, as an Array's are |

## `IO-085` A reader a rebound `$stdin` lacks raises NoMethodError

| Attribute | Value |
| --- | --- |
| refines | `IO-069` |

| Step | Statement |
| --- | --- |
| Given | a script that bound `$stdin` to an object with no reader of its own |
| When | it calls `gets`, `readline`, or `readlines` |
| Then | the call raises `NoMethodError`, as CRuby's does |

## `IO-086` A call that moves nothing still asks how the stream was opened

| Attribute | Value |
| --- | --- |
| relates | `IO-001`, `FL-066` |

| Step | Statement |
| --- | --- |
| Given | a file open only to write, one open only to read, and `$stdin` |
| When | a script reads 0 bytes or a line of 0 from the first, and writes nothing to the others |
| Then | each raises `IOError`, as does a write of text to `$stdin`. One empty String writes 0 unasked, as CRuby's |

## `IO-087` The last line read is one for the whole script

| Attribute | Value |
| --- | --- |
| relates | `IO-070`, `IO-083` |

| Step | Statement |
| --- | --- |
| Given | a sandbox opened with two lines of input |
| When | a method calls `gets`, and its caller then reads `$_` |
| Then | the caller reads that line, where CRuby keeps one `$_` for each method |

## `IO-088` A line a stream reads is the last line read

| Attribute | Value |
| --- | --- |
| relates | `IO-087` |

| Step | Statement |
| --- | --- |
| Given | an open file and a socket holding two lines |
| When | a script calls `gets` or `readline` on either |
| Then | `$_` holds the line, and `nil` once `gets` meets the end, as CRuby's `rb_io_gets_m` keeps it |

## `IO-089` puts asks no host object what it is made of

| Attribute | Value |
| --- | --- |
| refines | `IO-084` |

| Step | Statement |
| --- | --- |
| Given | a host object, a bound constant, and a guest object whose `to_ary` comes from its `method_missing` alone |
| When | guest code puts each, and warns with one |
| Then | each is written by its string form, and no call reaches the host. CRuby takes the last apart |

## `IO-090` puts takes apart an Array nested to any depth

| Attribute | Value |
| --- | --- |
| refines | `IO-053` |

| Step | Statement |
| --- | --- |
| Given | an Array nested 20,000 levels deep, and an object whose `to_ary` answers an Array holding that object |
| When | guest code puts each |
| Then | the innermost element is written, and the object met again as `[...]` |

## `IO-091` A rebound write takes a line and its newline apart

| Attribute | Value |
| --- | --- |
| refines | `IO-049` |

| Step | Statement |
| --- | --- |
| Given | a script that bound `$stdout` to an object whose `write` takes any number of arguments |
| When | it calls `puts` and `p` |
| Then | the text and the newline each come in a call of their own, where CRuby hands both to one |

## `IO-092` puts ends where an Array its element shortened does

| Attribute | Value |
| --- | --- |
| refines | `IO-053` |

| Step | Statement |
| --- | --- |
| Given | an Array of three whose first element's `to_s` empties it |
| When | guest code puts it |
| Then | that element's line is the only one written |

## `IO-093` A write of one empty String asks nothing of a closed stream

| Attribute | Value |
| --- | --- |
| relates | `IO-086` |

| Step | Statement |
| --- | --- |
| Given | a file the script closed |
| When | it writes one empty String through `write`, `<<`, `print`, or `printf`, then two at once |
| Then | the first four answer as on an open stream, and the last raises `IOError` |
