# Envelope

The bytes that say where a message goes and how it turned out. It also holds the fixed values both sides must already agree on to read them.

### Single implementation

This is the one tier with a single implementation. The envelope and the ABI's values are defined once, and both sides read that definition. So no second implementation witnesses anything here, as one does for the payload wire.

The byte layout itself answers for it instead: a fixed-layout field order pinned to specific bytes. A change that would leave one peer reading a different message cannot pass as a refactor.

The envelope is readable without a Codec, and the scenarios are written to keep it that way. A payload crosses as bytes the envelope never parses. So a payload that is not a value at all still arrives intact. Routing and attribution are read from the envelope's own fields alone.

### Wire violations

Every field is refused rather than repaired. Each of these is a wire violation:

- A length that overruns the message.
- A count larger than what follows it.
- An answer tag outside its operation's arms.
- A request tag or record kind the registry assigns to something else.
- A body on a request whose operation carries none.
- A record that appears once, repeated.
- A flag that is neither of its two values.

A reader that repaired one would leave the two peers disagreeing about what was sent. The refusals are declared beside the round-trips. A shape that only round-trips says nothing about what a reader does with bytes this writer would never emit.

### Forward compatibility

Forward-compatibility rules are declared as behavior rather than left to a version bump. A Fault or Unsupported kind this reader predates still delivers its message. A field this reader predates is skipped. A request tag the registry has not assigned is read as unknown, so it can be served or answered.

A Preamble record of a kind this reader predates is skipped when advisory and refused when critical. The sender marks which, since only it knows whether the record may lapse.

These rules let every other undefined value be a refusal. The extension point is named, so everything outside it can be closed.

## Includes

- `crates/kobako-transport/src/abi.rs`
- `crates/kobako-transport/src/envelope/*.rs`
- `crates/kobako-runtime/src/endpoint/cap.rs`
- `crates/kobako-runtime/src/endpoint/invoke.rs`
- `crates/kobako-wasmtime/src/canonical.rs`
- `test/e2e/test_component_message_past_cap.rb`
- `wasm/kobako-core/src/preamble.rs`
- `crates/kobako/src/snippet.rs`
- `crates/kobako/src/catalog.rs`

## `WE-003` Every field the envelope is built from round-trips

| Step | Statement |
| --- | --- |
| Given | each kind of field the envelope is written from |
| When | they are written and read back |
| Then | each arrives as it was given |

## `WE-004` A number crosses big-endian

| Step | Statement |
| --- | --- |
| Given | a number written to the envelope |
| When | the bytes are read |
| Then | the most significant byte comes first |

## `WE-005` A length running past the message is refused

| Step | Statement |
| --- | --- |
| Given | a field declaring more bytes than the message carries |
| When | it is read |
| Then | it is refused rather than truncated |

## `WE-006` A count the message cannot satisfy is refused

| Step | Statement |
| --- | --- |
| Given | a list declaring more elements than the message could carry |
| When | it is read |
| Then | it is refused before anything is allocated for it |

## `WE-007` Text that is not text is refused

| Step | Statement |
| --- | --- |
| Given | a text field carrying bytes that are not text |
| When | it is read |
| Then | it is refused |

## `WE-008` Bytes past the last field are refused

| Step | Statement |
| --- | --- |
| Given | a message carrying bytes past its last field |
| When | it is read to the end |
| Then | it is refused as a framing desync |

## `WE-009` A Call naming a constant path round-trips

| Step | Statement |
| --- | --- |
| Given | a Call whose target is a constant path |
| When | it is written and read back |
| Then | it arrives as it was given |

## `WE-010` A Call naming a capability reference round-trips

| Step | Statement |
| --- | --- |
| Given | a Call whose target is a capability reference |
| When | it is written and read back |
| Then | it arrives as it was given |

## `WE-011` A payload the envelope cannot read still crosses

| Step | Statement |
| --- | --- |
| Given | a Call whose payload is not a value any Codec would write |
| When | it is written and read back |
| Then | the payload arrives unchanged |

## `WE-012` A constant-path Call's byte layout is fixed

| Step | Statement |
| --- | --- |
| Given | a Call whose target is a constant path |
| When | it is written |
| Then | the bytes are the path's kind, then target, method, block flag, and payload in that order |

## `WE-013` A Call naming a capability reference carries the bare id

| Step | Statement |
| --- | --- |
| Given | a Call whose target is a capability reference |
| When | it is written |
| Then | the id follows the kind byte on its own, with no length before it |

## `WE-014` A target kind that is neither is refused

| Step | Statement |
| --- | --- |
| Given | a Call whose target kind is neither a path nor a capability reference |
| When | it is read |
| Then | it is refused |

## `WE-015` The invalid reference id is refused in the target position

| Step | Statement |
| --- | --- |
| Given | a Call targeting the reference id that stands for none |
| When | it is read |
| Then | it is refused |

## `WE-016` A block flag that is neither of its values is refused

| Step | Statement |
| --- | --- |
| Given | a Call whose block flag is neither set nor clear |
| When | it is read |
| Then | it is refused rather than read as either |

## `WE-017` A Call whose target overruns the message is refused

| Step | Statement |
| --- | --- |
| Given | a Call whose target length runs past the message |
| When | it is read |
| Then | it is refused rather than truncated |

## `WE-018` Every Reply arm round-trips

| Step | Statement |
| --- | --- |
| Given | a Reply on each of its arms |
| When | each is written and read back |
| Then | each arrives as it was given |

## `WE-019` An empty answer is an answer

| Step | Statement |
| --- | --- |
| Given | a Reply whose body carries nothing |
| When | it is read |
| Then | it arrives as an empty body rather than a truncation |

## `WE-020` A Reply tag outside its arms is refused

| Step | Statement |
| --- | --- |
| Given | a Reply tagged as none of its arms |
| When | it is read |
| Then | it is refused |

## `WE-021` A Reply carrying nothing at all is refused

| Step | Statement |
| --- | --- |
| Given | a Reply of no length |
| When | it is read |
| Then | it is refused rather than read as a missing tag |

## `WE-022` Every live arm of a yield's Reply round-trips

| Step | Statement |
| --- | --- |
| Given | a yield's Reply on each arm the wire still serves |
| When | each is written and read back |
| Then | each arrives as it was given |

## `WE-024` A yield tag outside the live set is refused

| Step | Statement |
| --- | --- |
| Given | a yield's Reply tagged outside the arms the wire serves |
| When | it is read |
| Then | it is refused |

## `WE-025` Each Reply arm's tag byte is fixed

| Step | Statement |
| --- | --- |
| Given | a Reply on each of its arms |
| When | each is written |
| Then | each carries its own tag byte followed by that arm's body alone |

## `WE-026` Each yield arm's tag byte is fixed

| Step | Statement |
| --- | --- |
| Given | a yield's Reply on each live arm |
| When | each is written |
| Then | each carries the tag byte that arm is assigned |

## `WE-027` An Outcome carrying a value round-trips

| Step | Statement |
| --- | --- |
| Given | an Outcome on its succeeding arm |
| When | it is written and read back |
| Then | it arrives as it was given |

## `WE-028` A Panic round-trips

| Step | Statement |
| --- | --- |
| Given | an Outcome carrying a Panic |
| When | it is written and read back |
| Then | it arrives as it was given |

## `WE-029` A Panic offering a correction carries its names in order

| Step | Statement |
| --- | --- |
| Given | a Panic offering the names the caller could have meant |
| When | it is written and read back |
| Then | the names arrive in the order they were given |

## `WE-030` A Panic offering no correction decodes as an empty list

| Step | Statement |
| --- | --- |
| Given | a Panic with no name to offer |
| When | it is read |
| Then | the list is present and empty rather than a refusal |

## `WE-031` Attribution is read from the origin alone

| Step | Statement |
| --- | --- |
| Given | a Panic written with a side of the boundary named as its origin |
| When | it is read |
| Then | it attributes to that side |

## `WE-032` Bytes past a Panic's last field are refused

| Step | Statement |
| --- | --- |
| Given | a Panic carrying bytes past the names it offers |
| When | it is read |
| Then | it is refused as a framing desync |

## `WE-033` An origin outside the reserved set attributes to the Sandbox

| Step | Statement |
| --- | --- |
| Given | a Panic whose origin is outside the set this reader knows |
| When | it is read |
| Then | it attributes to the Sandbox |

## `WE-034` The succeeding arm's tag byte is fixed

| Step | Statement |
| --- | --- |
| Given | an Outcome on its succeeding arm |
| When | it is written |
| Then | the tag byte is followed by the value alone |

## `WE-035` A Panic's field order is fixed

| Step | Statement |
| --- | --- |
| Given | an Outcome carrying a Panic |
| When | it is written |
| Then | the origin stands before the Error Record |

## `WE-036` An Outcome carrying nothing is refused

| Step | Statement |
| --- | --- |
| Given | an Outcome of no length |
| When | it is read |
| Then | it is refused |

## `WE-037` An Outcome tag outside its arms is refused

| Step | Statement |
| --- | --- |
| Given | an Outcome tagged as none of its arms |
| When | it is read |
| Then | it is refused |

## `WE-038` Every Fault kind round-trips

| Step | Statement |
| --- | --- |
| Given | a Fault of each kind |
| When | each is written and read back |
| Then | each arrives as it was given |

## `WE-039` A Fault kind this reader predates still delivers its message

| Step | Statement |
| --- | --- |
| Given | a Fault of a kind added after this reader was built |
| When | it is read |
| Then | the message arrives under the undefined kind |

## `WE-040` A Fault field this reader predates is skipped

| Step | Statement |
| --- | --- |
| Given | a Fault carrying a field added after this reader was built |
| When | it is read |
| Then | the fields this reader knows arrive unchanged |

## `WE-041` The Fault byte layout is kind then message

| Step | Statement |
| --- | --- |
| Given | a Fault |
| When | it is written |
| Then | the kind stands before the message |

## `WE-042` A Fault kind's name reads back as the same kind

| Step | Statement |
| --- | --- |
| Given | the name of each Fault kind |
| When | each name is read |
| Then | each resolves to the kind it names |

## `WE-043` A Fault name this build predates resolves to no kind

| Step | Statement |
| --- | --- |
| Given | a Fault name this build does not know |
| When | it is read |
| Then | it resolves to no kind |

## `WE-044` A Run round-trips

| Step | Statement |
| --- | --- |
| Given | a Run naming an entrypoint and carrying its arguments |
| When | it is written and read back |
| Then | it arrives as it was given |

## `WE-045` A Run carrying no arguments round-trips

| Step | Statement |
| --- | --- |
| Given | a Run whose payload carries nothing |
| When | it is read |
| Then | it arrives empty rather than as a truncation |

## `WE-046` The Run byte layout is fixed

| Step | Statement |
| --- | --- |
| Given | a Run |
| When | it is written |
| Then | its fields stand in the order both peers read them in |

## `WE-047` An Error Record round-trips

| Step | Statement |
| --- | --- |
| Given | an Error Record |
| When | it is written and read back |
| Then | it arrives as it was given |

## `WE-048` A failure with no backtrace round-trips

| Step | Statement |
| --- | --- |
| Given | an Error Record whose backtrace carries nothing |
| When | it is read |
| Then | the backtrace is present and empty rather than a refusal |

## `WE-049` The Error Record byte layout is name, message, then backtrace

| Step | Statement |
| --- | --- |
| Given | an Error Record |
| When | it is written |
| Then | the name stands before the message, and the message before the backtrace |

## `WE-050` A Preamble with nothing set up counts no records

| Step | Statement |
| --- | --- |
| Given | a Sandbox that has bound, preloaded, and flagged nothing |
| When | its Preamble is written and read back |
| Then | it counts no records and reads back empty |

## `WE-051` Every binding path round-trips

| Step | Statement |
| --- | --- |
| Given | a binding at each shape of path a Sandbox accepts |
| When | the Preamble is written and read back |
| Then | each path arrives as it was given |

## `WE-052` Both preload kinds round-trip in order

| Step | Statement |
| --- | --- |
| Given | preloads of both kinds |
| When | the Preamble is written and read back |
| Then | they arrive in the order they were given |

## `WE-053` A record the Preamble leaves out reads as empty

| Step | Statement |
| --- | --- |
| Given | a Preamble carrying neither bindings nor preloads |
| When | it is read |
| Then | both read as empty |

## `WE-054` The Preamble is a counted list of records

| Step | Statement |
| --- | --- |
| Given | a Preamble carrying bindings and a flag |
| When | it is written |
| Then | a count stands first, then each record's criticality, kind, and length-prefixed body |

## `WE-055` A preload entry's shape is fixed

| Step | Statement |
| --- | --- |
| Given | a preload |
| When | the Preamble is written |
| Then | the entry's fields stand in the order both peers read them in |

## `WE-056` A preload kind that is neither is refused

| Step | Statement |
| --- | --- |
| Given | a preload whose kind is neither of the two the Preamble serves |
| When | the Preamble is read |
| Then | it is refused |

## `WE-057` A count the Preamble cannot satisfy is refused

| Step | Statement |
| --- | --- |
| Given | a Preamble counting more records or preloads than it carries |
| When | it is read |
| Then | it is refused before anything is allocated for it |

## `WE-058` Bytes past a Preamble's last field are refused

| Step | Statement |
| --- | --- |
| Given | a Preamble carrying bytes past its last record, or past a record body's last field |
| When | it is read |
| Then | it is refused as a framing desync |

## `WE-059` A transfer at the cap is admitted

| Step | Statement |
| --- | --- |
| Given | a transfer of no bytes, and one of exactly the size cap |
| When | each length is checked |
| Then | each is admitted |

## `WE-060` A transfer past the cap is refused

| Step | Statement |
| --- | --- |
| Given | a transfer one byte past the size cap |
| When | its length is checked |
| Then | it is refused |

## `WE-061` A buffer the guest names is read half-open

| Step | Statement |
| --- | --- |
| Given | a pointer and a length inside the guest's memory |
| When | the range is taken |
| Then | it ends one past its last byte |

## `WE-062` A buffer of no length is read at any pointer inside memory

| Step | Statement |
| --- | --- |
| Given | a pointer inside the guest's memory and a length of nothing |
| When | the range is taken |
| Then | it is empty rather than refused |

## `WE-063` A pointer and length that overflow are refused

| Step | Statement |
| --- | --- |
| Given | a pointer and a length whose sum cannot be held |
| When | the range is taken |
| Then | it is refused |

## `WE-064` A buffer ending past the guest's memory is refused

| Step | Statement |
| --- | --- |
| Given | a pointer and a length ending past the guest's memory |
| When | the range is taken |
| Then | it is refused |

## `WE-068` Every answer's ok arm carries the same tag

| Step | Statement |
| --- | --- |
| Given | a Reply, a yield's Reply, a compile's Reply, and an Outcome, each on its ok arm |
| When | each is written |
| Then | all four carry the one tag byte the registry gives ok |

## `WE-069` An Unsupported answer round-trips on every operation

| Step | Statement |
| --- | --- |
| Given | a Reply, a yield's Reply, a compile's Reply, and an Outcome, each answering as unsupported |
| When | each is written and read back |
| Then | each arrives as it was given |

## `WE-070` An Unsupported kind this reader predates still delivers its message

| Step | Statement |
| --- | --- |
| Given | an Unsupported whose kind this reader does not know |
| When | it is read |
| Then | it reads as the one kind defined, with its message intact |

## `WE-071` A request carries its operation in its first byte

| Step | Statement |
| --- | --- |
| Given | an eval, a run, a yield, a compile, a main, a call, a span entry, and a span exit request |
| When | each is written |
| Then | each opens with its operation's tag, followed by its body alone |

## `WE-072` A request tag the registry has not assigned is read as unknown

| Step | Statement |
| --- | --- |
| Given | a request under a tag the registry has not assigned |
| When | it is read |
| Then | it reads as unknown with its tag and body intact |

## `WE-073` A request carrying nothing is refused

| Step | Statement |
| --- | --- |
| Given | a request of no length |
| When | it is read |
| Then | it is refused |

## `WE-074` A request under the invalid tag is refused

| Step | Statement |
| --- | --- |
| Given | a request under tag `0x00` |
| When | it is read |
| Then | it is refused |

## `WE-075` A request under a tag assigned elsewhere is refused

| Attribute | Value |
| --- | --- |
| refines | `WE-072` |
| relates | `WE-074` |

| Step | Statement |
| --- | --- |
| Given | a request under the other direction's request tag or an answer's arm |
| When | it is read |
| Then | it is refused rather than read as unknown |

## `WE-076` An unknown request cannot take an assigned tag

| Attribute | Value |
| --- | --- |
| relates | `WE-075` |

| Step | Statement |
| --- | --- |
| Given | an assigned tag or tag `0x00` |
| When | an unknown request tag is made from it |
| Then | it is refused |

## `WE-077` An advisory record of an unknown kind is skipped

| Step | Statement |
| --- | --- |
| Given | an advisory record whose kind the registry has not assigned, among known records |
| When | the Preamble is read |
| Then | the record is skipped and the others arrive intact |

## `WE-078` A critical record of an unknown kind is refused

| Attribute | Value |
| --- | --- |
| relates | `WE-077` |

| Step | Statement |
| --- | --- |
| Given | a critical record whose kind the registry has not assigned |
| When | the Preamble is read |
| Then | it is refused |

## `WE-079` A record of a kind assigned elsewhere is refused

| Attribute | Value |
| --- | --- |
| refines | `WE-077` |
| relates | `WE-075` |

| Step | Statement |
| --- | --- |
| Given | an advisory record whose kind the registry assigns to a request, an answer, or nothing |
| When | the Preamble is read |
| Then | it is refused rather than skipped |

## `WE-080` A record that appears once is refused when repeated

| Step | Statement |
| --- | --- |
| Given | a Preamble carrying two binding records, or two preload records |
| When | it is read |
| Then | it is refused |

## `WE-081` Flags round-trip with their criticality in order

| Step | Statement |
| --- | --- |
| Given | a critical flag and an advisory flag carrying a value |
| When | the Preamble is written and read back |
| Then | each arrives in order, with its value and criticality |

## `WE-082` A criticality that is neither value is refused

| Step | Statement |
| --- | --- |
| Given | a record whose criticality is neither advisory nor critical |
| When | the Preamble is read |
| Then | it is refused |

## `WE-083` Records read the same in any order

| Step | Statement |
| --- | --- |
| Given | the same records written in two orders |
| When | each Preamble is read |
| Then | both read as the same Preamble |

## `WE-084` A compile request carrying a body is refused

| Attribute | Value |
| --- | --- |
| relates | `WE-071` |

| Step | Statement |
| --- | --- |
| Given | a compile request with bytes after its tag |
| When | it is read |
| Then | it is refused |

## `WE-085` Every arm of a compile's Reply round-trips

| Attribute | Value |
| --- | --- |
| relates | `WE-022` |

| Step | Statement |
| --- | --- |
| Given | a compile's Reply on each of its arms |
| When | each is written and read back |
| Then | each arrives as it was given |

## `WE-086` Each compile arm's tag byte is fixed

| Attribute | Value |
| --- | --- |
| relates | `WE-085`, `WE-026` |

| Step | Statement |
| --- | --- |
| Given | a compile's Reply on each of its arms |
| When | each is written |
| Then | each carries its own tag byte followed by that arm's body alone |

## `WE-087` A compile tag outside its arms is refused

| Attribute | Value |
| --- | --- |
| relates | `WE-085`, `WE-024` |

| Step | Statement |
| --- | --- |
| Given | a compile's Reply tagged outside its arms, or of no length |
| When | it is read |
| Then | it is refused |

## `WE-088` A compiled answer with bytes past its list is refused

| Attribute | Value |
| --- | --- |
| relates | `WE-085` |

| Step | Statement |
| --- | --- |
| Given | a compile's ok Reply with bytes after its bytecode list |
| When | it is read |
| Then | it is refused rather than read short |

## `WE-089` A compiled answer of another length leaves nothing compiled

| Attribute | Value |
| --- | --- |
| relates | `WE-085`, `S-187` |

| Step | Statement |
| --- | --- |
| Given | a compile's ok Reply whose bytecode count differs from the Preamble's source snippets |
| When | the host reads it |
| Then | nothing is compiled |

## `WE-090` An Unsupported field this reader predates is skipped

| Attribute | Value |
| --- | --- |
| relates | `WE-040`, `WE-070` |

| Step | Statement |
| --- | --- |
| Given | an Unsupported carrying a field added after this reader was built |
| When | it is read |
| Then | its message arrives unchanged |

## `WE-091` A reference id past the wire's range is refused in the target position

| Attribute | Value |
| --- | --- |
| refines | `WE-015` |

| Step | Statement |
| --- | --- |
| Given | a Call targeting a reference id above `0x7fff_ffff`, which no table issues |
| When | it is read |
| Then | it is refused |

## `WE-092` A return area names its answer's place first and its length second

| Step | Statement |
| --- | --- |
| Given | an answer written into guest memory |
| When | the return area naming it is read |
| Then | the first little-endian u32 is the answer's place and the second its length |

## `WE-093` A return area the guest cannot hold is refused

| Attribute | Value |
| --- | --- |
| refines | `WE-092` |

| Step | Statement |
| --- | --- |
| Given | a return area off its 4-byte alignment, or reaching past guest memory |
| When | it is read or written |
| Then | it is refused before any answer is copied |

## `WE-094` A span exit carries each field with its kind before its value

| Attribute | Value |
| --- | --- |
| relates | `WE-071` |

| Step | Statement |
| --- | --- |
| Given | a span exit with a nil, a boolean, an integer, a float, and a text field |
| When | it is written |
| Then | each field is its key, then its kind byte, then its value |

## `WE-095` A span exit whose field kind the registry has not assigned is refused

| Attribute | Value |
| --- | --- |
| refines | `WE-094` |

| Step | Statement |
| --- | --- |
| Given | a span exit with a field of kind 5 |
| When | it is read |
| Then | the read is refused |

## `WE-096` A main request carrying a body is refused

| Attribute | Value |
| --- | --- |
| relates | `WE-071`, `WE-084` |

| Step | Statement |
| --- | --- |
| Given | a main request with bytes after its tag |
| When | it is read |
| Then | it is refused |

## `WE-097` A length past the width of its prefix is refused when written

| Attribute | Value |
| --- | --- |
| relates | `WE-005`, `WE-060` |

| Step | Statement |
| --- | --- |
| Given | a field or a count longer than the four bytes that prefix it can name |
| When | it is written |
| Then | the write is refused rather than naming a shorter length |
