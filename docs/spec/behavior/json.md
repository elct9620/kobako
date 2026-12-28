# Guest JSON

What the guest's JSON surface reads, what it writes, and what it refuses to let across.

### Purpose

The guest has no JSON support of its own. This capability gives it a `JSON` module. Guest code then reads response bodies and builds request bodies inside the sandbox. That is the natural shape of a script that makes API calls.

JSON adds no wire type and no host code. A value the guest returns crosses as any other return value does.

### CRuby fidelity

The surface is a chosen subset of CRuby's `JSON` module, and it adds nothing of its own. Within it, behavior is CRuby's unless a scenario states otherwise. The parser is a memory-safe one, and which parser it is stays outside this contract.

```
JSON module          parse(str, **opts), generate(obj), pretty_generate(obj)
parse options        symbolize_names:
serialization hook   Object#as_json
errors               JSON::JSONError, JSON::ParserError, JSON::GeneratorError
```

The rest of CRuby's `JSON` API stays out: `dump`, `load`, `unsafe_load`, `load_file`, `parse!` and `JSON[]`. An object shapes its output through the value-returning `as_json` hook, never a `to_json` string splice. So the capability, not the object, owns escaping. The indented layout is the capability's own and need not match another `pretty_generate` byte for byte.

### Value refusals

Reading and writing JSON is compute the guest does on its own. The scenarios follow what each direction produces and, more importantly, what each refuses.

The guest refuses a value with no JSON form rather than approximating it. Such values include a number that is not finite and bytes that are not text. A key that is not a scalar is another. An integer of any length has a form, so it reads and writes exactly.

### Capability boundary

The boundary scenarios are the reason this surface can be offered at all. Parsing yields data and never a capability, whatever the document is shaped like. Generating refuses a capability reference wherever it sits: bare, nested in what an object opted in, or as a key. The guest makes that refusal itself and does not ask the host what to do with it.

The depth bound is witnessed on both directions at the same depth. A reader and a writer that disagree about it would let in a document that cannot be written back out.

## Includes

- `test/e2e/json/*.rb`

## `JS-001` Every JSON value reads as its native counterpart

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a document holding each JSON value kind |
| Then | each maps to its native type, with String keys |

## `JS-002` A document need not be a container

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a bare JSON number |
| Then | it yields that scalar |

## `JS-003` Object members keep the order they were written in

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses an object whose members are not in sorted order |
| Then | the resulting Hash carries them in the document's order |

## `JS-004` Malformed input is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a document that is not JSON |
| Then | a parser error is raised |

## `JS-005` The guest may carry on past a parse failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code rescues the parser error and returns a value |
| Then | the invocation answers that value |

## `JS-006` An integer that fits stays an integer

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses the largest value the signed 64-bit range holds |
| Then | it yields an Integer |

## `JS-007` A small negative integer stays an integer

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a small negative integer |
| Then | it yields that Integer |

## `JS-009` An integer past exact Float range stays an exact Integer

| Attribute | Value |
| --- | --- |
| refines | `JS-006` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses an integer one past the largest a Float represents exactly |
| Then | it yields that Integer |

## `JS-010` An integer past 64 bits stays an exact Integer

| Attribute | Value |
| --- | --- |
| refines | `JS-009` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses integers past the 64-bit and the 128-bit ranges |
| Then | each yields that exact Integer |

## `JS-011` A JSON real reads as a Float

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a JSON real |
| Then | it yields a Float |

## `JS-012` Exponent form is a real like any other

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a real written in exponent form |
| Then | it yields a Float |

## `JS-013` Asking for Symbol keys gets them at every level

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a nested document asking for symbolized names |
| Then | every object at every level is keyed by Symbols |

## `JS-014` Keys are Strings unless asked otherwise

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a document without asking for symbolized names |
| Then | the keys are Strings |

## `JS-015` Asking for Strings explicitly gets Strings

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a document asking for symbolized names to be off |
| Then | the keys are Strings |

## `JS-016` An option is read by its name, not by its spelling

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a document passing the symbolize option under a String key |
| Then | the keys are Strings |

## `JS-017` Symbolizing touches keys and nothing else

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a document with String values asking for symbolized names |
| Then | the values are still Strings |

## `JS-018` Native values write as compact JSON

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a structure of native values |
| Then | it emits compact, well-formed JSON |

## `JS-019` A control character is written as its escape

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a String holding control characters |
| Then | each appears as its JSON escape |

## `JS-020` What was escaped reads back as what it was

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses back what it generated from a String needing escapes |
| Then | it recovers the original String |

## `JS-021` A Symbol is written as its name

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a structure using a Symbol as key and as value |
| Then | each appears as that Symbol's name |

## `JS-022` An Integer key is written as a String

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Hash keyed by an Integer |
| Then | the key appears as that Integer's string form |

## `JS-023` A Float key is written as a String

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Hash keyed by a Float |
| Then | the key appears as that Float's string form |

## `JS-024` A key that is not a scalar has no string form to take

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Hash keyed by a container |
| Then | a generator error is raised |

## `JS-025` A number JSON cannot write is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Float that is not a finite number |
| Then | a generator error is raised |

## `JS-026` A String that is not text is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a String whose bytes are not valid text |
| Then | a generator error is raised |

## `JS-027` A Symbol whose name is not text is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Symbol whose name is not valid text |
| Then | a generator error is raised |

## `JS-028` An Array subclass is written as an array

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from an instance of an Array subclass |
| Then | it emits a JSON array |

## `JS-029` A Hash subclass is written as an object

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from an instance of a Hash subclass |
| Then | it emits a JSON object |

## `JS-030` A String subclass is written as a string

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from an instance of a String subclass |
| Then | it emits a JSON string |

## `JS-031` Pretty printing indents, and leaves empty containers alone

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code pretty-prints a structure holding empty containers |
| Then | it emits the indented layout with those containers inline |

## `JS-032` Pretty printing changes the layout and not the document

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses back what it pretty-printed |
| Then | it recovers the same tree |

## `JS-033` An object opts in by saying what it is

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from an object whose opt-in hook answers a native value |
| Then | it emits that value's JSON |

## `JS-034` What the opt-in hook answers is encoded like anything else

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from an object whose opt-in hook answers a structure |
| Then | it emits that structure's JSON |

## `JS-035` An object that never opted in is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a plain object |
| Then | a generator error is raised |

## `JS-036` Only the opt-in hook opts an object in

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from an object that overrode the other serialization method instead |
| Then | a generator error is raised |

## `JS-037` Parsing at the depth bound succeeds

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a document nested to the bound |
| Then | it yields the structure |

## `JS-038` Parsing past the depth bound is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a document nested one level past the bound |
| Then | a parser error is raised |

## `JS-039` Generating at the same depth bound succeeds

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a structure nested to the bound |
| Then | it emits the document |

## `JS-040` Generating past the depth bound is refused at the same depth

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a structure nested one level past the bound |
| Then | a generator error is raised |

## `JS-041` Parsing produces data, never a capability

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary with a Service bound |
| When | guest code parses a document shaped like a capability reference |
| Then | it yields an ordinary Hash |

## `JS-042` A capability reference has no JSON form

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| Given | guest code holding a capability reference |
| When | it generates from that reference |
| Then | a generator error is raised |

## `JS-043` Nesting a capability reference does not hide it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| Given | an object whose opt-in hook answers a structure holding a capability reference |
| When | guest code generates from that object |
| Then | a generator error is raised |

## `JS-044` Using a capability reference as a key does not hide it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| Given | a Hash keyed by a capability reference |
| When | guest code generates from that Hash |
| Then | a generator error is raised |

## `JS-045` Asking a capability reference to serialize itself stays in the guest

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| Given | guest code holding a capability reference |
| When | it calls the opt-in hook on that reference |
| Then | the raise happens in the guest without reaching the host |

## `JS-046` A parse takes its options as keywords

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a document passing its options as a second positional argument |
| Then | the call is refused for its argument count |

## `JS-047` A replaced error class is reported rather than fatal

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary whose guest replaced a JSON error class |
| When | guest code reaches a failure that would raise it |
| Then | the guest rescues the lookup's own error |

## `JS-048` A bound constant has no JSON form, and the host never hears of it

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary with a Service bound at a name |
| When | guest code generates from that bound constant |
| Then | a generator error is raised without the Service being called |

## `JS-049` Asking a bound constant to serialize itself stays in the guest

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary with a Service bound at a name |
| When | guest code calls the opt-in hook on that bound constant |
| Then | the guest raises without the Service being called |

## `JS-050` A bound constant used as a key is refused, never stringified by the host

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary with a Service bound at a name |
| When | guest code generates from a Hash keyed by that bound constant |
| Then | a generator error is raised without the Service being called |

## `JS-051` A nil key is written as its string form

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Hash keyed by nil |
| Then | the key is written as its string form |

## `JS-052` A boolean key is written as its string form

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Hash keyed by true and false |
| Then | each key is written as its string form |

## `JS-053` A plain object key is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Hash keyed by a plain object |
| Then | a generator error is raised |

## `JS-054` An opted-in object is still refused as a key

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Hash keyed by an object that opted in through the serialization hook |
| Then | a generator error is raised |

## `JS-055` Looking serializable is not opting in

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from an object answering `respond_to?`, or the array or hash conversion, without the hook |
| Then | a generator error is raised |

## `JS-056` What the hook answers is held to the depth bound

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from an object whose hook answers a value nested past the bound |
| Then | a generator error is raised |

## `JS-057` Both error classes share one root

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code reads the ancestry of the parser and generator errors |
| Then | both descend from `JSON::JSONError`, itself a `StandardError` |

## `JS-058` Only a JSON-capable Guest Binary defines the surface

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary and one over the default Guest Binary |
| When | guest code looks for `JSON` on each |
| Then | only the JSON-capable one defines it |

## `JS-059` A member naming a class is parsed as plain data

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| Given | a guest class ready to build itself from a document |
| When | guest code parses a document whose class-naming member names that class |
| Then | it answers a plain Hash |

## `JS-060` A key removed while generating is not written

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates a Hash whose member's opt-in hook removes a key the walk has not reached |
| Then | the output leaves that key out |

## `JS-061` A key added while generating is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates a Hash whose member's opt-in hook adds a key to it |
| Then | it raises `RuntimeError` |

## `JS-062` Only a String is parsed

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses an Integer, a Symbol and nil |
| Then | each raises `TypeError` |

## `JS-063` A member naming a class never builds that class

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| Given | a guest class ready to build itself from a document |
| When | guest code parses a document whose class-naming member names that class |
| Then | the class is never asked to build |

## `JS-064` An Integer past 64 bits is written as its digits

| Attribute | Value |
| --- | --- |
| relates | `JS-010` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from an Integer past 64 bits and its negation |
| Then | each appears as its exact digits |

## `JS-065` An Integer key past 64 bits is written as its digits

| Attribute | Value |
| --- | --- |
| refines | `JS-022` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code generates from a Hash keyed by an Integer past 64 bits |
| Then | the key appears as that Integer's exact digits |

## `JS-066` Every member name is text

| Attribute | Value |
| --- | --- |
| relates | `JS-059` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses an object whose member has the name the parser marks its numbers with |
| Then | it answers a Hash holding that member |

## `JS-067` A number or String no value holds exactly is refused

| Attribute | Value |
| --- | --- |
| refines | `JS-004` |
| relates | `JS-025`, `JS-026` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a real past Float range, and a String whose bytes are not valid text |
| Then | each raises a parser error, where CRuby's `json` answers infinity and the bytes |

## `JS-068` The last member of one name is the one kept

| Attribute | Value |
| --- | --- |
| relates | `JS-022` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary |
| When | guest code parses a member named twice, and generates from a Hash keyed by a String and its Symbol |
| Then | each holds the later value once |

## `JS-069` A document memory cannot hold is refused, never cut short

| Attribute | Value |
| --- | --- |
| relates | `JS-001`, `S-347` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over the JSON-capable Guest Binary whose memory cap is 4 MiB |
| When | guest code parses one document over and over, keeping every Array or Hash |
| Then | each holds every element, until the run is refused more memory |

## `JS-070` Generating ends where an Array its hook shortened does

| Attribute | Value |
| --- | --- |
| refines | `JS-034` |

| Step | Statement |
| --- | --- |
| Given | an Array of three whose first element's opt-in hook empties it |
| When | guest code generates from it |
| Then | the document holds what that hook answered, and nothing after it |

## `JS-071` A key no lookup finds is written or refused as any other

| Attribute | Value |
| --- | --- |
| refines | `JS-023`, `JS-024` |

| Step | Statement |
| --- | --- |
| Given | a Hash holding a NaN key, and one whose Array key changed after it was stored |
| When | guest code generates from each |
| Then | the first writes the member as `"NaN"`, and the second raises a generator error. No member is left out unsaid |
