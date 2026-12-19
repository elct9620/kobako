# kobako-io

Sandbox IO / File / Kernel capability gem for
[kobako](https://github.com/elct9620/kobako) mruby guests. It carries
`$stdin` / `$stdout` / `$stderr`, the host's preopened directories, and
sockets over wasi-libc, `Net::HTTP` over WASI 0.2, and the `URI` they take.

A `beni::Gem` installing the Ruby IO and File surface.

| What it installs | Detail |
|---|---|
| The IO surface | the `::IO` class, the `STDIN` / `STDOUT` / `STDERR` constants, and the assignable `$stdin` / `$stdout` / `$stderr` globals |
| The waits | `IO.select`, `IO#wait`, `IO#wait_readable` / `IO#wait_writable`, and `IO::WaitReadable` / `IO::WaitWritable` |
| The File surface | `::File < IO` and `File::Stat` over the directories the host preopens, raising `NotImplementedError` where it preopens none |
| The Dir surface | `::Dir`, listing, making, removing, and matching directories beneath those preopens, unimplemented alike without one |
| The working directory | `Dir.pwd` and `Dir.chdir`, starting at `/` in every invocation |
| The socket surface | `::TCPSocket < IPSocket < BasicSocket < IO` and `::UDPSocket` over wasi-libc's sockets, raising `Errno::EACCES` where the host gives no network |
| The address surface | `Socket.tcp`, `Socket.getaddrinfo`, `IPSocket.getaddress`, and `::Addrinfo`, a name answering its virtual address |
| The constants | the `Socket` constants the guest takes, on `Socket` and `Socket::Constants` alike |
| The HTTP surface | a `Net::HTTP` subset over `wasi:http`, its TLS ended on the host |
| The URI surface | CRuby's `URI` for the HTTP, WebSocket, and file schemes, parsing by RFC 3986 |
| The errors | `IOError`, `EOFError`, `SystemCallError`, and the `Errno` classes a file operation raises |
| The Kernel writers | `print` / `puts` / `printf` / `p` / `putc` / `warn`, private, dispatching through those globals at call time |
| The Kernel readers | `gets` / `readline` / `readlines`, reading `$stdin` or the files `ARGV` names, as CRuby's `ARGF` |
| The ending | `exit`, `exit!`, `abort`, and `SystemExit`'s status, as CRuby's |

Pure Rust over [beni](https://crates.io/crates/beni) — the whole
Ruby-level surface is defined through the typed wrapper; no mrblib,
no mrbc / RITE pipeline. The gem is kobako-free: it reaches the host
only through WASI 0.2. Files and sockets go through wasi-libc, and name
lookup and HTTP through its own bindings. Any guest shell exporting
`cabi_realloc` can compose it.

## Usage

```toml
[dependencies]
kobako-io = "0.26.0" # x-release-please-version
```

```rust
mrb.init_gem::<kobako_io::KobakoIo>()?;
```

In a kobako guest shell the call lives in the `MrbGuest::init_gems`
hook — the in-repo `kobako-wasm` shell composing the bundled
`kobako.wasm` is the worked example.

## License

Licensed under [Apache-2.0](https://github.com/elct9620/kobako/blob/main/LICENSE).
