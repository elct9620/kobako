# Customization

You can replace parts of kobako with your own. This guide shows how to build each one, and what kobako promises to keep unchanged.

First find [your level](assembly-levels.md): it decides which parts are open to you. A [prebuilt variant](variants.md) may already have what you need.

## Pick a Part

Find what you want to change, and what you write for it:

| You want to | You write | Works with |
|---|---|---|
| give scripts a Ruby class | [a gem](#add-a-gem) in your own guest binary | Ruby, Rust |
| switch guest features from the host | [a flag](#add-a-flag) | Ruby, Rust |
| run another language | [a guest](#replace-the-guest) | Ruby, Rust |
| send values in your own format | [a codec](#change-the-codec) | Rust |
| serve files from elsewhere | [a filesystem](mounts.md#write-your-own) | Ruby, Rust |
| check or sign network requests | [an egress entry](network.md) | Ruby, Rust |
| run on another Wasm engine | [a Wasm Driver](#bring-an-engine) | Rust |

## Add a Gem

A gem is a Rust type that defines Ruby classes when mruby starts:

```rust
use beni::{Error, Module, Mrb, ReprValue, TryConvert, Value, method};

struct Greeter;

impl beni::Gem for Greeter {
    fn init(mrb: &Mrb) -> Result<(), Error> {
        let class = mrb.define_class(c"Greeter", mrb.class_object())?;
        class.define_method(mrb, c"hello", method!(hello, 1))
    }
}

fn hello(mrb: &Mrb, _self: Value, name: Value) -> Result<Value, Error> {
    let name = String::try_convert(name, mrb)?;
    Ok(mrb.str_new(format!("hello {name}").as_bytes())?.as_value())
}
```

Your guest binary then lists the gems it wants:

```rust
impl kobako_mruby::MrbGuest for MyGuest {
    type Codec = kobako_mruby::MsgpackCodec;

    fn init_gems(mrb: &Mrb) -> Result<(), Error> {
        mrb.init_gem::<kobako_io::KobakoIo>()?;
        mrb.init_gem::<Greeter>()
    }
}
```

An `Err` you return from a method is raised in the script. For files and sockets, use Rust's `std`, so `IO.select` can wait on them too.

### Call the Host

A gem can call a service. Write the arguments with your codec, then send the call:

```rust
use kobako_mruby::{CallMessage, Target, dispatch};

let call = CallMessage::new(Target::Path("MyService::KV"), "get")?.write(encode_arguments)?;
let reply = dispatch(call, None)?;
```

Pass the block your method received instead of `None`, and the service can yield to it. [`fixed-schema-rs`](../../examples/fixed-schema-rs) has a complete gem, with its error handling.

## Add a Flag

A flag lets the host change how your guest starts. Your guest applies it before any script runs:

```rust
fn apply_flag(mrb: &Mrb, flag: &Flag) -> Result<bool, Error> {
    match flag.name.as_str() {
        "strict_mode" => {
            mrb.define_global_const(c"STRICT", true)?;
            Ok(true)
        }
        _ => Ok(false), // not a flag this guest knows
    }
}
```

```ruby
sandbox.flag(:strict_mode)
sandbox.flag(:compile_cache, "on", advisory: true)
```

A guest that does not know a flag refuses the run with `UnsupportedFlagError`. With `advisory: true` it runs anyway. So never mark a flag advisory if it restricts the script: an older guest would run without the restriction.

## Replace the Guest

A guest binary is a `cdylib` crate for `wasm32-wasip2` that exports kobako's functions:

1. Start from the example in the [`kobako-mruby` README](../../wasm/kobako-mruby/README.md#usage).
2. To change how one operation runs, write that `kobako_core::Guest` method yourself instead of forwarding it.
3. To run another language, implement all of `kobako_core::Guest` and leave out `kobako-mruby`.
4. Build it, then run `kobako-baker input.wasm output.wasm`. This starts mruby once at build time, so each run starts faster.
5. Load it with `Kobako::Sandbox.new(wasm_path: "output.wasm")`.

[`quickjs`](../../examples/quickjs) is a JavaScript guest. A guest not written in Rust follows the [ABI](../wire/abi.md) instead.

## Change the Codec

A codec turns values into bytes. The Ruby gem always uses MessagePack, so your own codec needs a Rust host. Turn the bundled one off, and each payload reaches you as bytes:

```bash
cargo add kobako --no-default-features --features wasmtime
```

```rust
impl Receiver for Echo {
    fn call(
        &self,
        method: &str,
        payload: &[u8], // the arguments, in your format
        _block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<OkMessage, Fault> {
        match method {
            "echo" => Ok(OkMessage::from(payload)),
            _ => Err(Fault::new(FaultKind::Undefined, method)),
        }
    }
}
```

The other places a payload appears:

| Payload | You use |
|---|---|
| arguments of `run` | `RunPayload::from_bytes`, or `from_fn` to include a handle |
| arguments and answer of a yield | `Yielder::call_payload` |
| the run's result | `Execution::payload` |
| a handle's object | `Handles::alloc`, `Handles::resolve`, `Execution::resolve` |

### The Guest Side

The guest implements `kobako_mruby::PayloadCodec` and names it as `MrbGuest::Codec`. Only `encode_value` is required, and the rest report that they are not supported. Watch for these:

1. Keep keyword arguments apart from positional ones. Otherwise `KV.get(key, limit: 9)` loses `limit:` without an error.
2. If you write `encode_call_arguments`, write `decode_reply_value` too. Otherwise the host does the work and the script cannot read the answer.
3. If your format has no way to write a handle, scripts can still call one, but cannot pass it as an argument.

## Bring an Engine

A Wasm Driver implements `kobako_runtime::Runtime`, and the Rust SDK runs on it:

```rust
let sandbox = Sandbox::with_runtime(my_driver, Profile::Hermetic)?;
```

This part is experimental and may change in any release. Your Wasm Driver only translates; `kobako-runtime` still decides what a script may do, so do not answer for it. See [Isolation](../isolation/README.md) before you start.

## Compatibility

What may change depends on how a name is declared:

| The name is | What to expect |
|---|---|
| in a [contract](../spec/contract/), or a type one uses | changes only with a new version of its crate |
| marked `#[non_exhaustive]` | gains members; keep a `_` arm in your `match` |
| an enum without that mark | a new member stops your `match` from compiling, on purpose |
| a trait you implement | a new method has a default, unless safety needs you to write it |
| anything else in `kobako-runtime` | experimental: may change in any release |

`export_guest!` and `HostInet` keep the first promise too. A guest binary also depends on the [ABI version](../wire/abi.md#abi-version), which moves separately from the crates.

## Errors

These come from a part you wrote:

| Error | Cause |
|---|---|
| `SandboxError` | `init_gems` or `apply_flag` returned an `Err`; the message names the flag |
| `UnsupportedFlagError` | the guest does not know a flag you set |
| `Error::invalid_result` | your host codec returns this for a result it cannot read |
| `Error::unknown_handle` | your host codec returns this for a handle the run never issued |
