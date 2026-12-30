# Snippets

A snippet is Ruby code of yours that every run starts with. Scripts can then use the classes and methods it defines.

You load it once, and need not add it to each script.

## Load a Snippet

Keep the code in a file of its own, and load it before the first run:

```ruby
# guest/greeting.rb
module Greeting
  def self.for(name) = "hello, #{name}"
end
```

```ruby
sandbox.preload(code: File.read("guest/greeting.rb"), name: :Greeting)

sandbox.eval('Greeting.for("Bob")').value # => "hello, Bob"
```

The name appears in backtraces, as `(snippet:Greeting):3`. Snippets run in the order you load them, so load what others need first.

Every run starts from a fresh copy. What one run changes in a snippet, the next never sees.

## Call It from Ruby

`run` calls a class or lambda of a snippet with your own values, so there is no script to write:

```ruby
sandbox.preload(name: :Report, code: <<~'RUBY')
  class Report
    def self.call(user, options) = "#{Greeting.for(user)} (#{options[:format]})"
  end
RUBY

sandbox.run(:Report, "Alice", format: "short").value # => "hello, Alice (short)"
```

Quote the heredoc as `<<~'RUBY'`, or your app fills in each `#{}` before the script sees it.

`run` calls the method named `call`. Keywords arrive as one `Hash` at the end, so take them as an ordinary argument. The [serverless example](../../examples/serverless/) runs one snippet for each web request.

## Check at Startup

`preload` does not read the code, so a mistake shows only at the first run. Make that run yourself as your app starts:

```ruby
sandbox.eval("nil") # raises if a snippet does not load
```

It also compiles your snippets, so the first user does not wait for that.

## Load Compiled Code

If you compile snippets with `mrbc`, load the bytes instead:

```ruby
sandbox.preload(binary: File.binread("guest/greeting.mrb"))
```

This hides nothing and saves little, since kobako compiles a source only once. Load only what you [compiled yourself](security.md#load-trusted-bytecode).

## Choose the Right Tool

Three things add to what a script can use:

| You want | Use |
|---|---|
| code that runs with the script | a snippet |
| to reach your Ruby app | a [service](services.md) |
| both behind one class | an [extension](extensions.md) |

A script can redefine what a snippet defines, for its own run. So keep checks that matter in a service.

## Errors

These appear as you load a snippet, or once it runs:

| Error | When |
|---|---|
| `ArgumentError` | the name is no constant, or is taken |
| `FrozenError` | the sandbox has already run |
| `Kobako::SandboxError` | the code does not compile, or raises as it loads |
| `Kobako::BytecodeError` | the compiled code cannot be loaded |
| `Kobako::UndefinedEntrypointError` | `run` names a constant no snippet defines; `available` lists those there are |

## Rust SDK

The Rust SDK has one method for each form, and takes the arguments of `run` as a list:

```rust
sandbox.preload("Adder", "Adder = ->(a, b) { a + b }")?;

let arguments = vec![Value::Int(2).into(), Value::Int(3).into()];
let sum = sandbox
    .run("Adder", RunPayload::from_values(arguments, vec![]))?
    .value()?; // => Value::Int(5)
```

Compiled code goes to `preload_binary`. A failed `run` lists the constants in `Failure::available`.
