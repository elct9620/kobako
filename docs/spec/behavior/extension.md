# Extension

What installing a guest idiom with an optional host backend composes, and what stands behind its path.

### Why these scenarios

Installing an Extension is observable in two places. The first is what the composition leaves behind: a snippet under one name and a Service under another. The second is what stands behind that path once an invocation begins. The kind the backend declares decides it.

The dependency scenarios cover one more question: when that composition is checked, and how little the check asks.

Installing after the seal, an unmet dependency, and a malformed Extension all raise rather than compose. Each is settled here by what the refusal names. The dependency ones are settled twice over. When the check fires and what it can say are separate observations.

The `Storage` idiom the end-to-end witnesses install is an illustrative fixture. kobako ships no concrete Extension. So no scenario here states what that idiom does, only what installing one produces.

## Includes

- `test/unit/catalog/test_extensions.rb`
- `test/e2e/test_install.rb`
- `test/e2e/test_install_concurrency.rb`
- `test/parity/test_install.rb`
- `crates/kobako/src/extension.rs`
- `crates/kobako/tests/integration/install.rs`
- `crates/kobako/tests/integration/fillable.rs`

## `EX-001` The idiom becomes a snippet under the Extension's name

| Step | Statement |
| --- | --- |
| Given | an Extension named `File` carrying mruby source |
| When | `install` runs |
| Then | the snippet table holds one entry named `File` |

## `EX-002` The backend is bound where it says, not where the Extension is named

| Step | Statement |
| --- | --- |
| Given | an Extension named `File` whose backend declares the path `Storage` |
| When | `install` runs |
| Then | the backend object is bound at `Storage` |

## `EX-003` An idiom with nothing behind it binds nothing

| Step | Statement |
| --- | --- |
| Given | an Extension carrying source and no backend |
| When | `install` runs |
| Then | no Service is bound |

## `EX-004` Install chains

| Step | Statement |
| --- | --- |
| Given | an Extension carrying source |
| When | `install` runs |
| Then | it answers the registry it was called on |

## `EX-005` A method the idiom implements stays in the guest

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose source defines a method needing no host |
| When | guest code calls that method |
| Then | it answers without a dispatch to the host |

## `EX-006` A method the idiom cannot answer reaches the backend

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose backend is bound to a host object |
| When | guest code calls a method the idiom routes to that backend |
| Then | the host object's answer reaches the guest |

## `EX-007` An idiom is useful without a backend

| Step | Statement |
| --- | --- |
| Given | an installed Extension carrying source and no backend |
| When | guest code calls a method needing no host |
| Then | it answers |

## `EX-008` An unbacked idiom fails closed where it needs the host

| Step | Statement |
| --- | --- |
| Given | an installed Extension carrying source and no backend |
| When | guest code calls a method the idiom routes to a backend |
| Then | it fails as a Service failure |

## `EX-009` A backend declaring a fixed object is bound at install

| Step | Statement |
| --- | --- |
| Given | an Extension whose backend declares a fixed object |
| When | `install` runs |
| Then | that object is bound at the backend's path |

## `EX-010` A backend declaring a fixed object takes no part in per-invocation resolution

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose backend declares a fixed object |
| When | an invocation resolves its backends |
| Then | the resolution carries no entry for that path |

## `EX-011` A backend declaring a provider holds its path before the first resolution

| Step | Statement |
| --- | --- |
| Given | an Extension whose backend declares a provider |
| When | `install` runs |
| Then | the path is bound to the sentinel that stands for nothing yet |

## `EX-012` A backend declaring a provider yields a fresh object per invocation

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose backend declares a provider |
| When | a second invocation resolves its backends |
| Then | the path carries a different object than the first resolution gave it |

## `EX-013` A backend declares one kind or the other

| Step | Statement |
| --- | --- |
| Given | a backend declaration carrying both a fixed object and a provider |
| When | the backend is constructed |
| Then | the construction is refused |

## `EX-014` A backend declaring neither kind is a fillable

| Step | Statement |
| --- | --- |
| Given | an Extension whose backend declares neither a fixed object nor a provider |
| When | `install` runs |
| Then | the path is bound to the sentinel that stands for nothing yet |

## `EX-015` A fillable waits to be filled rather than resolved

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose backend declares neither kind |
| When | an invocation resolves its backends |
| Then | the resolution carries no entry for that path |

## `EX-016` One provider value is one resource

| Step | Statement |
| --- | --- |
| Given | two installed Extensions whose backends declare the same provider |
| When | an invocation resolves its backends |
| Then | the provider has been called once |

## `EX-017` A shared provider backs every path it was given to

| Step | Statement |
| --- | --- |
| Given | two installed Extensions whose backends declare the same provider |
| When | an invocation resolves its backends |
| Then | both paths carry the same object |

## `EX-018` Distinct providers are distinct resources

| Step | Statement |
| --- | --- |
| Given | two installed Extensions whose backends declare different providers |
| When | an invocation resolves its backends |
| Then | the two paths carry different objects |

## `EX-019` A provider's failure is the Host App's own

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose provider raises |
| When | an invocation resolves its backends |
| Then | the provider's own exception reaches the caller unwrapped |

## `EX-020` A provider's failure does not settle the Sandbox

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose provider raised on its first call and succeeds afterward |
| Given | an invocation that failed on that resolution |
| When | a later invocation resolves its backends |
| Then | the path carries the object the provider yielded |

## `EX-021` A fixed backend accumulates across invocations

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose backend declares a stateful host object as its fixed object |
| Given | an invocation that wrote to it through the guest idiom |
| When | a later invocation reads that value through the same idiom |
| Then | the written value comes back |

## `EX-022` A per-invocation backend accumulates nothing

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose backend declares a provider yielding a stateful host object |
| Given | an invocation that wrote to it through the guest idiom |
| When | a later invocation reads that value through the same idiom |
| Then | the value is absent |

## `EX-023` A satisfied dependency passes the seal

| Step | Statement |
| --- | --- |
| Given | two installed Extensions, one declaring the other in `depends_on` |
| When | the registries seal |
| Then | the seal answers its registry |

## `EX-024` A dependency is matched as a name, not as a spelling

| Step | Statement |
| --- | --- |
| Given | two installed Extensions whose dependency entry and name are written one as text and one as a name |
| When | the registries seal |
| Then | the seal answers its registry |

## `EX-025` Presence is all that is asserted, so cycles stand

| Step | Statement |
| --- | --- |
| Given | two installed Extensions each declaring the other in `depends_on` |
| When | the registries seal |
| Then | the seal answers its registry |

## `EX-026` The dependency assertion is a gate, not a recurring check

| Step | Statement |
| --- | --- |
| Given | a registry that has sealed once |
| Given | an Extension added afterward whose `depends_on` names nothing installed |
| When | the registries seal again |
| Then | the seal answers its registry |

## `EX-027` Every idiom is in place before any of them runs

| Step | Statement |
| --- | --- |
| Given | two installed Extensions, the dependent one installed first, whose source names the other's constant |
| When | guest code calls the dependent Extension's method |
| Then | it answers with the value read from the other Extension's constant |

## `EX-028` An install after registration is sealed

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose first invocation has completed |
| When | the Extension is installed |
| Then | the refusal names the first invocation |

## `EX-029` An unmet dependency refuses the first invocation

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding an Extension that names a dependency nothing installed |
| When | the first invocation begins |
| Then | the refusal names the missing Extension |

## `EX-030` An unmet dependency's refusal names the Extension that asked

| Step | Statement |
| --- | --- |
| Given | a registry holding an Extension that names a dependency nothing installed |
| When | the registry is sealed |
| Then | the refusal names both the Extension and the dependency |

## `EX-031` A failed seal is checked again on the next attempt

| Step | Statement |
| --- | --- |
| Given | a registry whose seal already failed on an unmet dependency |
| When | the registry is sealed again |
| Then | it is refused again |

## `EX-032` An idiom that is not source

| Step | Statement |
| --- | --- |
| Given | an Extension whose idiom is not text |
| When | the Extension is installed |
| Then | the refusal names the idiom |

## `EX-033` A backend that declares no kind

| Step | Statement |
| --- | --- |
| Given | an Extension whose `backend` exposes neither `path`, `object`, nor `provider` |
| When | the Extension is installed |
| Then | the refusal names the backend |

## `EX-037` An unfilled backend fails closed where the guest reaches it

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose backend nothing filled |
| When | the guest dispatches to the path it stands at |
| Then | the invocation fails as a Service failure rather than reaching nothing |

## `EX-038` Both frontends compose an installed idiom the same way

| Step | Statement |
| --- | --- |
| Given | a scenario installing an Extension whose idiom answers one method itself and leaves another to its backend |
| When | both frontends run it |
| Then | they observe the same values |

## `EX-039` Both frontends keep a fixed backend across invocations the same way

| Step | Statement |
| --- | --- |
| Given | a scenario installing an Extension whose fixed backend counts the calls it answers |
| Given | two invocations each calling it |
| When | both frontends run it |
| Then | they observe the same counts |

## `EX-040` Both frontends give each invocation a fresh per-invocation backend the same way

| Step | Statement |
| --- | --- |
| Given | a scenario installing an Extension whose per-invocation backend counts the calls it answers |
| Given | two invocations each calling it |
| When | both frontends run it |
| Then | they observe the same counts |

## `EX-041` An Extension of the Host App's own making installs

| Step | Statement |
| --- | --- |
| Given | an Extension the Host App defined itself, carrying a name and an idiom |
| When | `install` runs |
| Then | the install is accepted |

## `EX-042` A provider is called whether or not the guest reaches its path

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose backend declares a provider that raises |
| When | an invocation runs guest code that never names the backend's path |
| Then | the provider's own exception reaches the caller |

## `EX-043` An unmet dependency leaves no run behind

| Step | Statement |
| --- | --- |
| Given | a Sandbox holding an Extension that names a dependency nothing installed |
| When | the first invocation begins |
| Then | no Execution is produced |

## `EX-044` A callable declared as the fixed object is bound, never called

| Step | Statement |
| --- | --- |
| Given | a backend declaring a callable as its fixed object |
| When | the Extension is installed and an invocation resolves its backends |
| Then | the callable itself is bound at the path |

## `EX-045` An Extension name is refused as a snippet name is

| Step | Statement |
| --- | --- |
| Given | an Extension whose name is not a constant name |
| When | it is installed |
| Then | it is refused with the refusal a snippet of that name receives |

## `EX-046` A backend path is refused as a bind is

| Step | Statement |
| --- | --- |
| Given | a backend whose path carries a segment that is not a constant name |
| When | its Extension is installed |
| Then | it is refused with the refusal a bind at that path receives |

## `EX-047` A raising provider stops the invocation before the guest runs

| Step | Statement |
| --- | --- |
| Given | an installed Extension whose provider raises |
| Given | a bound Service the guest code calls first |
| When | an invocation runs |
| Then | the Service is never called |

## `EX-048` Concurrent invocations each receive their own provider object

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose installed Extension resolves its backend through a provider |
| When | several invocations hold their backend at once |
| Then | each keeps its own object and none sees another's |

## `EX-049` A callable declared as the fixed object is never called

| Step | Statement |
| --- | --- |
| Given | a backend declaring a callable as its fixed object |
| When | the Extension is installed and an invocation resolves its backends |
| Then | the callable is never called |

## `EX-050` A dependency list of another class raises TypeError at install

| Attribute | Value |
| --- | --- |
| refines | `S-213` |
| relates | `EX-023` |

| Step | Statement |
| --- | --- |
| Given | an Extension whose `depends_on` is not an Array, or holds an entry neither a Symbol nor a String |
| When | it is installed |
| Then | it raises `TypeError`, before any invocation |

## `EX-051` A refused install leaves nothing behind

| Attribute | Value |
| --- | --- |
| relates | `EX-001`, `EX-002` |

| Step | Statement |
| --- | --- |
| Given | an Extension whose backend path is already bound, or whose name a snippet already took |
| When | either frontend installs it, and the install is refused |
| Then | neither its snippet nor its Service is registered |
