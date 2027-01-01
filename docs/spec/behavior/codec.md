# Payload wire

What the payload codec will carry between host and guest, and what it refuses rather than change on the way.

### Refusal bounds

A codec that changes a value on the way is worse than one that refuses it. The caller reads a plausible answer and never learns it was not the one sent. So every refusal here is paired against the value just inside the bound it refuses:

- An integer at the widest the wire carries.
- Nesting at the deepest the wire encodes.
- A keyword name that is text after all.

Nesting and keyword names are reached from three directions: an answer, an argument, a yield. Each direction is witnessed, since a check placed on one path leaves the others carrying whatever they were given. Only the guest can hold an integer the wire cannot carry, so that bound is met on the way out.

### Three implementations

Two implementations of this codec exist on the host and a third inside the guest. The first two are held to each other byte for byte. The third has no peer, so it is held to an identity law instead. Both are properties over generated values rather than statements about one, which is why each is a single scenario.

### Reference signal

Whether a decode carried a capability reference only decides whether a later walk is worth taking. So a wrong answer costs time rather than correctness.

It is declared anyway, in both directions and across two brackets. The walk it skips is the one that resolves references. A signal stuck at either answer stops being a signal quietly.

### Encoding table

What the codec does with a value it accepts is the encoding table rather than the boundary. That table names which of the eleven type mappings each shape takes, and how a length is framed. It also names what a malformed frame answers.

The table is specified with the wire format, and its scenarios are the payload encoding feature's.

## Includes

- `test/unit/transport/test_argument_wrap_nesting.rb`
- `test/unit/codec/test_unrepresentable_guard.rb`
- `test/unit/codec/test_track_handles.rb`
- `test/e2e/test_byte_fidelity.rb`
- `test/e2e/test_integer_range.rb`
- `test/e2e/test_answer_value_refusal.rb`
- `test/e2e/test_value_out_of_room.rb`
- `test/e2e/test_unconvertible_string.rb`
- `test/e2e/test_container_forgery.rb`
- `test/e2e/test_guest_value_refusal.rb`
- `test/fuzz/test_roundtrip_fuzz.rb`
- `test/fuzz/test_guest_value_fuzz.rb`
- `wasm/kobako-mruby/src/exception.rs`

## `CD-002` The widest integer the wire carries crosses both ways

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service answering 2⁶⁴−1 |
| When | guest code calls it and answers what it received |
| Then | the host receives 2⁶⁴−1 |

## `CD-005` A string the wire cannot read as text keeps its bytes

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation answers a String whose bytes are not text |
| Then | the host receives those bytes as binary |

## `CD-006` A name that is not text is refused rather than carried as bytes

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation answers a Symbol whose bytes are not text |
| Then | the invocation fails naming the type it cannot represent |

## `CD-007` A dispatch argument's bytes reach the Service intact

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service recording what it receives |
| When | guest code passes a String whose bytes are not text |
| Then | the Service received those bytes |

## `CD-008` A dispatch argument that is a name and not text is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service |
| When | guest code passes a Symbol whose bytes are not text |
| Then | the guest sees a `TypeError` naming the argument's type |

## `CD-009` A keyword name that is not text is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service |
| When | guest code passes a keyword whose name's bytes are not text |
| Then | the guest sees a `TypeError` |

## `CD-010` A keyword name written as text is a keyword name

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service recording the keywords it receives |
| When | guest code passes a keyword whose name is written as a String |
| Then | the Service received it under that name |

## `CD-011` A value at the deepest nesting the wire encodes comes through the wrap walk unchanged

| Step | Statement |
| --- | --- |
| Given | a value nested to the deepest level the wire encodes |
| When | the wrap walk carries it |
| Then | it comes through unchanged |

## `CD-012` One level deeper is refused

| Step | Statement |
| --- | --- |
| Given | a value nested one level past what the wire encodes |
| When | the wrap walk carries it |
| Then | it raises `ArgumentError` naming the depth bound |

## `CD-013` A value that refers to itself is refused rather than followed

| Step | Statement |
| --- | --- |
| Given | a value holding a reference to itself |
| When | the wrap walk carries it |
| Then | it raises `ArgumentError` |

## `CD-014` A value that refers to itself through a key is refused

| Step | Statement |
| --- | --- |
| Given | a Hash whose key holds a reference to itself |
| When | the wrap walk carries it |
| Then | it raises `TypeError`, as a key the wire cannot carry |

## `CD-015` A value outside the type mapping is refused, not probed

| Step | Statement |
| --- | --- |
| Given | an object whose missing-method handler answers any call |
| When | the encoder is asked to write it |
| Then | it refuses the type rather than writing what the probe answered |

## `CD-016` An object with no class surface at all is refused, not probed

| Step | Statement |
| --- | --- |
| Given | an object built without the ordinary class surface |
| When | the encoder is asked to write it |
| Then | it refuses the type |

## `CD-017` The guard's own marker is not a value the wire carries

| Step | Statement |
| --- | --- |
| Given | bytes carrying the guard's extension id |
| When | the decoder reads them |
| Then | it refuses the type |

## `CD-018` An answer that nests without end is the Service's failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service answering a value that nests without end |
| When | guest code calls it and leaves the failure unrescued |
| Then | it reaches the Host App as a Service failure |

## `CD-019` That refusal is worded as kobako's own

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answered a value that nests without end |
| When | the Host App reads the failure's message |
| Then | it does not wear the shape a Service's own exception crosses in |

## `CD-020` The guest may rescue it and carry on

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service answering a value that nests without end |
| When | guest code rescues the failure and returns a value |
| Then | the invocation answers that value |

## `CD-021` The two host implementations write the same bytes

| Step | Statement |
| --- | --- |
| Given | generated values covering the shapes the wire carries |
| When | each is written by both host implementations and read back by each |
| Then | the bytes match |

## `CD-022` The guest's own walk returns what it was given

| Step | Statement |
| --- | --- |
| Given | generated values covering the shapes the wire carries |
| When | each is sent to the guest and answered back |
| Then | it comes back as itself |

## `CD-023` A decode says whether the value it read carried a reference

| Step | Statement |
| --- | --- |
| Given | a payload whose tree carries a capability reference |
| When | it is decoded inside a tracking bracket |
| Then | the bracket reports a reference was carried |

## `CD-024` A decode says when the value it read carried no reference

| Step | Statement |
| --- | --- |
| Given | a payload whose tree carries no capability reference |
| When | it is decoded inside a tracking bracket |
| Then | the bracket reports none was carried |

## `CD-025` One bracket's sighting is not the next one's

| Step | Statement |
| --- | --- |
| Given | a bracket on this thread that decoded a payload carrying a reference |
| When | a second bracket on the same thread decodes a payload carrying none |
| Then | the second reports none was carried |

## `CD-026` A value the schema cannot write is the script's own type error

| Step | Statement |
| --- | --- |
| Given | a value the schema cannot write, handed over at a position a script reached |
| When | the refusal is raised |
| Then | it is the class a script sees for handing over the wrong type |

## `CD-027` A value the schema cannot write at the invocation's own position fails the invocation

| Step | Statement |
| --- | --- |
| Given | a value the schema cannot write, standing as the invocation's own result |
| When | the refusal is made |
| Then | the invocation fails, no guest frame being left to raise into |

## `CD-028` That refusal names the type the codec reported

| Step | Statement |
| --- | --- |
| Given | a value the schema cannot write, standing as the invocation's own result |
| When | the refusal's message is read |
| Then | it names the type rather than describing the value |

## `CD-030` A message that could not be carried names its position and direction

| Step | Statement |
| --- | --- |
| Given | a message the codec could not carry, at each position there is |
| When | the refusal's message is read |
| Then | it says what was being carried and which way it was going |

## `CD-031` A run payload words each refusal distinctly

| Step | Statement |
| --- | --- |
| Given | each kind of refusal a run's arguments can meet |
| When | their messages are read |
| Then | no two are worded alike, that message being the only account of why nothing ran |

## `CD-032` A position the schema does not serve refuses as unimplemented

| Step | Statement |
| --- | --- |
| Given | a position this schema does not serve, reached from a guest frame |
| When | the refusal is raised |
| Then | it is the class a bare rescue does not swallow |

## `CD-033` A schema serving a Call but not its Reply leaves the exchange half-served

| Step | Statement |
| --- | --- |
| Given | a schema that writes a Call and cannot read its Reply |
| When | the refusal is raised |
| Then | it is an exchange that did not complete, not a missing capability |

## `CD-034` A position only the host reads fails the invocation when the capability is absent

| Step | Statement |
| --- | --- |
| Given | a position only the host reads, whose capability this schema does not serve |
| When | the refusal is made |
| Then | the invocation fails, no guest frame being left to raise into |

## `CD-035` A refusal raised into a guest frame names a class that frame can raise

| Step | Statement |
| --- | --- |
| Given | each refusal reachable at the two positions delivered into a live guest frame |
| When | the class each names is read |
| Then | each is a class the guest can resolve |

## `CD-036` An absent capability at a floor position is still reported

| Step | Statement |
| --- | --- |
| Given | a codec refusing the block return or the invocation value as unserved |
| When | the refusal is made |
| Then | it carries a message rather than being treated as unreachable |

## `CD-037` An answer at the deepest nesting the wire encodes reaches the guest unchanged

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service answering a value at the wire's deepest nesting |
| When | guest code calls it and measures what it received |
| Then | the value arrives nested to that depth |

## `CD-038` One level deeper is the Service's failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service answering a value one level past the wire's deepest nesting |
| When | guest code calls it and leaves the failure unrescued |
| Then | it reaches the Host App as a Service failure |

## `CD-039` A Service answering a map that holds itself fails as the Service's failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service answering a map that holds itself |
| When | guest code calls it and leaves the failure unrescued |
| Then | it reaches the Host App as a Service failure |

## `CD-040` Holding a value the wire cannot carry does not make it a reference

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service answering a value one level past the wire's deepest nesting |
| Given | the answered value also holds a value the wire cannot represent |
| When | guest code calls it and leaves the failure unrescued |
| Then | it reaches the Host App as a Service failure |

## `CD-041` A value whose class only bears a list's name is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an evaluation answers an object whose class carries a list's name without being one |
| Then | the invocation fails naming the type it cannot represent |

## `CD-042` A value whose class only bears a map's name is refused as a dispatch argument

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service |
| When | guest code passes an object whose class carries a map's name without being one |
| Then | the guest sees a `TypeError` before the Service is reached |

## `CD-043` A dispatch argument the wire cannot nest is refused at the call site

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service |
| When | guest code passes it a value nesting past the wire bound or holding itself |
| Then | the guest can rescue the refusal at its call |

## `CD-044` A block answer the wire cannot nest is refused at the yield

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields |
| When | the block answers a value nesting past the wire's bound, or one referring to itself |
| Then | the Service's yield fails with the guest's `TypeError` rather than receiving it |

## `CD-046` A block answering a Symbol whose name is not text is refused at the yield

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields |
| When | the block answers a Symbol whose name is not text |
| Then | the Service's yield fails with the guest's `TypeError` rather than receiving it |

## `CD-047` An unframed Run is worded apart from its argument refusals

| Step | Statement |
| --- | --- |
| Given | a Run whose envelope does not frame |
| When | the guest reports it |
| Then | the wording differs from every refusal of a Run's arguments |

## `CD-048` A binary host String of text bytes comes back as text

| Step | Statement |
| --- | --- |
| Given | a Service answering a String tagged binary whose bytes are valid UTF-8 |
| When | guest code returns that answer to the host |
| Then | it arrives with the same bytes, tagged as text |

## `CD-049` A service answer claiming text it does not hold is the Service's failure

| Attribute | Value |
| --- | --- |
| relates | `CD-048`, `CD-056` |

| Step | Statement |
| --- | --- |
| Given | a service answering a String tagged UTF-8 whose bytes are not UTF-8, alone or inside a list or map |
| When | guest code calls it |
| Then | the call raises the Service's failure, saying the String cannot be converted |

## `CD-050` Either host implementation reads back what the other wrote

| Step | Statement |
| --- | --- |
| Given | generated values covering the shapes the wire carries |
| When | each is written by both host implementations and read back by each |
| Then | every value comes back as itself |

## `CD-051` A tracking bracket answers what its decode read

| Step | Statement |
| --- | --- |
| Given | a payload, whether or not its tree carries a capability reference |
| When | it is decoded inside a tracking bracket |
| Then | the bracket answers the decoded value unchanged |

## `CD-052` A dispatch argument the wire cannot nest never reaches the Service

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service |
| When | guest code passes it a value nesting past the wire bound or holding itself |
| Then | the Service is never reached |

## `CD-053` A guest Integer past the wire's range does not cross to the host

| Attribute | Value |
| --- | --- |
| relates | `CD-002`, `CD-028` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | guest code answers an Integer past the unsigned 64-bit range |
| Then | the invocation fails naming Integer as a type the wire does not carry |

## `CD-054` The smallest 64-bit Integer a guest computes crosses

| Attribute | Value |
| --- | --- |
| relates | `CD-053` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | guest code answers −2⁶³ computed from a larger Integer |
| Then | the host receives −2⁶³ |

## `CD-055` A keyword whose name is neither a Symbol nor a String is refused

| Attribute | Value |
| --- | --- |
| refines | `CD-009` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service |
| When | guest code passes a keyword whose name is an Integer, `nil`, or an Array |
| Then | the guest sees a `TypeError`, since the wire carries a keyword name only as text. CRuby passes such a name through unchanged |

## `CD-056` A service answer that cannot be converted to UTF-8 is refused in kobako's own wording

| Attribute | Value |
| --- | --- |
| refines | `CD-019` |
| relates | `CD-049`, `T-397` |

| Step | Statement |
| --- | --- |
| Given | a service answering a String tagged Shift_JIS whose bytes are not Shift_JIS |
| When | guest code calls it and reads the failure's message |
| Then | the message says the String cannot be converted, and spells none of its bytes |

## `CD-057` A `#run` argument that cannot be converted to UTF-8 raises ArgumentError

| Attribute | Value |
| --- | --- |
| relates | `CD-056` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with an entrypoint |
| When | the host app runs it with a String tagged Shift_JIS or UTF-8 whose bytes are not of that encoding |
| Then | it raises `ArgumentError` naming the refusal, and no guest code runs |

## `CD-058` A host Symbol in another encoding arrives under its own name

| Attribute | Value |
| --- | --- |
| relates | `CD-048`, `CD-056` |

| Step | Statement |
| --- | --- |
| Given | a service answering a Symbol whose name is in UTF-16 |
| When | guest code reads the name |
| Then | it reads the same characters in UTF-8 |

## `CD-059` A service answer holding a host object crosses as a Handle whatever its Strings hold

| Attribute | Value |
| --- | --- |
| refines | `CD-056` |
| relates | `T-002` |

| Step | Statement |
| --- | --- |
| Given | a service answering a list of a host object and a String that cannot be converted, in either order |
| When | guest code calls it |
| Then | the answer is a Capability Handle, as the list beside a String that converts is. None of the String crosses |

## `CD-060` An answer that nests without end is refused for it whatever its Strings hold

| Attribute | Value |
| --- | --- |
| refines | `CD-018` |
| relates | `CD-040`, `CD-059` |

| Step | Statement |
| --- | --- |
| Given | a service answering a value that nests without end beside a String that cannot be converted, in either order |
| When | guest code calls it and leaves the failure unrescued |
| Then | it reaches the Host App as a Service failure, never as a Capability Handle |

## `CD-061` A decode inside another leaves the outer one's report alone

| Attribute | Value |
| --- | --- |
| refines | `CD-023` |
| relates | `CD-025` |

| Step | Statement |
| --- | --- |
| Given | a decode that met a Capability Handle and has not ended |
| When | another decode runs inside it, meeting none or failing |
| Then | the outer one still reports the Handle it met |

## `CD-062` An argument nests as deep as the frame around it leaves room

| Attribute | Value |
| --- | --- |
| refines | `CD-043` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service |
| When | guest code passes an argument nested 126 deep, then one nested 127, by position and by keyword |
| Then | the first reaches the Service. The second is refused at its call, as the frame takes two of the 128 levels |

## `CD-063` A run out of memory as it carries a value ends as its memory limit

| Attribute | Value |
| --- | --- |
| refines | `CD-030` |
| relates | `S-113` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose memory limit a value does not fit |
| When | a run, a block, or a Service's caller in the guest reads it |
| Then | the host raises `MemoryLimitError`. Guest code calling the Service may rescue `NoMemoryError` |

## `CD-064` A String longer than the guest holds is refused by its length

| Attribute | Value |
| --- | --- |
| refines | `CD-030` |
| relates | `CD-063` |

| Step | Statement |
| --- | --- |
| Given | a String past mruby's length limit, passed to a run, a block, or a Service's caller |
| When | the guest reads it |
| Then | the host reads mruby's own error, naming the length and the limit |

## `CD-065` A Symbol longer than a guest name arrives as its String

| Attribute | Value |
| --- | --- |
| relates | `CD-064`, `WP-038` |

| Step | Statement |
| --- | --- |
| Given | a Service answering Symbols of 65,534 and 65,535 bytes |
| When | the guest reads each |
| Then | the first is a Symbol. The second, past what mruby names, is a String of the same text |
