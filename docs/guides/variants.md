# Guest Binary Variants

A guest binary is the Ruby your scripts run in. The gem brings the smallest one, without Regexp or JSON.

If your scripts need those, download another and load it instead.

## Choose a Variant

Pick the one that has what your scripts use:

| File | Regexp | JSON |
|---|---|---|
| `kobako.wasm`, in the gem | | |
| `kobako+regexp.wasm` | ASCII | |
| `kobako+regexp-unicode.wasm` | Unicode | |
| `kobako+json.wasm` | | yes |
| `kobako+full.wasm` | ASCII | yes |

All of them have files, sockets, `Net::HTTP`, and `URI`. Those reach nothing until you [mount](mounts.md) or [open](network.md) something.

## Load It

Download the file from the [release](https://github.com/elct9620/kobako/releases) of your gem's version:

```bash
version=$(bundle exec ruby -rkobako -e 'puts Kobako::VERSION')
curl -LO "https://github.com/elct9620/kobako/releases/download/v$version/kobako+full-$version.wasm"
```

Then give each sandbox its path:

```ruby
sandbox = Kobako::Sandbox.new(wasm_path: "kobako+full-#{Kobako::VERSION}.wasm")
sandbox.eval('JSON.parse("[1, 2]").sum').value # => 3
```

Download it again whenever you update the gem. The [vshell example](../../examples/vshell/) runs on a downloaded variant.

## Use Regexp

Common patterns work as in Ruby, with `match`, `gsub`, `scan`, and `$~`. Three things need the Unicode variant, and raise `RegexpError` on an ASCII one:

| Pattern | Without Unicode |
|---|---|
| `/abc/i` | write `/abc/`, and match `text.downcase` |
| `/\bword\b/` | write `/(?a)\bword\b/` |
| `/\p{Han}/`, `/[[:alpha:]]/` | list the characters, as `[a-zA-Z]` |

Positions count bytes: `"héllo" =~ /l/` answers 3, not 2.

## Use JSON

Scripts get `JSON.parse`, `JSON.generate`, and `JSON.pretty_generate`:

```ruby
JSON.parse('{"a": 1}', symbolize_names: true) # => {a: 1}
JSON.generate({ a: [1, nil] })                # => '{"a":[1,null]}'
```

There is no `to_json`, `JSON.dump`, or `JSON.load`. An object of the script's own class needs `as_json`:

```ruby
class Point
  def initialize(x) = @x = x
  def as_json = { "x" => @x }
end
```

## Missing Ruby

Scripts run on mruby with a chosen part of Ruby's library. These are in no variant:

| Missing | Do this |
|---|---|
| `Time`, `rand`, `sleep` | pass the value in, or bind a service |
| `require` | [preload](snippets.md) the code |
| `Struct`, `Set`, `Data` | use a class or a `Hash` |
| `Math`, `Integer("12")` | bind a service, or use `"12".to_i` |
| `each_slice(2)` with no block, `lazy` | pass a block |
| `Thread`, `Fiber` | [run several at once](concurrency.md) |

If a model writes your scripts, put this list in its prompt.

## Errors

A script that uses what its variant lacks fails like this:

| Error | Cause |
|---|---|
| `uninitialized constant Regexp` | a pattern, on a variant without Regexp |
| `uninitialized constant JSON` | `JSON`, on a variant without it |
| `RegexpError` | the pattern needs the Unicode variant, or takes too long to match |
| `JSON::GeneratorError` | a value JSON cannot write, or an object without `as_json` |

These come from the file itself:

| Error | Cause |
|---|---|
| `Kobako::GuestBinaryNotFoundError` | nothing is at `wasm_path` |
| `Kobako::SetupError` | the file is no guest binary, or is for another version |

## Build Your Own

From a clone of kobako, `rake wasm:build:full` builds the same file; `regexp`, `regexp_unicode`, and `json` work too. For other contents, see [Customization](customization.md#replace-the-guest).

## Rust SDK

The crate brings no guest binary, so download one first. Take it from the gem release published with your crate, as the two count versions apart:

```rust
let sandbox = Sandbox::new("kobako+json.wasm", Options::default())?;
```
