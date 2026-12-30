# Extensions

An extension gives scripts a Ruby class of your design. Part of it runs with the script, and the rest calls your host.

Use one when a plain [service](services.md) is awkward to call, or when several apps should share the same class.

## Write an Extension

An extension has a name, the Ruby code scripts see, and an object on the host:

```ruby
SOURCE = <<~RUBY
  class Notes
    extend Kobako::Proxy

    def self.add(text) = append(text.strip)
  end
RUBY

class NoteStore
  def initialize = @notes = []
  def append(text) = (@notes << text).size
  def all = @notes
end

notes = Kobako::Extension.new(
  name: :Notes,
  source: SOURCE,
  backend: Kobako::Extension::Backend.new(path: "Notes", provider: -> { NoteStore.new })
)
sandbox.install(notes)

sandbox.eval('Notes.add("  milk "); Notes.all').value # => ["milk"]
```

`Notes.add` is defined in the source, so it runs with the script. `append` and `all` are not, so `Kobako::Proxy` sends them to the `NoteStore`.

Write `class`, not `module`, and give `path` the same name as the class. Install everything before the first run.

The [dsl example](../../examples/dsl/) builds a whole language for scripts this way.

## Choose the Object's Life

The backend decides how long the host object lives:

| You give | The object |
|---|---|
| `provider: -> { NoteStore.new }` | is new for each run |
| `object: store` | is shared by every run |
| neither | is what `ctx.bind` gives that run |

Take `provider:` when scripts can change the object. With `object:`, what one script writes, the next can read.

The provider is called at the start of every run, even one that never uses it. To share one object between extensions, give them the same provider.

## Check on the Host

A script can skip or rewrite your source, since both run in the same place:

```ruby
Notes.append("   ")                # skips the strip in add
def Notes.add(text) = append(text) # replaces it
```

So use the source for convenience only. Put every check that matters in the host object, as in the [Security Model](security.md#check-every-argument).

## Leave Out the Host

An extension without a backend is a class that runs with the script alone:

```ruby
money = Kobako::Extension.new(name: :Money, source: <<~RUBY)
  class Money
    def initialize(cents) = @cents = cents
    def to_s = format("$%d.%02d", @cents / 100, @cents % 100)
  end
RUBY
```

## Build on Another

Name what your source needs in `depends_on`:

```ruby
lists = Kobako::Extension.new(name: :Lists, depends_on: [:Notes], source: <<~RUBY)
  class Lists
    def self.add(*items) = items.each { |item| Notes.add(item) }
  end
RUBY

sandbox.install(lists, notes)
```

Their order does not matter. A missing one stops the first run.

## Errors

Most mistakes show as you install, or at the first run:

| Error | When |
|---|---|
| `ArgumentError` | the name is no constant, or is taken; or `depends_on` names one not installed |
| `TypeError` | `source` is no `String` |
| `FrozenError` | the sandbox has already run |
| `Kobako::SandboxError` | the source does not compile, or uses `module` for its backend's name |
| your provider's error | it raised; the script did not start |

When the script calls the backend, it sees [a service's errors](services.md#errors).

## Rust SDK

Implement the `Extension` trait, and install it in an `Arc`:

```rust
struct Notes;

impl Extension for Notes {
    fn name(&self) -> &str { "Notes" }
    fn source(&self) -> &str { "class Notes; extend Kobako::Proxy; end" }
    fn backend(&self) -> Option<Backend> {
        Some(Backend {
            path: "Notes".into(),
            lifetime: Lifetime::PerInvocation(Arc::new(|| NoteStore::default().into_receiver())),
        })
    }
}

sandbox.install(Arc::new(Notes))?;
```

`Lifetime::Static` is Ruby's `object:`, and `Lifetime::Fillable` is giving neither.
