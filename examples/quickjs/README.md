# QuickJS Guest

The Ruby gem drives any Guest Binary that speaks the kobako ABI, so the guest's language is its own choice. Here `guest/` replaces the whole mruby guest with QuickJS, and the host registers Services, Mounts, and snippets exactly as it would for mruby.

```
app.rb (gem 0.32)                       guest/ (wasm32-wasip1 cdylib)
  bind / mount / preload                  kobako-core    the ABI exports
  eval / run          ── downcall ──>     rquickjs       QuickJS (quickjs-ng)
  Service             <── upcall ───      kobako-codec   MessagePack payloads
```

## Building

The guest is one cargo build, which `rake build` runs. rquickjs fetches a wasi-sdk on its first build to compile QuickJS.

```bash
cd examples/quickjs
rake build   # cargo build for wasm32-wasip1
rake clean   # remove guest/target
```

The artifact lands at `guest/target/wasm32-wasip1/release/kobako_quickjs.wasm`. It is not baked, so QuickJS boots at each invocation's entry.

## Running

`app.rb` pins the released gem through `bundler/inline`, and takes the guest's path when it is elsewhere.

```bash
ruby app.rb                              # the guest built above
ruby app.rb path/to/kobako_quickjs.wasm  # any other build
```

## Guest Layout

Each piece of the guest owns one side of the bridge between JavaScript and the wire.

| Piece | Holds |
|---|---|
| `guest/src/engine.rs` | an invocation: boot from the Preamble, run, answer |
| `guest/src/service.rs` | a Call to a Service, and the host's yield into its block |
| `guest/src/convert.rs` | JavaScript values to and from the wire's |
| `guest/src/host.rs` | `console` and `fs`, over WASI preview1 |
| `guest/src/prelude.js` | proxies, `Kobako` error classes, `console`, `fs` |
| `app.rb` | a shop catalog reached from JavaScript |

## JavaScript Surface

A bound path becomes nested objects, as mini_racer's `attach("math.adder", ...)` does, and values convert the way that bridge converts them.

| Ruby side | JavaScript side |
|---|---|
| `bind("Shop::Catalog", obj)` | `Shop.Catalog.find("apple")` |
| a returned object (a Handle) | a proxy: `product.price()` |
| a Service taking `&blk` | a trailing function: `each((name, price) => ...)` |
| a Service taking keywords | `priced.callKwargs({ over: 40 })` |
| Symbol, Hash key | string |
| Symbol, sent from JavaScript | `Symbol("asc")` |
| Integer, Float | number; an integral number returns as an Integer |
| binary String | `Uint8Array` |
| `run(:Quote, ...)` | a global function, or an object's own `call` |

A trailing function is always the block, because a function cannot cross the wire anywhere else. Keywords ride only through `callKwargs`, as Pyodide calls Python. Its last argument before the block is a plain object of keywords, and a plain object passed any other way stays a Hash.

## Errors

A failed Service call throws a class under `Kobako`, named as the host names it. An uncaught one reaches the host attributed to the Service, and anything else the script throws arrives as `Kobako::SandboxError`.

| Service failure | Thrown in JavaScript |
|---|---|
| raised | `Kobako.ServiceError` |
| refused its arguments | `Kobako.ServiceArgumentError` |
| no such method or Service | `Kobako.NoServiceError` |
| the block threw, unrescued | that same exception |

A Service that rescues a thrown block sees `Kobako::BlockError`, as it would from mruby.

## Files And Output

`fs.readFileSync` and `fs.writeFileSync` follow Node's synchronous calls. They go through Rust's `std::fs`, which WASI preview1 carries to whatever the Sandbox mounts.

```js
fs.readFileSync("/data/sample.json", "utf8"); // text with an encoding, else a Uint8Array
fs.writeFileSync("/data/receipt.txt", "...");  // throws { code: "EROFS", ... } on a read-only Mount
console.log("found", name);                    // Execution#stdout
```

## Not Supported

This guest covers the main Service features first. Each gap below is what a later round can add.

| Missing | Why |
|---|---|
| mruby `preload` and Extensions | snippets run as JavaScript |
| a Handle as a block argument | only a Service's return value becomes a Handle |
| network | QuickJS has no socket; a `fetch` over `wasi:http` is a binding still to write |
| `compile` and baking | each snippet replays as source; QuickJS boots per invocation |
| `break` out of a Service | a JavaScript callback has no block exit |

The engine is quickjs-ng, the QuickJS fork rquickjs bundles, rather than Bellard's QuickJS.
