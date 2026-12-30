# Services

A service is a host object the guest reaches by a constant name. It is the
guest's only route to host code, so what you bind is what the guest may call.

```
   Host App                        guest script
+-------------+   bind    +---------------------------+
| any object  |---------->| MyService::KV (proxy)     |
+-------------+           +---------------------------+
       ^                     |
       |   call over wire    |
       +---------------------+
```

Which methods a bound object exposes, and how to narrow them, is in
[Security Model](security.md).

## Binding Paths

`bind` places an object at a constant path, and the guest calls its public
methods through a proxy of that name.

```ruby
class User
  attr_reader :name

  def initialize(name:) = @name = name
end

sandbox.bind("Project::User", User.new(name: "alice"))
sandbox.bind("KV::Lookup", ->(key) { redis.get(key) })

sandbox.eval(<<~RUBY)
  Project::User.name         # => "alice"
  KV::Lookup.call("user_42") # => "..."
RUBY
```

`Symbol` keyword arguments reach the host method's keywords unchanged.

| A path that | Raises |
|---|---|
| has a segment not matching `/\A[A-Z]\w{0,65533}\z/` | `ArgumentError` |
| sits under `Kobako`, kept by the guest binary | `ArgumentError` |
| arrives after the first invocation | `FrozenError` |

## Per-Invocation Bindings

Some objects belong to one run: the current request, the acting user, a
per-tenant store. `bind(path)` without an object declares a fillable, and the
`#eval`, `#run`, or `#open` block fills it through the `Context`.

```ruby
sandbox.bind("Req::Current")  # declared, unfilled

sandbox.eval("Req::Current.user_id") { |ctx| ctx.bind("Req::Current", request) }
```

| Binding | Lives for | Unfilled call |
|---|---|---|
| `bind(path, object)` | the sandbox | — |
| `bind(path)` | nothing until filled | `Kobako::ServiceError` |
| `ctx.bind(path, object)` | one invocation, shadowing either | — |

The `Context` is spent once the block returns, so a `ctx` kept past it raises
`ArgumentError`. The [multi-tenant example](../../examples/multi-tenant/) runs
this shape end to end.

## Service Blocks

A service method may take a guest block with `&blk` and `yield` into it. The
block runs inside the guest, and its `break`, `next`, `return`, and exceptions
land where they would through a plain method.

```ruby
sandbox.bind("Seq::Map", ->(items, &blk) { items.map(&blk) })

sandbox.eval("Seq::Map.call([1, 2, 3]) { |x| x * 2 }").value # => [2, 4, 6]
```

A `yield` that cannot complete raises at the service's call site, so the
service may rescue it. Left unrescued, or raised again after later yields, a
`BlockError` hands the guest its own exception back. The bundled guest keeps the
newest sixteen, and an older one fails the service call. A `TrapError` for an oversized answer reaches the guest as
`Kobako::Transport::Error`, and the others fail the service call.

| Class | Raised at `yield` when |
|---|---|
| `Kobako::BlockError` | the guest block raised |
| `Kobako::YieldValueError` | an argument cannot cross to the guest, as one past the message cap |
| `Kobako::UnsupportedError` | the guest binary supports no block |
| `Kobako::TrapError` | the guest trapped in the block, by the run's own subclass, as `Kobako::TimeoutError` |
| `Kobako::TrapError` | the block's answer is past the message cap; the run goes on |
| `ThreadError` | the block runs off the calling `Fiber` |
| what another `Thread` raised | it landed while the block ran, which ends the run |

The guest cannot go on after such a raise. The run raises it again when it is
outside `StandardError` and the service lets it go, and `Kobako::TrapError`
otherwise.

### Block Differences

A block's arguments cross as a list, and what it raises arrives as a
`StandardError`. Two things a plain method does therefore differ.

| The service writes | A plain Ruby block | A guest block |
|---|---|---|
| `yield(1, k: 2)` | takes `k:` as a keyword | takes `{ k: 2 }` as its last argument |
| `yield` under a bare `rescue` | `exit` passes it by | `exit` stops there as a `BlockError`, and the script goes on |

Raise a `BlockError` again to let a guest's `exit` end its run.

### Block Fiber

A block runs only on the `Fiber` that called the service. The guest's open call
belongs to that `Fiber`, so kobako narrows what CRuby allows.

```
calling Fiber
  +-- blk.call / yield                 --> guest runs
  +-- Thread.new { blk.call }          --> ThreadError
  +-- Enumerator.new { blk.call }.next --> ThreadError
```

`Enumerator#next` counts as another `Fiber`, because it runs the body on one.
Internal iteration such as `each` or `map` stays on the calling `Fiber`.

## Handles

A host object the wire cannot carry [crosses as an opaque `Kobako::Handle`](../../examples/line-flex-message/). It
is restored to the original object before host code sees it again.

```ruby
class Greeter
  def initialize(name) = @name = name
  def greet = "hi, #{@name}"
end

sandbox.bind("Factory::Make", ->(name) { Greeter.new(name) })

sandbox.eval('Factory::Make.call("Bob").greet').value # => "hi, Bob"
sandbox.eval('Factory::Make.call("Bob")').value       # => #<Greeter @name="Bob">
```

| Where it crosses | Becomes |
|---|---|
| a service's return, or a `#run` argument | a handle |
| a value the guest returns | the original object |
| any other value the wire cannot carry | `Kobako::SandboxError` |

A handle names its object only within the invocation that issued it. A `break`
value from a guest block stays in the guest, so a handle in it stays a handle.

### Per-dispatch Handles

Each dispatch that returns an object allocates a new handle, never deduplicated
by identity. A fluent chain such as an `ActiveRecord::Relation` binds one per hop.

```
guest chain                       host (one invocation)
User.where(active: true) --call--> Relation 1 --> Handle 1
    .order(:created_at)  --call--> Relation 2 --> Handle 2
    .limit(10)           --call--> Relation 3 --> Handle 3
```

| Consequence | Why |
|---|---|
| one object returned twice is two handles | the guest cannot tell they alias |
| every handle stays live to the invocation's end | there is no per-handle release |
| IDs run to 2^31 - 1, reset per invocation | deep chains stay far inside the range |

## Rust SDK

The Rust SDK binds an `Arc<dyn Receiver>`. A `msgpack::ValueReceiver` speaks the
bundled payload shape, and `into_receiver` presents it at that seam.

| Ruby | Rust |
|---|---|
| `bind(path, object)` | `bind(path, object.into_receiver())` |
| `bind(path)` | `bind_fillable(path)` |
| `eval(code) { \|ctx\| ctx.bind(...) }` | `eval_with(code, \|ctx\| ctx.bind(...))` |
| `yield` / `blk.call` | `Yielder::call_values` on the `block` argument |
| a returned object becoming a handle | `Handles::alloc`, answered as `Value::Handle(id)` |
| a private `respond_to_guest?` | `Receiver::responds_to_guest` |

```rust
impl ValueReceiver for Lookup {
    fn call(&self, method: &str, args: &[Value], _kwargs: &[(String, Value)],
            _block: Option<&mut Yielder<'_>>, _handles: &Handles<'_>) -> Result<Value, Fault> {
        match method {
            "call" => Ok(self.get(&args[0])),
            _ => Err(Fault::new(FaultKind::Undefined, method)),
        }
    }
}

sandbox.bind("KV::Lookup", Lookup::new().into_receiver())?;
```
