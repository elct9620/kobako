# kobako-mruby

Assembled mruby implementation of the kobako Guest ABI — the
interpreter half of [kobako](https://github.com/elct9620/kobako), an
in-process Wasm sandbox for running untrusted mruby scripts from
Ruby.

[kobako-core](https://crates.io/crates/kobako-core) turns the Guest
ABI into a compiler-checked contract; this crate implements that
contract over mruby.

| Item | What it provides |
|---|---|
| `MrbGuest` | the harness trait a guest shell implements |
| `dispatch` | a capability gem's path to the host |
| `PayloadCodec` / `MsgpackCodec` | the codec seam and its default |
| Value conversion | mruby ↔ wire, between `beni` values and [kobako-codec](https://crates.io/crates/kobako-codec) |

The provided flows install the built-in gem themselves. It carries the
`Kobako` module, Service / Handle dispatch to the host, and the block
machinery. A capability gem hands `dispatch` the block its method
received, so a gem-defined method takes a block the same way the
built-in proxy does.

## Harness

`MrbGuest` asks a shell for one hook and a codec, and provides the rest.

| Member | Kind | Role |
|---|---|---|
| `Codec` | required type | the payload codec the flows speak |
| `init_gems` | required hook | names the shell-chosen `beni::Gem` set |
| `apply_flag` | provided hook | applies a flag the shell recognises; recognises none by default |
| `eval` / `run` / `main` / `yield_to_block` | provided flows | one invocation each |
| `compile` | provided flow | the source snippets as bytecode, run by nothing |
| `bake_boot` | build-time hook | behind the wizer pre-initialization entry |

Each provided flow acquires the canonical boot state per invocation and
sets up from the Preamble it is handed. It then converts through the codec and
re-enters for a block yield.

## Usage

A guest shell implements `MrbGuest`, forwards `kobako_core::Guest` to
the inherited flows (the orphan rule keeps that impl in the shell),
and emits the wasm exports:

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
kobako-mruby = { version = "0.27.0", features = ["msgpack"] } # x-release-please-version
kobako-core = "0.27.0" # x-release-please-version
```

The shell brings its own `beni`, on the series `kobako-mruby` depends on,
since the hooks take its `Mrb` and `Error` types.

```rust
use beni::{Error, Mrb};
use kobako_core::{CompileReply, OkMessage, Outcome, Preamble, Run, YieldReply};

struct MyGuest;

impl kobako_mruby::MrbGuest for MyGuest {
    // The bundled schema, behind the `msgpack` feature above. A shell
    // speaking its own wire names its own PayloadCodec here instead and
    // leaves the feature off.
    type Codec = kobako_mruby::MsgpackCodec;

    // The harness installs the built-in gem; the hook names only the
    // shell's additional gems — Ok(()) yields a bridge-only guest.
    fn init_gems(_mrb: &Mrb) -> Result<(), Error> {
        Ok(())
    }
}

impl kobako_core::Guest for MyGuest {
    fn eval(preamble: Preamble, source: &[u8]) -> Outcome<OkMessage> {
        <MyGuest as kobako_mruby::MrbGuest>::eval(preamble, source)
    }

    fn run(preamble: Preamble, run: Run<'_>) -> Outcome<OkMessage> {
        <MyGuest as kobako_mruby::MrbGuest>::run(preamble, run)
    }

    fn yield_to_block(frame: u32, args: &[u8]) -> YieldReply<OkMessage> {
        <MyGuest as kobako_mruby::MrbGuest>::yield_to_block(frame, args)
    }

    fn compile(preamble: Preamble) -> CompileReply {
        <MyGuest as kobako_mruby::MrbGuest>::compile(preamble)
    }
}

kobako_core::export_guest!(MyGuest);

// Collects the interpreter and tries again when a Rust allocation finds
// no memory. Without it, a run whose memory is full of garbage ends there.
#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOCATOR: beni::EmergencyGcAllocator =
    beni::EmergencyGcAllocator::new(std::alloc::System);

// Build-time pre-initialization entry: a kobako host expects the
// canonical boot state baked into the artifact, so expose bake_boot
// and run kobako-baker over the linked component. A world exporting
// `wizer-initialize: func()`, handed to the link with
// `--component-type`, lifts this export into the component.
#[unsafe(export_name = "cm32p2||wizer-initialize")]
pub extern "C" fn wizer_initialize() {
    <MyGuest as kobako_mruby::MrbGuest>::bake_boot();
}
```

Any provided flow stays overridable by implementing it in the `Guest`
impl instead of forwarding. Capability gems are separate crates wired
through `init_gems` — the in-repo `kobako-wasm` shell composing this
crate with [kobako-io](https://crates.io/crates/kobako-io) into the
bundled `kobako.wasm` is the worked example. Bake the linked module
with [kobako-baker](https://crates.io/crates/kobako-baker) to produce
the shippable artifact.

## Building

Every build links the `libmruby.a` archive that `beni-sys` discovers.
That archive carries `mruby-bigint`, so every integer the wire carries
has a guest `Integer`. An archive that also carries `mruby-exit` ends
a process with the status its `exit` gives. The [beni](https://github.com/elct9620/beni) gem's rake tasks vendor
the toolchain that builds it.

| Target | Where the archive is discovered |
|---|---|
| wasm32 Guest Binary | `MRUBY_LIB_DIR` + `WASI_SDK_PATH` |
| Host build | the vendor tree `BENI_VENDOR_DIR` names |

## License

Licensed under [Apache-2.0](https://github.com/elct9620/kobako/blob/main/LICENSE).
