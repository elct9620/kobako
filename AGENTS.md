# AGENTS.md

Guidance for coding agents in this repository. It holds only the decisions the source cannot show.

## Intent

kobako is a Ruby gem that runs untrusted mruby scripts in an in-process Wasm sandbox. Why it exists and for whom is in `docs/intent.md`.

## How We Work

Every change follows these rules. An earlier row wins on conflict.

| Topic | Rule |
|---|---|
| Spec | sumi under `docs/spec/` holds behavior; extend it first when silent |
| Spec | Each scenario owes a test tagged `@behavior`; prose cites no scenario id |
| Spec | A contract registers only what is promised outside kobako: a seam, the types it carries, and what an SDK user calls |
| Spec | A contract's `Includes` lists declaring files only, never append-only ones |
| Code | Build what the spec asks; no flags, shims, or defensive layers |
| Code | Judge a behavior in the Baselines order: security, the WASI contract, then the layer's reference |
| Code | `vfs` aligns behavior and logic to Linux VFS; `filesystem` follows the spec |
| Code | Fix a gap in its own layer; wrapper changes go to `beni` upstream |
| Tooling | `bundle exec rake` is the gate |
| Tooling | `rake hooks:install` once per clone, so a push first runs the Rust tests only Linux builds, soaks the tests it changed, and runs the extra suites it affects |
| Tooling | Push a change a Linux-only Ruby test witnesses after it passes in a container |
| Tooling | Fit the code to a lint; widen only for an RBS conflict or generated bindings |
| Tooling | Reach for a stdlib RBS `library` first |
| Docs | State what and why, never mechanism; source and crate READMEs cite nothing in `docs/` |
| Docs | Project-wide in `architecture.md`; one module's detail in its doc comment; cross-crate in `docs/<context>/` |
| Docs | A concern spanning Contexts, as locking does, in `docs/<concern>/` |
| Docs | Ruby: RDoc prose, no YARD tags; Rust: backticks, no intra-doc links |
| Docs | A concept in lower case, a type in code, as `convention.md` § Casing sets; prose lacking it gains it when next touched |
| Tests | Drive the real `data/kobako.wasm`; build no fixture wasm crate |
| Tests | A scenario test's message states the promise in public terms — input, public API, behaviour — never an internal name; one lacking it gains it when next touched |
| Tests | A helper's failure states what decides the next step |
| Tests | A test slow only for its extreme input takes a smaller one that still goes red; what cannot goes to `test/stress/` |
| Tests | A verdict rests on structure, as `docs/process/testing.md` sets; a new test proves its green as well as its red |

These commands are missing from `rake -T`.

| Task | Command |
|---|---|
| One test file | `bundle exec ruby -Ilib -Itest <file>`, plus `-n /pattern/` for one test |
| A new test's green, under load | `rake "test:soak[<files>]"`, and `test:soak:linux` for a Linux container |
| Check against the spec | `sumi verify` |
| Where a scenario is declared and claimed | `sumi inspect <id>`, or `<path:line>` for the reverse |
| What each feature's tests witness | `sumi stats` |
| One module's statistics | `rake stats:<module>` |

Some changes move together.

| When this changes | Also update |
|---|---|
| A behavior or an interface | The scenario or contract first; `sumi verify` reports no difference |
| A file that declares a public interface | The contract's `Includes` |
| A crate, a layer, or a project-wide rule | `docs/architecture.md` |
| A design spanning crates within one Context | `docs/<context>/` |
| A lock, a wait, or what a call holds as it calls out | `docs/locking/` and its models; `rake locking:check` passes |
| A dependency | Every workspace's lock file, in the same commit |
| A release | `examples/` pins move to it; read `docs/process/releasing.md` before `Release-As` or `!` |

## Index

Start here to grasp the whole before reading code.

| Path | What you learn here |
|---|---|
| `docs/intent.md` | Why kobako exists, and for whom |
| `docs/architecture.md` | The global map: parts, seams, Contexts, invariants, baselines |
| `docs/spec/` | Behavior, contracts, and the glossary; the source of truth |
| `docs/wire/`, `docs/isolation/`, `docs/filesystem/`, `docs/network/` | One Context's design across crates |
| `docs/locking/` | Every lock's order, the edges between lock groups, and the models that check them |
| `docs/resources/` | How invocations share one process: the tiers, their promises, and the models |
| `docs/observability/` | What a sampled run records, its spans, and how its ending reaches subscribers |
| `docs/process/convention.md` | How a behavior, a contract, and a name are judged while code is written |
| `docs/process/testing.md` | What a test's verdict may rest on, and what a wait or a skip owes |
| `docs/guides/` | What a Host App or an implementer relies on |
| `lib/kobako/sandbox.rb` | Where a run starts and settles into an `Execution` |
| `crates/kobako-runtime/src/` | Every Linux answer a guest sees: the VFS, the Policy, the Filesystems, the network |
| `crates/kobako-wasmtime/src/preview2.rs` | How the Wasm Driver answers WASI 0.2 onto `kobako-runtime` |
| `wasm/kobako-core/src/guest.rs` | The ABI surface the Guest Binary exports and imports |
