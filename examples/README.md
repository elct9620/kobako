# Examples

Each directory here is a runnable app, with a README that tells how to run it.

## Agent Code

These run a script that a model wrote.

| Example | What it shows |
|---|---|
| [codemode](codemode/) | a [ruby_llm](https://rubygems.org/gems/ruby_llm) agent with one `execute(code:)` tool |
| [vshell](vshell/) | a bash-like `bash` tool over a read-only directory |
| [policy-as-code](policy-as-code/) | a Cedar policy decides reads, writes, and sends |
| [workload-identity](workload-identity/) | each run proves its identity; no credential inside |
| [actor-mesh-negotiation](actor-mesh-negotiation/) | untrusted actors meet only through the host |

## User Scripts

These run scripts that users of a Ruby app wrote.

| Example | What it shows |
|---|---|
| [serverless](serverless/) | a Rack app runs one script per route |
| [multi-tenant](multi-tenant/) | one shared sandbox serves several tenants |
| [dsl](dsl/) | the guest writes a builder DSL the host implements |
| [line-flex-message](line-flex-message/) | the guest drives [line-message-builder](https://github.com/elct9620/line-message-builder) |
| [vfs](vfs/) | the guest edits a host directory; no change is kept |

## Sandbox Operations

These run many sandboxes and watch them.

| Example | What it shows |
|---|---|
| [async-io](async-io/) | a Fiber scheduler overlaps I/O on one thread |
| [opentelemetry](opentelemetry/) | each run exports spans to an OTLP collector |

## Other Hosts

These swap the host or the guest language.

| Example | What it shows |
|---|---|
| [plugin-rs](plugin-rs/) | a Rust host runs plugins through the `kobako` crate |
| [wire-rs](wire-rs/) | a Rust host built from the wire crates alone |
| [fixed-schema-rs](fixed-schema-rs/) | a guest and host exchange protobuf messages |
| [quickjs](quickjs/) | a QuickJS guest; the host code stays the same |
