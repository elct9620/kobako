# Services

A service is an object of yours that a script can call. It is the only way a script reaches your Ruby code.

What to bind safely is in [Security Model](security.md#bind-small-objects).

## Bind an Object

Give the object a constant name. The script then calls its public methods:

```ruby
class User
  attr_reader :name

  def initialize(name:) = @name = name
end

sandbox.bind("Project::User", User.new(name: "alice"))
sandbox.bind("KV::Lookup", ->(key) { redis.get(key) })

sandbox.eval("Project::User.name").value          # => "alice"
sandbox.eval('KV::Lookup.call("user_42")').value  # => what redis holds
```

Bind everything before the first run, as the sandbox takes no new names after it.

One name cannot sit inside another: with `KV::Lookup` bound, `KV` is refused. Names under `Kobako` are kept for kobako.

## Bind per Run

Some objects belong to one run, such as the current request. Bind the name alone, then fill it in the block:

```ruby
sandbox.bind("Req::Current")

sandbox.eval("Req::Current.user_id") { |ctx| ctx.bind("Req::Current", request) }
```

The object is gone when the run ends, so [one sandbox can serve many tenants](../../examples/multi-tenant/). The block can also replace an object you bound earlier, for that run only.

If a run leaves the name unfilled, the script's call raises `Kobako::NoServiceError`.

## Pass Values

These cross as themselves, in both directions: `nil`, `true`, `false`, `Float`, an `Integer` of up to 64 bits, `String`, `Symbol`, and an `Array` or `Hash` of them.

Any other object of yours stays on the host. The script gets a handle, and can [call it or pass it back](../../examples/line-flex-message/):

```ruby
class Greeter
  def initialize(name) = @name = name
  def greet = "hi, #{@name}"
end

sandbox.bind("Factory::Make", ->(name) { Greeter.new(name) })

sandbox.eval('Factory::Make.call("Bob").greet').value # => "hi, Bob"
sandbox.eval('Factory::Make.call("Bob")').value       # => the Greeter itself
```

A handle works only in the run that made it. A script cannot send objects of its own; that raises `TypeError` there.

### Lists of Objects

An `Array` or `Hash` holding such an object becomes one handle as a whole, and the script cannot read it:

```ruby
sandbox.bind("User::All", -> { [User.new(name: "alice")] })
sandbox.eval("User::All.call.first.name") # raises Kobako::NoServiceError
```

Return plain values instead, such as `users.map { |user| { name: user.name } }`.

## Take a Block

A service can call the script's block:

```ruby
sandbox.bind("Seq::Map", ->(items, &block) { items.map(&block) })

sandbox.eval("Seq::Map.call([1, 2, 3]) { |x| x * 2 }").value # => [2, 4, 6]
```

`break`, `next`, and exceptions work as they do in Ruby. Three things differ:

1. Keywords you yield arrive as a `Hash` in the last argument.
2. The block runs only on the `Fiber` that called the service. A new `Thread`, or `Enumerator#next`, raises `ThreadError`.
3. An object a handle would stand for cannot be yielded. Yield plain values.

### Rescue Carefully

An error in the script's block reaches your service as `Kobako::BlockError`. So does the script's `exit`, and a bare `rescue` would swallow it. Raise it again:

```ruby
def each_row
  yield @db.next_row
rescue Kobako::BlockError
  raise # the script's own error, or its exit
rescue => error
  @logger.warn(error.message)
end
```

## Errors

When a call fails, the script sees one of these, and may rescue it:

| The script gets | When |
|---|---|
| `Kobako::ServiceError` | your method raised; the message holds its class and text |
| `Kobako::NoServiceError` | no such public method, or the name was left unfilled |
| `Kobako::ServiceArgumentError` | your method refused the arguments, or raised `ArgumentError` |
| `TypeError` | the script passed an object of its own |

Keep secrets out of your exception messages, as the script can read them. An error the script does not rescue [ends the run](invocations.md#handle-failures).

These are raised to you as you bind:

| You get | When |
|---|---|
| `ArgumentError` | the name is no constant path, is taken, or is kept by kobako |
| `ArgumentError` | `ctx.bind` names something never bound, or runs after its block |
| `FrozenError` | the sandbox has already run |

These are raised to your service as it yields:

| Your service gets | When |
|---|---|
| `Kobako::BlockError` | the script's block raised, or called `exit` |
| `Kobako::YieldValueError` | a value you yield cannot cross |
| `ThreadError` | you yield from another `Thread` or `Fiber` |
| `Kobako::TrapError` | the block reached a limit, such as the timeout |

## Rust SDK

Implement `ValueReceiver`, and match on the method's name:

```rust
use kobako::msgpack::{Value, ValueReceiver};
use kobako::{Fault, FaultKind, Handles, Yielder};

struct Lookup;

impl ValueReceiver for Lookup {
    fn call(&self, method: &str, args: &[Value], _kwargs: &[(String, Value)],
            _block: Option<&mut Yielder<'_>>, _handles: &Handles<'_>) -> Result<Value, Fault> {
        match (method, args) {
            ("call", [key]) => Ok(key.clone()),
            _ => Err(Fault::new(FaultKind::Undefined, method)),
        }
    }
}

sandbox.bind("KV::Lookup", Lookup.into_receiver())?;
```

| Ruby | Rust |
|---|---|
| `bind(path)` | `bind_fillable(path)` |
| `eval(code) { \|ctx\| ctx.bind(...) }` | `eval_with(code, \|ctx\| ctx.bind(...))` |
| `yield` | `Yielder::call_values` |
| returning an object | `Handles::alloc`, then `Value::Handle(id)` |

The [plugin-rs example](../../examples/plugin-rs/) takes a block and returns an object.
