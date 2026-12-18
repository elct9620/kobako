# Kobako

[![Ask DeepWiki](https://deepwiki.com/badge.svg)](https://deepwiki.com/elct9620/kobako)

Kobako is a Ruby gem that runs untrusted mruby scripts in an in-process Wasm
sandbox: LLM-generated code, user formulas, student submissions, plugins. A
script reaches no host memory, file, network, or credential you did not hand it.
A Rust SDK offers the same sandbox to hosts in other languages.

```
   Host process (trusted)         Wasm guest (untrusted)
┌─────────────────────┐          ┌─────────────────────┐
│ Kobako::Sandbox     │── eval ─▶│ mruby interpreter   │
│ Services            │◀─ call ──│ KV::Lookup.call(k)  │
│ Execution           │◀ result ─│ last expression     │
└─────────────────────┘          └─────────────────────┘
```

## Intended Use

Kobako and a microVM solve different problems.

| | Kobako | microVM |
|---|---|---|
| Runs | mruby scripts in your process | any program in a separate VM |
| Can reach | only the services, files, and endpoints you give it | a full OS: shell, packages, and network |
| Use for | tool calls, formulas, and plugins | agents that install software or use a shell |

Use Kobako when the agent only needs to run a script that calls your
application. Use a microVM when the agent needs a full operating system.
[Performance](#performance) shows how long each script takes.

## Installation

Add the gem to your bundle.

```bash
bundle add kobako
```

The gem ships its guest binary and, on most platforms, a prebuilt native
extension.

| What | Which versions | When you need it |
|---|---|---|
| Ruby | >= 3.3.0 | always |
| Platform | Linux, macOS, or Windows | always; Windows gaps are fixed last |
| Rust / Cargo | current stable | only where no prebuilt gem matches your platform |
| WASI toolchain | vendored by the build | only when building from a source checkout |

The Rust SDK is the [kobako crate].

[kobako crate]: https://github.com/elct9620/kobako/tree/main/crates/kobako

## Quick Start

A model writes a script, and the sandbox runs it. The script reaches the host
only through the services you bind.

```ruby
require "kobako"

sandbox = Kobako::Sandbox.new(timeout: 5.0)
sandbox.bind("Orders::Count", ->(user) { Order.where(user: user).count })

script = <<~'RUBY'
  count = Orders::Count.call("user_42")
  "user_42 has #{count} orders"
RUBY

sandbox.eval(script).value # => "user_42 has 3 orders"
```

## Performance

kobako starts faster and idles smaller than a process per run. The [benchmark]
page has every measurement.

<!-- benchmark-summary:begin -->
| Measure | kobako | Forked child | Spawned Ruby |
|---|---|---|---|
| Next script in a running sandbox | 410 µs | n/a | n/a |
| First script in a new sandbox or process | 460 µs | 1.49 ms | 140 ms |
| Memory while idle | 3.6 KiB | 4.92 MiB | 20.5 MiB |
| Compute script, one per core at once | 9.1 ms | 11.6 ms | n/a |

99% of next scripts take at most 640 µs.
The first sandbox in a new process takes 10 ms. On a new machine it takes 850 ms, because kobako compiles the Guest Binary and caches it on disk.
The mruby VM runs the loop script in 6.0× the time of CRuby with YJIT off.

These values are from Apple M3 Max with ruby 3.4.7 and kobako 0.33.0.
<!-- benchmark-summary:end -->

[benchmark]: https://github.com/elct9620/kobako/tree/main/benchmark

## Features

Each guide gives the full API and its Rust SDK form.

| Feature | What the guest gets |
|---|---|
| [Services] | host objects you bind, by constant name |
| [Mounts] | `File` and `Dir` over memory or a host directory |
| [Network] | only the endpoints you allow; secrets stay on the host |
| [Invocations] | an `Execution` with value, output, and usage |
| [Traces] | spans of a sampled run, for OpenTelemetry |
| [Resource Limits] | caps on time, memory, output, files, connections |
| [Concurrency] | threads share one sandbox, in parallel |
| [Snippets] | code that `preload` replays into every run |
| [Extensions] | native-style constants with a host backend |
| [Guest Binary Variants] | binaries with Regexp or JSON, or your own |

[Services]: https://github.com/elct9620/kobako/blob/main/docs/guides/services.md
[Mounts]: https://github.com/elct9620/kobako/blob/main/docs/guides/mounts.md
[Network]: https://github.com/elct9620/kobako/blob/main/docs/guides/network.md
[Invocations]: https://github.com/elct9620/kobako/blob/main/docs/guides/invocations.md
[Traces]: https://github.com/elct9620/kobako/blob/main/docs/guides/traces.md
[Resource Limits]: https://github.com/elct9620/kobako/blob/main/docs/guides/limits.md
[Concurrency]: https://github.com/elct9620/kobako/blob/main/docs/guides/concurrency.md
[Snippets]: https://github.com/elct9620/kobako/blob/main/docs/guides/snippets.md
[Extensions]: https://github.com/elct9620/kobako/blob/main/docs/guides/extensions.md
[Guest Binary Variants]: https://github.com/elct9620/kobako/blob/main/docs/guides/variants.md

## Examples

Each directory under [examples] is a runnable app. These run code an agent wrote:

| Example | What it shows |
|---|---|
| [codemode] | a [ruby_llm] agent with one `execute(code:)` tool |
| [vshell] | a bash-like `bash` tool over a read-only directory |
| [policy-as-code] | a Cedar policy decides reads, writes, and sends |
| [workload-identity] | each run proves its identity; no credential inside |

The [examples index] groups all 16 by what each one shows.

[examples]: https://github.com/elct9620/kobako/tree/main/examples
[examples index]: https://github.com/elct9620/kobako/blob/main/examples/README.md
[ruby_llm]: https://rubygems.org/gems/ruby_llm
[codemode]: https://github.com/elct9620/kobako/tree/main/examples/codemode
[vshell]: https://github.com/elct9620/kobako/tree/main/examples/vshell
[policy-as-code]: https://github.com/elct9620/kobako/tree/main/examples/policy-as-code
[workload-identity]: https://github.com/elct9620/kobako/tree/main/examples/workload-identity

## Security

kobako isolates the guest, but it reaches whatever you `bind` or `mount`. Bind
an object built for the task, since every public method its class defines is
exposed.

```ruby
class ThemeReader # only #color is reachable
  def color = AppConfig.theme.color
end

sandbox.bind("Cfg::Settings", ThemeReader.new) # not AppConfig itself
```

## Development

The release gate compiles everything and runs every test and lint.

```bash
bin/setup                  # install dependencies
bundle exec rake           # the release gate
bin/console                # IRB with the gem loaded
bundle exec rake install   # install the local checkout
```

The first compile builds mruby and the Guest Binary through the [beni] gem.

[beni]: https://github.com/elct9620/beni

## Contributing

Bug reports and pull requests are welcome at the [repository]. Open an issue
before a non-trivial change, so we can agree on its scope.

[repository]: https://github.com/elct9620/kobako

## License

Kobako is released under the [Apache License 2.0](https://opensource.org/licenses/Apache-2.0).
