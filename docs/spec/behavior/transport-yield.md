# Yield re-entry

What happens when a host Service calls back into the block the guest handed it.

### Conversation closes

A yield turns one dispatch into a conversation. The guest calls out, the host calls back, and either side may end it. The scenarios follow every way that conversation can close: a value, a break, a fall-through, a raise. Each unwinds a different distance.

The block-failure scenarios are about what a failure leaves behind. A Service may rescue one raise, hold it, and yield again. The second block's answer must then not be the first block's failure. A failure already rescued must not reappear as a later refusal.

Both are witnessed because neither shows up in the single-yield case.

### Exits past the Service

A `break` or a `return` leaves the block for a frame further out. A yield names the frame whose block it runs, but an exit names nothing. The guest keeps the exit, and each host frame it passes only unwinds its Service. So the exit lands where it would through a plain method, however many Calls lie between.

### Raising exits

The exits that raise are followed too. Each ends the conversation somewhere the ordinary closes cannot reach:

- An answer the wire cannot carry.
- A Yielder reached after its frame returned.
- A block run on a fiber other than its invocation's.

The last two exits have no parity scenario, because the frontends close them at different times. One refuses the block when it runs. The other lends its Yielder to the frame's thread alone, so a Service storing or sending it never builds. Each is witnessed on its own frontend.

## Includes

- `test/e2e/test_yield*.rb`
- `test/e2e/test_unconvertible_string.rb`
- `test/unit/transport/test_yielder.rb`
- `test/parity/test_yield.rb`
- `crates/kobako/src/dispatch.rs`
- `crates/kobako/src/yielder.rs`
- `crates/kobako/src/msgpack/yielder.rs`
- `crates/kobako/tests/integration/byte_surface.rs`
- `crates/kobako-runtime/src/endpoint/dispatch.rs`

## `T-083` A Service can tell that the guest passed it a block

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that reports whether it was given a block |
| When | guest code calls it with a block |
| Then | the Service reports that it was |

## `T-084` A Service can tell that the guest passed it no block

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that reports whether it was given a block |
| When | guest code calls it without a block |
| Then | the Service reports that it was not |

## `T-085` Yielding answers with what the block said

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields once |
| When | guest code calls it with a block returning a value |
| Then | the Service receives that value from the yield |

## `T-086` Yielding several times runs the block each time

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields several times |
| When | guest code calls it with a block |
| Then | the block runs once per yield |

## `T-087` A block may reach back out to another Service

| Step | Statement |
| --- | --- |
| Given | a Sandbox with two bound Services, one of which yields |
| When | guest code's block calls the other Service |
| Then | the outer yield receives the block's value, built from the nested call's answer |

## `T-088` A Service given a block need not use it

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that never yields |
| When | guest code calls it with a block |
| Then | the call answers without running the block |

## `T-089` Breaking out of a block unwinds the Service

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields |
| When | guest code's block breaks with a value |
| Then | the call answers that value without the Service finishing |

## `T-090` Breaking out of a lambda leaves the Service running

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields to a lambda |
| When | the lambda breaks with a value |
| Then | the Service goes on to answer with that value |

## `T-092` Each nested frame carries its own block

| Step | Statement |
| --- | --- |
| Given | a Sandbox with bound Services yielding into one another |
| When | guest code drives two nested yields |
| Then | each frame yields to the block it was given |

## `T-093` A refused nested call leaves the outer block usable

| Step | Statement |
| --- | --- |
| Given | a Sandbox with bound Services yielding into one another |
| When | the inner call is refused and the outer block runs on |
| Then | the outer yield still answers |

## `T-094` A raise inside the block surfaces where the Service yielded

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields |
| When | guest code's block raises |
| Then | the Service sees the failure at its yield |

## `T-095` An unrescued block raise stays the guest's own exception

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields |
| When | guest code's block raises and nobody rescues it |
| Then | the guest can rescue it as the exception it raised |

## `T-096` A Service that rescues the block reports its own failure instead

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that rescues what its yield raised |
| When | guest code's block raises |
| Then | the guest sees the Service's failure rather than its own |

## `T-097` A rescued block failure leaves nothing behind

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service rescued a raise from the block it yielded to |
| When | the invocation continues |
| Then | no trace of that failure reaches the next yield |

## `T-098` A held failure answers only for the block that raised it

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service holds a failure from one block |
| When | another block is yielded to |
| Then | the held failure does not answer for it |

## `T-099` A rescued failure does not answer that block's later refusal

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service rescued one failure from a block |
| When | the same block is refused later for another reason |
| Then | the later refusal is reported as its own |

## `T-100` A reference in the block's answer becomes its object

| Step | Statement |
| --- | --- |
| Given | a yield whose block answered with a capability reference |
| When | the Service receives the answer |
| Then | it holds the original host object |

## `T-101` An answer carrying no reference crosses unchanged

| Step | Statement |
| --- | --- |
| Given | a yield whose block answered with an ordinary value |
| When | the Service receives the answer |
| Then | it holds that value unchanged |

## `T-103` Both frontends yield and answer the same way

| Step | Statement |
| --- | --- |
| Given | a scenario whose Service yields once to a guest block |
| When | both frontends run it |
| Then | they observe the same value |

## `T-104` Both frontends unwind a break and fall through a next the same way

| Step | Statement |
| --- | --- |
| Given | a scenario exercising both block exits |
| When | both frontends run it |
| Then | they observe the same values |

## `T-105` Both frontends carry a nested dispatch through a block the same way

| Step | Statement |
| --- | --- |
| Given | a scenario whose block dispatches to another Service |
| When | both frontends run it |
| Then | they observe the same value |

## `T-106` Both frontends carry a block exit past the Service the same way

| Step | Statement |
| --- | --- |
| Given | a scenario whose block returns from the method around the Call |
| When | both frontends run it |
| Then | they observe the same value |

## `T-107` Both frontends surface an unrescued block raise the same way

| Step | Statement |
| --- | --- |
| Given | a scenario whose block raises with nobody to rescue it |
| When | both frontends run it |
| Then | they attribute it the same way |

## `T-134` A return from the block leaves the method around the Call

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields |
| When | guest code's block returns a value from the method around the Call |
| Then | that method answers the value without the Service finishing |

## `T-135` An answer the wire cannot carry is refused at the yield site

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields |
| When | guest code's block answers a value having no wire representation |
| Then | the invocation fails rather than carrying a coerced value across |

## `T-136` A Yielder reached after its frame returned

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that stored the block it was yielded |
| When | a later dispatch calls that stored block |
| Then | the invocation fails naming a local jump |

## `T-154` A yield argument the host cannot write is the Service's to handle

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding a value having no wire representation |
| Given | the Service rescuing that refusal |
| When | guest code calls it with a block |
| Then | the invocation answers what the Service returned |

## `T-155` The refusal names the position it failed at

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding a value having no wire representation |
| When | the Service rescues the refusal and reads it |
| Then | it names the yield the value could not cross |

## `T-156` The block never runs

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding a value having no wire representation |
| When | guest code's block records that it ran |
| Then | the record shows it did not |

## `T-157` Unrescued, it is the Service that failed

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding a value having no wire representation |
| When | the Service leaves the refusal unrescued |
| Then | it reaches the Host App as a Service failure |

## `T-158` The refusal is worded as kobako's own

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service left a yield refusal unrescued |
| When | the Host App reads the failure's message |
| Then | it does not wear the shape a Service's own exception crosses in |

## `T-159` A yield argument that nests without end refuses at the same site

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding a value that nests without end |
| Given | the Service rescuing that refusal |
| When | guest code calls it with a block |
| Then | the invocation answers what the Service returned |

## `T-165` A guest that trapped inside a block aborts the yield

| Step | Statement |
| --- | --- |
| Given | a Service yielding to a block |
| When | the guest traps before answering |
| Then | the yield is abandoned rather than answered |

## `T-166` A yield answer the schema cannot read aborts the yield

| Step | Statement |
| --- | --- |
| Given | a Service yielding to a block through the schema seam |
| When | the answer is framed, but its payload is bytes the schema cannot read |
| Then | the yield is abandoned rather than answered |

## `T-170` A yield on the byte seam carries the Host App's own bytes

| Step | Statement |
| --- | --- |
| Given | a Service yielding arguments the Host App encoded itself |
| When | the block answers |
| Then | the block's own answer comes back as bytes for the Host App to read |

## `T-172` A yield through the schema seam ships one frame and reads the answer back

| Step | Statement |
| --- | --- |
| Given | a Service yielding values rather than bytes |
| When | the block answers |
| Then | the arguments crossed as one frame |

## `T-184` A yield failure is categorised by whose failure it is

| Step | Statement |
| --- | --- |
| Given | each way a yield can end badly |
| When | the failure is categorised |
| Then | each names the side it belongs to, carrying what a guest needs to continue |

## `T-187` An unrescued block raise reaches the Host App as the guest's own failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields and lets its block's failure through |
| When | guest code's block raises and nothing in the guest rescues it |
| Then | it fails as a Sandbox failure under the class the guest raised |

## `T-188` A break from a nested block ends only the Service that yielded to it

| Step | Statement |
| --- | --- |
| Given | a Sandbox with bound Services yielding into one another |
| When | the inner block breaks with a value |
| Then | the outer block resumes with that value as the inner call's answer |

## `T-189` A Service's answer is its own, not its block's

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields several times and answers a value of its own |
| When | guest code calls it with a block |
| Then | the call answers the Service's value rather than the block's last one |

## `T-202` A Service's own failure crosses under its class name

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that rescues what its yield raised and raises its own exception |
| When | guest code's block raises |
| Then | the failure's message leads with the Service exception's class |

## `T-203` A block answer the wire cannot carry reaches the Host App as a Service failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields |
| Given | a guest block answering a value having no wire representation |
| When | nobody rescues the failure |
| Then | it fails as a Service failure |

## `T-204` A refused block answer names the type error it stands for

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that yields |
| When | guest code's block answers a value having no wire representation |
| Then | the failure's message names the type error and the slot it stopped at |

## `T-205` A Yielder reached after its frame returned is the Service's failure

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that stored the block it was yielded |
| When | a later dispatch calls that stored block and nobody rescues the failure |
| Then | it fails as a Service failure |

## `T-216` A yield whose arguments nest past the wire's depth refuses at the yield site

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding arguments one level past the wire's deepest nesting |
| Given | the Service rescuing that refusal |
| When | guest code calls it with a block |
| Then | the invocation answers what the Service returned |

## `T-217` Yield arguments at the wire's depth reach the block

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding arguments at the wire's deepest nesting |
| Given | the depth counts the arguments as the one list they travel in |
| When | guest code calls it with a block that measures what it received |
| Then | the block receives them nested to that depth |

## `T-231` A block takes a yield as a block takes arguments

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding whatever it was called with |
| When | its block declares fewer arguments than it is yielded, or more |
| Then | the extras are dropped and the missing ones are nil |

## `T-232` A lambda block refuses a yield of the wrong count

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding two arguments |
| When | guest code passes it a lambda taking one as the block |
| Then | the Service's yield fails with the guest's `ArgumentError` |

## `T-233` `next` answers the yield as falling through does

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service yielding twice |
| When | the block ends once with `next` and a value and once by falling through |
| Then | each yield receives the value its block ended with |

## `T-248` Time around a yield counts against the deadline

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service spends past the deadline before yielding |
| When | guest code calls it with a block that does nothing |
| Then | the invocation ends at the deadline |

## `T-249` Memory a yielded block grows counts against the budget

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service yields to a block that grows memory |
| When | the budget is too small for what the block grows |
| Then | the invocation fails as the budget's own trap |

## `T-250` An unframeable yield answer fails the Service's yield as a trap

| Step | Statement |
| --- | --- |
| Given | a Service yielding to a block |
| When | the guest answers with no bytes, or with an arm outside the live set |
| Then | the Service's yield fails as a trap |

## `T-253` The block reaches the Service as an ordinary block

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service that hands its block on to code knowing nothing of kobako |
| When | guest code calls it with a block |
| Then | that code runs the guest block as it would any other |

## `T-255` A frontend lending its Yielder for the frame alone cannot store it

| Step | Statement |
| --- | --- |
| Given | a frontend whose Yielder borrows the dispatch frame |
| When | a Service is written to keep that Yielder for a later dispatch |
| Then | the Service does not build |

## `T-262` Nested yields carry no depth limit of their own

| Attribute | Value |
| --- | --- |
| unverifiable | no depth is the last, so a finite test cannot show there is no limit |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Service that yields to a block calling the Service again |
| When | guest code nests those yields ever deeper |
| Then | only the guest's stack and the host's bound the depth |

## `T-264` A guest that trapped is not entered again

| Step | Statement |
| --- | --- |
| Given | a Service that rescues the failure of a yield whose block trapped |
| When | the Service yields to the block again |
| Then | the block does not run again |

## `T-268` A yield through the schema seam reads the block's answer back as a value

| Step | Statement |
| --- | --- |
| Given | a Service yielding values rather than bytes |
| When | the block answers |
| Then | the Service receives the answer as this schema's value |

## `T-276` A Service rescuing a trapped yield does not hide the trap

| Step | Statement |
| --- | --- |
| Given | a Service that rescues the failure of a yield whose block trapped |
| When | the Service yields to the block again |
| Then | the invocation fails as the first trap |

## `T-278` A yield the guest does not serve fails at the Service's yield

| Step | Statement |
| --- | --- |
| Given | a Service yielding to a block of a guest that supports no block |
| When | the guest answers the yield as unsupported |
| Then | the Service's yield raises that the guest does not serve it, rather than trapping |

## `T-280` An unsupported yield left unrescued is worded as kobako's own

| Attribute | Value |
| --- | --- |
| relates | `T-158`, `T-278` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose Service left an unsupported yield unrescued |
| When | the Host App reads the failure's message |
| Then | it does not wear the shape a Service's own exception crosses in |

## `T-283` A stored block called inside a later Call runs as itself

| Attribute | Value |
| --- | --- |
| refines | `T-092` |

| Step | Statement |
| --- | --- |
| Given | a Service storing an open Call's block, and a later Call with its own block |
| When | the later Service calls the stored block |
| Then | the stored block runs, and the later Call's block does not |

## `T-284` A stored block's raise left unrescued stays the guest's own exception

| Attribute | Value |
| --- | --- |
| refines | `T-095` |
| relates | `T-283` |

| Step | Statement |
| --- | --- |
| Given | a Service storing an open Call's block, run by a later Service |
| When | the block raises and neither Service rescues it |
| Then | guest code around the first Call rescues the exception the block raised |

## `T-285` A break from a stored block inside a later Call ends the Call that carried it

| Attribute | Value |
| --- | --- |
| refines | `T-089` |
| relates | `T-283` |

| Step | Statement |
| --- | --- |
| Given | a Service storing an open Call's block, run by a later Service |
| When | the block breaks with a value |
| Then | the first Call answers that value, with neither Service finishing |

## `T-289` A block answer past the value budget never reaches the Service

| Attribute | Value |
| --- | --- |
| relates | `T-288` |

| Step | Statement |
| --- | --- |
| Given | a Service yielding to a block that answers more values than one guest payload may hold |
| When | the block answers |
| Then | the yield raises instead of answering the Service |

## `T-290` A block run on another thread refuses before it reaches the guest

| Attribute | Value |
| --- | --- |
| relates | `T-136` |

| Step | Statement |
| --- | --- |
| Given | a Service running its block on a thread of its own |
| When | guest code calls it with a block |
| Then | the block raises a thread error instead of running |

## `T-291` A block run on another fiber refuses before it reaches the guest

| Attribute | Value |
| --- | --- |
| relates | `T-290` |

| Step | Statement |
| --- | --- |
| Given | a Service running its block inside an external enumerator |
| When | guest code calls it with a block |
| Then | the block raises a thread error instead of running |

## `T-292` A return from a stored block inside a later Call leaves the method around the first

| Attribute | Value |
| --- | --- |
| refines | `T-134` |
| relates | `T-283`, `T-285` |

| Step | Statement |
| --- | --- |
| Given | a Service storing an open Call's block, run by a later Service |
| When | the block returns a value from the method around the first Call |
| Then | that method answers the value, with neither Service finishing |

## `T-293` A Service's ensure runs as a block exit unwinds it

| Attribute | Value |
| --- | --- |
| relates | `T-089`, `T-134` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service whose yield sits inside an ensure clause |
| When | guest code's block breaks |
| Then | the ensure clause runs before the call answers |

## `T-294` A Service cannot rescue a block exit

| Attribute | Value |
| --- | --- |
| relates | `T-089`, `T-134` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service whose bare rescue surrounds its yield |
| When | guest code's block breaks with a value |
| Then | the call answers that value rather than the Service's rescue |

## `T-295` A Service yielding again while a block exit unwinds it runs the block, and the exit goes on

| Attribute | Value |
| --- | --- |
| refines | `T-293` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a bound Service whose ensure clause yields again |
| When | guest code's block breaks on the first yield and answers on the second |
| Then | the second yield receives the answer, and the call answers the first break's value |

## `T-391` A block the guest traps in fails the Service's yield as the run's own trap

| Attribute | Value |
| --- | --- |
| refines | `T-165` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a timeout, and a Service yielding to a block |
| When | the guest's block loops until the timeout |
| Then | the Service's yield fails as the trap the run fails with, here the Sandbox's timeout. CRuby's `Timeout` raises in whatever code is running |

## `T-392` A block that traps after a refused growth fails the yield as the memory cap's trap

| Attribute | Value |
| --- | --- |
| refines | `T-391` |

| Step | Statement |
| --- | --- |
| Given | a sandbox whose memory cap refused a growth of its guest |
| When | the guest's block then traps inside a service's yield |
| Then | the yield fails as the memory cap's trap, before the run settles |

## `T-394` A yield that brings back no block outcome is the exchange's failure

| Attribute | Value |
| --- | --- |
| refines | `T-184` |
| relates | `OB-113` |

| Step | Statement |
| --- | --- |
| Given | a service yielding to a block and rescuing nothing |
| When | the block answers past the message cap |
| Then | the guest's call raises `Kobako::Transport::Error` with the reason, the same through both frontends |

## `T-395` A trap a service raises of its own stays the service's failure

| Attribute | Value |
| --- | --- |
| relates | `T-394`, `T-202` |

| Step | Statement |
| --- | --- |
| Given | a service that runs a sandbox of its own inside a call carrying a block |
| When | that run's `Kobako::TrapError` leaves the service |
| Then | the guest's run fails as a service failure naming the class |

## `T-396` A yield whose arguments pass the message cap refuses at the yield site

| Attribute | Value |
| --- | --- |
| refines | `T-184` |
| relates | `T-216`, `T-394` |

| Step | Statement |
| --- | --- |
| Given | a service yielding arguments past the message cap, which rescues the refusal or lets it through |
| When | guest code calls it with a block |
| Then | the block never runs. Rescued, the call answers what the service returned. Let through, it is the service's failure in both frontends |

## `T-397` A refused yield argument tells the guest nothing of what it held

| Attribute | Value |
| --- | --- |
| relates | `T-158`, `T-396` |

| Step | Statement |
| --- | --- |
| Given | a service rescuing nothing, which yields a host object, a string past the message cap, or one unconvertible to UTF-8 |
| When | the guest reads the failure's message |
| Then | the message carries neither the argument's contents nor its class |

## `T-398` A break from a block run inside another sandbox's Call ends the Call that carried it

| Attribute | Value |
| --- | --- |
| refines | `T-089` |
| relates | `T-285` |

| Step | Statement |
| --- | --- |
| Given | a service that keeps its block and runs another sandbox, whose own service calls that block |
| When | the block breaks with a value |
| Then | the first Call answers that value, with neither service finishing. The other sandbox's guest never sees the break, nor goes on |

## `T-399` A yield's trap stays the exchange's failure however late the service raises it

| Attribute | Value |
| --- | --- |
| refines | `T-394` |
| relates | `T-184` |

| Step | Statement |
| --- | --- |
| Given | a service that rescues the trap of one yield, then the failure of another |
| When | it raises the trap it rescued |
| Then | the guest's call raises `Kobako::Transport::Error` with the trap's reason |

## `T-401` A service yielding many times keeps no finished yield's memory

| Attribute | Value |
| --- | --- |
| refines | `T-097` |

| Step | Statement |
| --- | --- |
| Given | a service that yields over and over within one Call, rescuing whatever a yield raises |
| When | the blocks together allocate more than `memory_limit` |
| Then | the run goes on, as a finished yield's objects can be collected, but for the raises the guest still keeps |

## `T-402` A block raise a Service lets go after yielding again stays the guest's own

| Attribute | Value |
| --- | --- |
| refines | `T-095` |
| relates | `T-097`, `T-399` |

| Step | Statement |
| --- | --- |
| Given | a Service that yields again after a block raised, from an `ensure` or after rescuing it |
| When | it lets go what the first block raised, whether the later block raised or answered |
| Then | the guest can rescue the very exception the first block raised |

## `T-403` A yield that never reached the guest is not counted

| Attribute | Value |
| --- | --- |
| refines | `T-402` |
| relates | `T-396` |

| Step | Statement |
| --- | --- |
| Given | a Service that rescues a yield refused for its arguments |
| When | its next yield's block raises and nobody rescues it |
| Then | the guest can rescue the very exception that block raised |

## `T-404` A block raise older than the newest sixteen answers as a Service failure

| Attribute | Value |
| --- | --- |
| refines | `T-402` |
| relates | `T-401` |

| Step | Statement |
| --- | --- |
| Given | a Service that rescued a block's raise in the bundled guest, then sixteen more |
| When | it lets go the first |
| Then | the guest's call raises `Kobako::ServiceError` naming the class and message the block raised |

## `T-405` One exception two yields raised answers for each of them

| Attribute | Value |
| --- | --- |
| refines | `T-402` |

| Step | Statement |
| --- | --- |
| Given | a Service whose two yields raised the same exception object |
| When | it lets the first go, and a later Call lets the second go |
| Then | the guest can rescue that exception from both calls |

## `T-466` A block exit a nested call ends leaves the one unwinding outside it

| Attribute | Value |
| --- | --- |
| refines | `T-295` |

| Step | Statement |
| --- | --- |
| Given | a Service whose ensure clause yields again as a block's break unwinds it |
| When | that second block calls another Service, whose own block breaks. That Service answers the break, or returns over it |
| Then | the inner break ends at the inner call, and the outer call answers the first break's value |

## `T-469` Nested yields that use up the host's stack end the run as a trap

| Attribute | Value |
| --- | --- |
| refines | `T-262` |
| relates | `OC-028` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Service that yields to a block calling it again, and a subscriber |
| When | the nesting runs out of the host's stack, raising `SystemStackError` in the Service |
| Then | the run raises `Kobako::TrapError` carrying its Execution, with that error as its `cause`. The subscriber is handed the same failed run |

## `T-470` A Service's own runaway recursion reaches the Host App as raised

| Attribute | Value |
| --- | --- |
| relates | `T-469` |

| Step | Statement |
| --- | --- |
| Given | a Ruby Service that calls itself without end, and no block open |
| When | guest code calls it |
| Then | the run raises the `SystemStackError`, as the script had no part in it |
