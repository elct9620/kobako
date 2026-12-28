# Transport dispatch

How a guest call reaches a host object, what crosses in each direction, and how long a capability reference lasts.

### Outward route

Besides a Mount, a guest call reaching a host object is the only route outward. What it carries is witnessed in both directions and at three depths. The walk decides what the wire can hold. The table hands out references for the rest, and the dispatch puts them back together.

A reference lasts one invocation and belongs to one Sandbox. Both bounds are witnessed as a receiver and as an argument. A table consulted on only one of those paths would pass either witness alone.

A stale reference's parity is unverifiable. Every invocation begins in a fresh guest, so no scenario can present a stale reference. Each frontend's table is witnessed on its own.

### Argument kinds

The two argument kinds are separated by how the guest wrote the call, not by what the value is. So a Hash appears on both sides of that line. It appears as a positional literal, a splatted keyword map, and a keyword's value, and each is witnessed.

Everything that answers on the fault arm rather than raising is here, since the dispatcher never raises. The error taxonomy states what a Host App finally rescues.

## Includes

- `test/unit/transport/test_dispatcher.rb`
- `test/unit/transport/test_dispatcher_handles.rb`
- `test/unit/transport/test_dispatcher_invalidity.rb`
- `test/unit/transport/test_dispatcher_argument_fault.rb`
- `test/unit/transport/test_dispatcher_violations.rb`
- `test/unit/transport/test_dispatcher_routing.rb`
- `test/unit/catalog/test_handles.rb`
- `test/unit/codec/test_handle_walk.rb`
- `test/unit/transport/test_argument_wrap.rb`
- `test/unit/codec/test_deep_restore.rb`
- `test/e2e/test_handle_arguments.rb`
- `test/e2e/test_handle_restoration.rb`
- `test/e2e/test_handle_proxy.rb`
- `test/e2e/test_proxy_names.rb`
- `test/e2e/test_proxy_given_names.rb`
- `test/e2e/test_proxy_send.rb`
- `test/e2e/test_dispatch*.rb`
- `test/e2e/test_host_exception.rb`
- `test/e2e/test_dsl_composition.rb`
- `test/e2e/sandbox/test_run_auto_wrap.rb`
- `test/e2e/sandbox/test_run_references.rb`
- `test/parity/test_dispatch.rb`
- `test/parity/test_handles.rb`
- `crates/kobako/src/dispatch.rs`
- `crates/kobako/src/execution.rs`
- `crates/kobako/src/handles.rs`
- `crates/kobako/src/msgpack/receiver.rs`
- `crates/kobako/src/msgpack/handles.rs`
- `crates/kobako/tests/integration/byte_surface.rs`
- `crates/kobako-wasmtime/tests/integration/unsupported_call.rs`
- `crates/kobako-wasmtime/tests/integration/unanswered_call.rs`
- `wasm/kobako-core/src/proxy.rs`
- `wasm/kobako-core/src/abi/downcall.rs`

## `T-001` An answer the wire cannot carry becomes a reference to it

| Step | Statement |
| --- | --- |
| Given | a bound Service whose method answers a stateful object |
| When | the guest calls it |
| Then | the guest receives a capability reference rather than the object |

## `T-002` An answer the wire can carry crosses as itself

| Step | Statement |
| --- | --- |
| Given | a bound Service whose method answers a primitive |
| When | the guest calls it |
| Then | the guest receives that value, not a reference |

## `T-003` A reference passed as a positional argument arrives as its object

| Step | Statement |
| --- | --- |
| Given | a guest holding a capability reference |
| When | it passes the reference as a positional argument to a Service |
| Then | the Service receives the host object |

## `T-004` A reference passed as a keyword argument arrives as its object

| Step | Statement |
| --- | --- |
| Given | a guest holding a capability reference |
| When | it passes the reference as a keyword argument to a Service |
| Then | the Service receives the host object |

## `T-005` A reference the table never issued is refused as an argument

| Step | Statement |
| --- | --- |
| Given | an invocation whose Handle table never issued a given id |
| When | the guest passes that id as an argument |
| Then | the dispatch answers as an undefined target |

## `T-006` A reference used as the receiver dispatches to its object

| Step | Statement |
| --- | --- |
| Given | a guest holding a capability reference |
| When | it calls a method on that reference |
| Then | the host object answers |

## `T-007` An answer from a reference is referenced in turn

| Step | Statement |
| --- | --- |
| Given | a guest holding a capability reference whose method answers a stateful object |
| When | it calls that method |
| Then | the guest receives a new capability reference |

## `T-008` A reference the table never issued is refused as a receiver

| Step | Statement |
| --- | --- |
| Given | an invocation whose Handle table never issued a given id |
| When | the guest calls a method on that id |
| Then | the dispatch answers as an undefined target |

## `T-009` References are numbered from one, upward

| Step | Statement |
| --- | --- |
| Given | a fresh Handle table |
| When | several references are allocated in turn |
| Then | their ids run upward from one |

## `T-010` A reference answers with the object it was made for

| Step | Statement |
| --- | --- |
| Given | a Handle table holding one allocation |
| When | that id is fetched |
| Then | it answers the object that was bound to it |

## `T-011` Fetching an id nobody allocated raises

| Step | Statement |
| --- | --- |
| Given | a Handle table |
| When | an id it never allocated is fetched |
| Then | it raises |

## `T-012` The table has a ceiling and stops there

| Step | Statement |
| --- | --- |
| Given | a Handle table holding 1,000,000 references, one invocation's ceiling |
| When | one more allocation is attempted |
| Then | it raises a Sandbox failure, `HandleExhaustedError` in Ruby |

## `T-013` The ceiling sits below what the wire can number

| Step | Statement |
| --- | --- |
| Given | the Handle table's ceiling, and the highest id the wire format fixes |
| When | both are read |
| Then | the ceiling is 1,000,000 and the wire's id is `0x7fff_ffff`. The table bounds what kobako holds, as wasmtime's `ResourceTable` does |

## `T-014` A reflective object is never given a reference

| Step | Statement |
| --- | --- |
| Given | a Handle table |
| When | a reflective gadget is offered for allocation |
| Then | it is refused |

## `T-015` A callable still gets one

| Step | Statement |
| --- | --- |
| Given | a Handle table |
| When | a callable is offered for allocation |
| Then | it is allocated |

## `T-016` A reference from an earlier invocation resolves to nothing

| Step | Statement |
| --- | --- |
| Given | a reference issued by an earlier invocation's table |
| When | the next invocation's table is asked for it |
| Then | it resolves to no object |

## `T-017` An id nobody was given resolves to nothing

| Step | Statement |
| --- | --- |
| Given | an invocation's Handle table |
| When | an arbitrary integer is presented as a reference |
| Then | it resolves to no object |

## `T-018` References minted during a failed wrap leave with their table

| Step | Statement |
| --- | --- |
| Given | an invocation whose wrap failed partway |
| When | the ids it had minted are presented afterward |
| Then | they resolve to no object |

## `T-019` The wire's own scalars are recognised as themselves

| Step | Statement |
| --- | --- |
| Given | a value of each scalar kind the wire carries |
| When | the walk classifies it |
| Then | it is recognised as wire-representable |

## `T-020` A reference is wire-representable

| Step | Statement |
| --- | --- |
| Given | an existing capability reference |
| When | the walk classifies it |
| Then | it is recognised as wire-representable |

## `T-021` An integer past the wire's width is refused by the walk

| Step | Statement |
| --- | --- |
| Given | a whole number outside the range the wire carries |
| When | the walk classifies it |
| Then | it is refused |

## `T-022` A scalar the wire has no shape for is refused by the walk

| Step | Statement |
| --- | --- |
| Given | a scalar of a kind the wire does not carry |
| When | the walk classifies it |
| Then | it is refused |

## `T-023` An Array is representable exactly when its elements are

| Step | Statement |
| --- | --- |
| Given | an Array whose elements are all representable, and one where they are not |
| When | the walk classifies each |
| Then | only the first is representable |

## `T-024` A Hash is representable exactly when its keys and values are

| Step | Statement |
| --- | --- |
| Given | a Hash whose keys and values are all representable, and one where they are not |
| When | the walk classifies each |
| Then | only the first is representable |

## `T-025` A representable value is left alone

| Step | Statement |
| --- | --- |
| Given | a wire-representable value |
| When | the walk runs over it |
| Then | it passes through unchanged |

## `T-026` A leaf the wire cannot carry is handed to the wrapper

| Step | Statement |
| --- | --- |
| Given | a value the wire cannot carry |
| When | the walk runs over it |
| Then | the wrapper is asked to reference it |

## `T-027` A mixed Array only wraps what needs wrapping

| Step | Statement |
| --- | --- |
| Given | an Array holding both representable and non-representable elements |
| When | the walk runs over it |
| Then | only the non-representable elements are referenced |

## `T-028` A Hash's values are walked and its keys are not

| Step | Statement |
| --- | --- |
| Given | a Hash whose values need wrapping |
| When | the walk runs over it |
| Then | the values are referenced and the keys pass through |

## `T-029` A key the wire cannot carry raises TypeError

| Step | Statement |
| --- | --- |
| Given | a Hash keyed by a value the wire cannot carry |
| When | the walk runs over it |
| Then | it raises `TypeError` |

## `T-030` A reference is not referenced again

| Step | Statement |
| --- | --- |
| Given | a value already carrying a capability reference |
| When | the walk runs over it |
| Then | the reference passes through unchanged |

## `T-031` Nesting is walked a level at a time

| Step | Statement |
| --- | --- |
| Given | a container nested several levels deep |
| When | the walk runs over it |
| Then | each level is walked in turn |

## `T-032` A value carrying no reference is restored as itself

| Step | Statement |
| --- | --- |
| Given | a value holding no capability reference |
| When | the restore runs over it |
| Then | it passes through unchanged |

## `T-033` A bare reference restores to its object

| Step | Statement |
| --- | --- |
| Given | a capability reference with a live binding |
| When | the restore runs over it |
| Then | it answers the bound object |

## `T-034` An Array restores only its references

| Step | Statement |
| --- | --- |
| Given | an Array holding both references and ordinary values |
| When | the restore runs over it |
| Then | only the references become objects |

## `T-035` A Hash restores on both sides

| Step | Statement |
| --- | --- |
| Given | a Hash holding references as keys and as values |
| When | the restore runs over it |
| Then | both sides become objects |

## `T-036` Nesting is restored a level at a time

| Step | Statement |
| --- | --- |
| Given | a container nested several levels deep holding references |
| When | the restore runs over it |
| Then | each level is restored in turn |

## `T-037` A reference with no live binding fails the invocation

| Step | Statement |
| --- | --- |
| Given | a capability reference whose binding is gone |
| When | the restore runs over it |
| Then | it fails as a Sandbox failure |

## `T-038` A reference does not survive its invocation

| Step | Statement |
| --- | --- |
| Given | a reference issued during an earlier invocation |
| When | the next invocation presents it as a receiver |
| Then | the dispatch answers as an undefined target |

## `T-039` A reference does not travel between Sandboxes as a receiver

| Step | Statement |
| --- | --- |
| Given | a reference issued by one Sandbox |
| When | another Sandbox presents it as a receiver |
| Then | the dispatch answers as an undefined target |

## `T-040` A reference does not travel between Sandboxes as an argument

| Step | Statement |
| --- | --- |
| Given | a reference issued by one Sandbox |
| When | another Sandbox passes it as an argument |
| Then | the dispatch answers as an undefined target |

## `T-041` A keyword name that is not a name is a wire violation

| Step | Statement |
| --- | --- |
| Given | a dispatch whose keyword map is keyed by something other than a name |
| When | the host reads it |
| Then | it answers as a wire violation |

## `T-042` An id the table never issued is refused at the dispatch

| Step | Statement |
| --- | --- |
| Given | a dispatch naming a reference id the table never issued |
| When | the host reads it |
| Then | it answers as an undefined target |

## `T-043` An argument nested past the depth bound is contained

| Step | Statement |
| --- | --- |
| Given | a dispatch to a bound Service, its argument nested past the depth the host accepts |
| When | the host reads it |
| Then | it answers on the fault arm as an internal failure |

## `T-044` An answer the host cannot write is the Service's failure, not the wire's

| Step | Statement |
| --- | --- |
| Given | a bound Service answering a value the host cannot encode |
| When | the guest calls it |
| Then | the failure is attributed to the Service |

## `T-045` That failure is described in the host's own words

| Step | Statement |
| --- | --- |
| Given | a bound Service answering a value the host cannot encode |
| When | the guest reads the failure's message |
| Then | it is worded by the host rather than by the Codec |

## `T-046` Running out of references while wrapping takes the fault arm

| Step | Statement |
| --- | --- |
| Given | an invocation whose Handle table is exhausted |
| When | a Service answers a value needing a new reference |
| Then | the dispatch answers on the fault arm |

## `T-048` A failure the host was not meant to catch is not caught

| Step | Statement |
| --- | --- |
| Given | a bound Service raising outside the ordinary error hierarchy |
| When | the guest calls it |
| Then | that failure escapes the dispatcher's rescue |

## `T-049` A reference reaches the host as its object through a real invocation

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answered a stateful object |
| When | guest code passes the reference back as a positional argument |
| Then | the Service acts on the original host object |

## `T-050` A reference passed by keyword reaches the host as its object

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answered a stateful object |
| When | guest code passes the reference back as a keyword argument |
| Then | the Service acts on the original host object |

## `T-051` References passed positionally and by keyword at once reach the host as their objects

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answered stateful objects |
| When | guest code passes references back positionally and by keyword together |
| Then | the Service acts on the original host objects |

## `T-052` A reference nested inside an Array argument reaches the host as its object

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answered a stateful object |
| When | guest code passes the reference back inside an Array |
| Then | the Service acts on the original host object |

## `T-053` A reference nested inside a keyword's Hash value reaches the host as its object

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answered a stateful object |
| When | guest code passes the reference back inside a keyword's Hash value |
| Then | the Service acts on the original host object |

## `T-054` A reference returned from the invocation becomes its object again

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answered a stateful object |
| When | guest code returns the reference as the invocation's value |
| Then | the host receives the original object |

## `T-055` A reference returned nested in a container becomes its object again

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answered a stateful object |
| When | guest code returns the reference inside nested containers |
| Then | the host receives the original object in place |

## `T-056` A reference returned as a Hash key becomes its object again

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answered a stateful object |
| When | guest code returns the reference as a Hash key |
| Then | the host receives the original object in that position |

## `T-057` A reference a yield block answers becomes its object again

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service yields to a guest block |
| When | the block answers with a reference |
| Then | the Service receives the original object |

## `T-058` A reference broken out of a block still routes to its object

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose guest broke a capability reference out of a yielded block |
| When | it calls a method through that reference |
| Then | the original host object answers |

## `T-059` A brace-less keyword arrives as a keyword

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service reading its keyword arguments |
| When | guest code calls it with a brace-less keyword |
| Then | the Service receives it among its keywords |

## `T-060` An explicit Hash stays positional

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service reading its positional arguments |
| When | guest code calls it with an explicit Hash literal |
| Then | the Service receives it among its positional arguments |

## `T-061` The two never mix

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service reading both argument kinds |
| When | guest code calls it with an explicit Hash and a brace-less keyword together |
| Then | each arrives in its own bucket |

## `T-062` A splatted Hash arrives as keywords

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service reading its keyword arguments |
| When | guest code calls it splatting a Hash as keywords |
| Then | the Service receives them among its keywords |

## `T-063` Splatting nothing produces no keywords

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service reading its keyword arguments |
| When | guest code calls it splatting an empty Hash |
| Then | the Service receives no keywords |

## `T-064` A keyword whose value is a Hash is still a keyword

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service reading its keyword arguments |
| When | guest code calls it with a keyword whose value is a Hash |
| Then | the Service receives the keyword carrying that Hash |

## `T-065` An empty explicit Hash is still positional

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service reading its positional arguments |
| When | guest code calls it with an empty explicit Hash literal |
| Then | the Service receives it among its positional arguments |

## `T-066` An entrypoint argument the wire cannot carry becomes a reference

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint that calls a method on its argument |
| When | it runs with a stateful host object as a positional argument |
| Then | the guest reaches that object and the call answers |

## `T-067` An entrypoint keyword the wire cannot carry becomes a reference

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint that calls a method on a keyword's value |
| When | it runs with a stateful host object as a keyword value |
| Then | the guest reaches that object and the call answers |

## `T-068` An entrypoint argument keyed by an unwrappable value is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint |
| When | it runs with a Hash argument keyed by a value that cannot be referenced |
| Then | it raises `TypeError` before the guest runs |

## `T-069` An argument that refers to itself is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint |
| When | it runs with an argument containing itself |
| Then | it raises `ArgumentError` before the guest runs |

## `T-070` Dispatching survives collection pressure

| Step | Statement |
| --- | --- |
| Given | a Sandbox under garbage-collection stress |
| When | guest code dispatches repeatedly through references |
| Then | every dispatch answers |

## `T-071` Unwinding out of a block survives collection pressure

| Step | Statement |
| --- | --- |
| Given | a Sandbox under garbage-collection compaction |
| When | guest code breaks out of a yielded block |
| Then | the invocation answers the break's value |

## `T-072` A receiver-less guest idiom composes over references

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answers child objects |
| When | guest code builds a nested structure through a receiver-less idiom |
| Then | the host receives the structure the idiom described |

## `T-073` A receiver-less guest idiom written with a block parameter composes over references

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service answers child objects |
| When | guest code builds the same structure through a block parameter |
| Then | the host receives the structure the idiom described |

## `T-074` An idiom's vocabulary is the host's method set and no wider

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose guest idiom forwards any name to the host |
| When | guest code calls a name the host object does not define |
| Then | it fails as a Service failure |

## `T-075` Both frontends route a dispatch the same way

| Step | Statement |
| --- | --- |
| Given | a scenario whose guest calls a bound Service |
| When | both frontends run it |
| Then | they observe the same answer |

## `T-076` Both frontends make a Service's own failure rescuable the same way

| Step | Statement |
| --- | --- |
| Given | a scenario whose bound Service raises and whose guest rescues it |
| When | both frontends run it |
| Then | they observe the same rescued value |

## `T-077` Both frontends refuse an unknown method the same way

| Step | Statement |
| --- | --- |
| Given | a scenario calling a method the bound object does not define |
| When | both frontends run it |
| Then | they refuse it the same way |

## `T-078` Both frontends attribute an argument fault the same way

| Step | Statement |
| --- | --- |
| Given | a scenario calling a bound Service with arguments it cannot accept |
| When | both frontends run it |
| Then | they attribute the failure the same way |

## `T-079` Both frontends narrow a host object the same way

| Step | Statement |
| --- | --- |
| Given | a scenario whose bound object narrows its guest-reachable surface |
| When | both frontends run it |
| Then | they observe the same reachable surface |

## `T-080` Both frontends carry a reference through its life the same way

| Step | Statement |
| --- | --- |
| Given | a scenario minting a reference, using it, and returning it |
| When | both frontends run it |
| Then | they observe the same values |

## `T-081` Both frontends refuse a reference the guest tried to mint

| Step | Statement |
| --- | --- |
| Given | a scenario whose guest tries to construct a reference from an integer |
| When | both frontends run it |
| Then | they refuse it the same way |

## `T-082` Both frontends wrap an entrypoint's unwrappable argument the same way

| Step | Statement |
| --- | --- |
| Given | a scenario running an entrypoint with a stateful host argument |
| When | both frontends run it |
| Then | they observe the same answer |

## `T-137` A dispatch to a bound path answers on the ok arm

| Step | Statement |
| --- | --- |
| Given | a registry with a Service bound at a path |
| When | a dispatch names that path and a method it answers |
| Then | the answer carries the Service's value on the ok arm |

## `T-138` Keyword names reach the Service as Symbols

| Step | Statement |
| --- | --- |
| Given | a registry with a Service recording the keywords it is called with |
| When | a dispatch carries keyword arguments |
| Then | the Service received them under Symbol keys |

## `T-139` A path nothing is bound at is an undefined target

| Step | Statement |
| --- | --- |
| Given | a registry with nothing bound at a path |
| When | a dispatch names that path |
| Then | it answers on the fault arm as an undefined target |

## `T-140` A Service's own exception is the Service's failure

| Step | Statement |
| --- | --- |
| Given | a registry with a Service whose method raises |
| When | the guest calls it |
| Then | it answers on the fault arm as a runtime failure carrying the Service's message |

## `T-141` Arguments that will not bind are an argument failure

| Step | Statement |
| --- | --- |
| Given | a registry with a Service whose method takes two positional arguments |
| When | a dispatch supplies none |
| Then | it answers on the fault arm as an argument failure |

## `T-142` No keywords is a keyword map with nothing in it

| Step | Statement |
| --- | --- |
| Given | a registry with a Service whose method takes no keywords |
| When | a dispatch carries an empty keyword map |
| Then | the call answers on the ok arm |

## `T-143` Keywords a method cannot take are an argument failure, not a runtime one

| Step | Statement |
| --- | --- |
| Given | a registry with a Service whose method takes no keywords |
| When | a dispatch carries a keyword anyway |
| Then | it answers on the fault arm as an argument failure |

## `T-144` A keyword the method does not name is an argument failure

| Step | Statement |
| --- | --- |
| Given | a registry with a Service whose method names one keyword |
| When | a dispatch carries that keyword and one more |
| Then | it answers on the fault arm as an argument failure |

## `T-145` Positional and keyword arguments arrive in their own positions

| Step | Statement |
| --- | --- |
| Given | a registry with a Service whose method takes one of each |
| When | a dispatch carries both |
| Then | the Service received each in its own position |

## `T-146` A method collecting keywords collects whichever arrive

| Step | Statement |
| --- | --- |
| Given | a registry with a Service whose method collects arbitrary keywords |
| When | a dispatch carries several |
| Then | the Service received them all unchanged |

## `T-147` A short method name survives a short keyword name

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service whose method name and keyword name are both short enough to be inline symbols |
| When | guest code calls it with that keyword |
| Then | the Service received the call under its own method name |

## `T-148` An argument the wire cannot carry is refused at the call site

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service |
| When | guest code passes a value having no wire representation, positionally or by keyword |
| Then | the guest sees a `TypeError` rather than the value's string form |

## `T-149` A Symbol argument arrives as a Symbol

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service reporting whether its argument is a Symbol |
| When | guest code passes one |
| Then | the Service reports that it is |

## `T-150` An Array answer arrives as a guest Array

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service answering an Array |
| When | guest code calls it and reads the answer's length |
| Then | it reads the Array's own length |

## `T-151` A Hash answer arrives as a guest Hash under its own keys

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service answering a Hash with Symbol keys |
| When | guest code calls it and subscripts the answer by one of those keys |
| Then | it reads the value bound under that key |

## `T-152` Nesting crosses in both directions unchanged

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service echoing what it receives |
| When | guest code passes an Array of Hashes |
| Then | the Service received that structure |

## `T-153` An argument's size is read from the value, not asked of the guest

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service echoing what it receives |
| When | guest code passes an Array whose own length method reports a larger count |
| Then | the Service received the Array's real elements |

## `T-163` A payload the schema cannot read is the wire's own failure

| Step | Statement |
| --- | --- |
| Given | a Call whose envelope is whole and whose payload is not a value |
| When | it is dispatched |
| Then | the fault names the wire rather than the Service, which never ran |

## `T-164` A break reaches the guest even when the Service discards it

| Step | Statement |
| --- | --- |
| Given | a Service that swallows the break its block raised |
| When | the guest is answered |
| Then | the call still answers the break's value |

## `T-167` A run carries the Host App's own bytes and hands them back

| Step | Statement |
| --- | --- |
| Given | an entrypoint and arguments the Host App encoded itself |
| When | the run settles |
| Then | the answer comes back as bytes for the Host App to read |

## `T-168` A Receiver answers through a reference table the caller holds

| Step | Statement |
| --- | --- |
| Given | a Receiver reached with a reference table of the caller's own |
| When | it is called |
| Then | it answers as it would through the invocation's own table |

## `T-169` A Receiver on the byte seam is handed the payload undecoded

| Step | Statement |
| --- | --- |
| Given | a Receiver answering on the byte seam |
| When | the guest dispatches to it |
| Then | it is handed the Call's payload once, exactly as the guest sent it |

## `T-171` The schema seam reads the payload and writes the answer

| Step | Statement |
| --- | --- |
| Given | a Receiver written against a schema's values rather than bytes |
| When | the guest dispatches to it |
| Then | the answer it made from the payload's values comes back as this schema's bytes |

## `T-173` A reference resolves as the type it was bound as

| Step | Statement |
| --- | --- |
| Given | a reference standing for a host object of a known type |
| When | it is resolved as that type |
| Then | the object is handed back as that type |

## `T-174` A reference standing for another type is refused

| Step | Statement |
| --- | --- |
| Given | a reference standing for a host object of one type |
| When | it is resolved as another |
| Then | it resolves to nothing |

## `T-175` A resolved Receiver is recoverable as what it was

| Step | Statement |
| --- | --- |
| Given | a Receiver bound into the invocation's table |
| When | it is resolved and asked for its own type |
| Then | it is the object that was bound |

## `T-176` The guest's proxy hands back the answer without reading it

| Step | Statement |
| --- | --- |
| Given | a guest dispatching to a bound path |
| When | the host answers on the ok arm |
| Then | the body reaches the caller as the bytes it was sent, read by no schema |

## `T-177` A reference target rides the envelope rather than the payload

| Step | Statement |
| --- | --- |
| Given | a guest dispatching to a capability reference |
| When | the Call is written |
| Then | the target rides the envelope and the payload carries only arguments |

## `T-178` The fault arm's body reaches the guest to read

| Step | Statement |
| --- | --- |
| Given | a guest dispatching to a path the host refuses |
| When | the host answers on the fault arm |
| Then | the body reaches the caller for it to read |

## `T-179` An answer the envelope cannot frame is a wire failure

| Step | Statement |
| --- | --- |
| Given | a guest dispatching to the host |
| When | the answer carries a tag the Reply does not define |
| Then | it fails as a wire failure |

## `T-180` A guest with no way back to the host fails loudly

| Step | Statement |
| --- | --- |
| Given | a guest whose way back to the host was never wired |
| When | it dispatches |
| Then | it fails as a wire failure naming what is missing |

## `T-181` A guest that supports no block answers a yield as unsupported

| Step | Statement |
| --- | --- |
| Given | a guest that did not implement yielding to a block |
| When | a yield reaches it |
| Then | it answers that it does not serve the operation |

## `T-185` The last reference under the ceiling is itself issued

| Step | Statement |
| --- | --- |
| Given | a Handle table whose next allocation is its 1,000,000th |
| When | one more reference is allocated |
| Then | it is issued, and its id is 1,000,000 |

## `T-186` A trailing explicit Hash leaves the keywords empty

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service reading its keyword arguments |
| When | guest code calls it with an explicit Hash literal as its last argument and no brace-less keyword |
| Then | the Service receives no keywords |

## `T-218` An entrypoint argument is measured within the Run payload that carries it

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint that measures its argument |
| When | it runs with an argument nested so the Run payload reaches the deepest level the wire encodes |
| Then | the entrypoint receives it nested to that depth |

## `T-219` One nested a level deeper is refused before the guest runs

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint |
| When | it runs with an argument or keyword value nested one level past what the Run payload can carry |
| Then | it raises `ArgumentError` before the guest runs |

## `T-222` A reflective gadget in an entrypoint's arguments is refused before the guest runs

| Step | Statement |
| --- | --- |
| Given | a Sandbox carrying a preloaded entrypoint |
| When | it runs with a reflective gadget among its arguments |
| Then | it raises `TypeError` before the guest runs |

## `T-229` A stale reference fails only its own call

| Step | Statement |
| --- | --- |
| Given | an invocation in which the guest dispatches through a reference that is no longer live |
| When | it then dispatches to a bound Service |
| Then | the later call still answers |

## `T-230` An argument error from a Service's own body is an argument failure

| Step | Statement |
| --- | --- |
| Given | a bound Service that raises an argument error from inside its own body |
| When | the guest calls it |
| Then | it answers as an argument failure, as a binding mismatch does |

## `T-244` An internal failure reaches the guest as the wire-level failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service the host answers as an internal failure |
| When | guest code calls it |
| Then | the call raises `Kobako::Transport::Error`, which the guest may rescue |

## `T-245` The Service failure base class covers every failed call

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service that raises |
| Given | a path the Sandbox leaves unfilled |
| Given | a Service given an argument it does not take |
| When | guest code calls each and rescues `Kobako::ServiceError` |
| Then | every one of them is rescued |

## `T-246` A wrapped argument comes back as itself

| Step | Statement |
| --- | --- |
| Given | an entrypoint passing its argument on to a bound Service |
| When | the entrypoint verb runs it with an object the wire cannot carry |
| Then | the Service receives the original object |

## `T-247` An entrypoint answering a reference hands back the original

| Step | Statement |
| --- | --- |
| Given | an entrypoint answering a reference a Service handed it, or one wrapped from its own argument |
| When | the entrypoint verb runs it |
| Then | the Host App receives the original object |

## `T-254` An object crossing twice is referenced twice

| Step | Statement |
| --- | --- |
| Given | a Handle table |
| When | the same object is allocated a reference twice |
| Then | the two references differ |

## `T-259` Running out of references while wrapping an entrypoint's arguments fails the run

| Attribute | Value |
| --- | --- |
| unverifiable | exhausting the table takes every id the wire allows, and no public seam lowers that ceiling |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Handle table cannot issue another reference |
| When | a run is given an argument needing a new reference |
| Then | the run fails as a Sandbox failure before the guest runs |

## `T-260` Discarding a Sandbox releases every host object its invocations referenced

| Attribute | Value |
| --- | --- |
| unverifiable | release shows only through garbage collection, whose timing no test controls |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose invocations referenced host objects |
| When | the Sandbox is discarded |
| Then | none of those objects outlives it |

## `T-261` Every id a table holds names an object the guest was handed

| Attribute | Value |
| --- | --- |
| unverifiable | it holds for every id of every table, and a test reaches finitely many |

| Step | Statement |
| --- | --- |
| Given | an invocation's Handle table |
| When | any id it holds is resolved |
| Then | it names an object that was handed to the guest |

## `T-263` Both frontends refuse a stale reference the same way

| Attribute | Value |
| --- | --- |
| unverifiable | every invocation begins in a fresh guest, so no guest code can present an earlier reference |

| Step | Statement |
| --- | --- |
| Given | a scenario presenting a reference an earlier invocation issued |
| When | both frontends run it |
| Then | they observe the same refusal |

## `T-266` An unrescued internal failure fails the invocation as a Sandbox failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service the host answers as an internal failure |
| When | guest code calls it without rescuing |
| Then | the invocation fails as a Sandbox failure |

## `T-267` A nested structure a Service answers crosses back unchanged

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service echoing what it receives |
| When | guest code passes an Array of Hashes |
| Then | the guest receives that structure back |

## `T-271` A call through a stale reference is refused as an undefined target

| Step | Statement |
| --- | --- |
| Given | an invocation |
| When | the guest dispatches through a reference that is no longer live |
| Then | the call is refused as an undefined target |

## `T-275` Both references to one object resolve to it

| Step | Statement |
| --- | --- |
| Given | a Handle table |
| When | the same object is allocated a reference twice |
| Then | both references resolve to that object |

## `T-277` A request its receiver does not serve is answered as unsupported

| Step | Statement |
| --- | --- |
| Given | a request under a tag the host or the guest does not serve |
| When | that receiver reads it |
| Then | it answers that it does not serve the operation, rather than failing the exchange |

## `T-279` A call the host does not serve raises a rescuable refusal

| Step | Statement |
| --- | --- |
| Given | a host that answers a guest's Service call as unsupported |
| When | the guest script makes the call |
| Then | the call raises `Kobako::UnsupportedError` with the host's message |

## `T-281` A guest that does not compile answers a compile as unsupported

| Attribute | Value |
| --- | --- |
| relates | `T-181` |

| Step | Statement |
| --- | --- |
| Given | a guest that did not implement compiling its Snippets |
| When | a compile reaches it |
| Then | it answers that it does not serve the operation |

## `T-282` What a Service raises beyond StandardError ends the run

| Attribute | Value |
| --- | --- |
| relates | `T-140` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service whose method raises `Interrupt` |
| When | the script calls it and rescues every failure |
| Then | the run raises `Interrupt` in the Host App |

## `T-286` An answer larger than a message carries is the Service's failure

| Attribute | Value |
| --- | --- |
| refines | `T-044` |

| Step | Statement |
| --- | --- |
| Given | a Service answering more bytes than one message carries |
| When | the guest calls it |
| Then | the call raises a Service failure naming the limit |

## `T-287` A Call the host could not answer is a wire-level failure naming why

| Attribute | Value |
| --- | --- |
| relates | `T-244` |

| Step | Statement |
| --- | --- |
| Given | a host frontend whose handler gives no answer to a Call |
| When | the guest calls it |
| Then | the call raises `Kobako::Transport::Error` naming why |

## `T-288` A Call carrying more values than the budget allows is contained

| Attribute | Value |
| --- | --- |
| refines | `T-043` |

| Step | Statement |
| --- | --- |
| Given | a dispatch to a bound Service's public method, its arguments holding more values than one guest payload may |
| When | the host reads it |
| Then | it answers on the fault arm as an internal failure |

## `T-390` A dispatch routes before it reads the arguments

| Attribute | Value |
| --- | --- |
| refines | `T-075` |
| relates | `T-043` |

| Step | Statement |
| --- | --- |
| Given | a dispatch the host cannot route, carrying arguments the host cannot read. It names no bound Service, or a method the Service does not expose |
| When | both frontends read it |
| Then | each answers on the fault arm as an undefined target. Routing reads only the target and the method, so the arguments stay unread |

## `T-393` A guest that does not run as a process answers a main as unsupported

| Attribute | Value |
| --- | --- |
| relates | `T-281` |

| Step | Statement |
| --- | --- |
| Given | a guest that did not implement running as a process |
| When | a main request reaches it |
| Then | it answers that it does not serve the operation |

## `T-400` A Service's exception reaches the guest whatever its text is

| Attribute | Value |
| --- | --- |
| refines | `T-140` |

| Step | Statement |
| --- | --- |
| Given | a Service raising an exception whose class name or message is not in UTF-8, or whose `message` itself raises |
| When | the guest calls it |
| Then | the call raises the Service's failure naming the class. It carries the message in UTF-8, or no message where asking for it raised |

## `T-467` A Service's exception class without a name goes by the nearest one that has it

| Attribute | Value |
| --- | --- |
| refines | `T-400` |
| relates | `T-140` |

| Step | Statement |
| --- | --- |
| Given | a Service raising a class no constant reaches or one under such a module. It has a message, none, or one naming its class |
| When | the guest calls it and reads the failure |
| Then | the failure names the nearest class above it that has a name, inside the message too. Ruby writes the class itself by its address in the host, which the guest never reads |

## `T-468` A Service's exception carries no address of a host object

| Attribute | Value |
| --- | --- |
| refines | `T-140` |
| relates | `T-467` |

| Step | Statement |
| --- | --- |
| Given | a Service raising an exception whose message holds an object Ruby writes by its address, as a `KeyError` does |
| When | the guest calls it and reads the failure |
| Then | the message names the object's class without the address, whatever follows it. An address would tell a guest where the host keeps its memory |

## `T-471` A reference to an object that cannot be a key fails as the guest's value

| Attribute | Value |
| --- | --- |
| refines | `T-035` |
| relates | `T-037` |

| Step | Statement |
| --- | --- |
| Given | a Service handing out an object without `hash`, as a `BasicObject` is |
| When | guest code answers a Hash keyed by it, or passes that Hash to a Service |
| Then | the answer raises `Kobako::SandboxError` in the Host App. The call reaches no Service, raising `Kobako::NoServiceError` in the guest |

## `T-472` A service answers a name the guest's Kernel keeps private

| Attribute | Value |
| --- | --- |
| refines | `T-006` |
| relates | `T-114` |

| Step | Statement |
| --- | --- |
| Given | a Service defining `warn` and `format`, bound at a path and handed out as a reference |
| When | guest code calls them on either |
| Then | the Service answers. A name Kernel makes public, as `hash`, stays the guest's own |

## `T-473` A method a script gives every object hides no service method

| Attribute | Value |
| --- | --- |
| refines | `T-472` |

| Step | Statement |
| --- | --- |
| Given | a script or a snippet giving every object a method named as a Service's. It defines one at its top level, in Object, or in Kernel, or includes a module there |
| When | it calls the Service's method, on its path or on a reference |
| Then | the Service answers, and any other object runs the script's own. One defined on the Service's constant itself answers there. A name every object had before the script stays the guest's |

## `T-474` A call through send reaches a service whole

| Attribute | Value |
| --- | --- |
| refines | `T-006` |
| relates | `T-472` |

| Step | Statement |
| --- | --- |
| Given | a Service taking an argument, a keyword, and a block |
| When | guest code calls it through `send`, `__send__`, or `public_send`, on its path or on a reference |
| Then | each crosses as in a plain call. A method the guest's object has itself answers instead |

## `T-475` A subclass of a type the wire carries is none of its types

| Attribute | Value |
| --- | --- |
| refines | `T-001` |
| relates | `T-066`, `T-029` |

| Step | Statement |
| --- | --- |
| Given | a String, Array, or Hash of a subclass, or with a method of its own. Its author may not foresee handing over what it holds |
| When | a Service answers or yields it, or the String is handed to an entrypoint |
| Then | the guest receives a reference to it, and no block receives it. An Array or a Hash handed to an entrypoint crosses as the data the host passed. A String of a subclass keying one raises `TypeError` |

## `T-476` A value narrowing itself crosses as a reference, whatever it extends

| Attribute | Value |
| --- | --- |
| refines | `T-001` |
| relates | `T-475` |

| Step | Statement |
| --- | --- |
| Given | a String, Array, or Hash of a subclass defining `respond_to_guest?` |
| When | the host hands it over as an entrypoint's argument or an answer |
| Then | the guest receives a reference, and none of what the value holds |

## `T-477` A Service's constant calls the guest's own methods on itself

| Attribute | Value |
| --- | --- |
| refines | `T-472` |
| relates | `T-473` |

| Step | Statement |
| --- | --- |
| Given | guest code defining a method on a Service's constant |
| When | that method calls a name Kernel keeps private, or a helper of the script, without a receiver |
| Then | the guest's own method runs, as in any other method |
