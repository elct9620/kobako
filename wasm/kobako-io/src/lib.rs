//! kobako-io — the sandbox IO capability gem for kobako mruby guests.
//!
//! Installs the `::IO` class, the `STDIN` / `STDOUT` / `STDERR` constants,
//! the assignable `$stdin` / `$stdout` / `$stderr` globals, `::File < IO`
//! and `::Dir` over the directories the host preopens, the errors a file
//! operation raises, the private Kernel writers (`print` / `puts` /
//! `printf` / `p` / `putc` / `warn`) and readers (`gets` / `readline` /
//! `readlines`, over `$stdin` or the files `ARGV` names) that reach those
//! globals at call time, `exit`, `exit!`, `abort`, and `SystemExit` as
//! CRuby's, the sockets and `IO.select` over the network the host gives,
//! `Net::HTTP` over its outbound seam, and the `URI` it takes.
//!
//! Pure Rust over `beni`: the entire Ruby-level surface is defined
//! through the typed wrapper — no mrblib, no mrbc / RITE pipeline.
//! The gem is kobako-free; it reaches the host only through WASI 0.2, files
//! through wasi-libc and the sockets through its own bindings, so any guest
//! shell exporting `cabi_realloc` can compose it.

mod convert;
mod descriptors;
mod dir;
mod errno;
mod exit;
mod file;
mod gc;
mod http;
mod io;
mod kernel_ext;
mod lines;
mod select;
mod socket;
mod stream;
mod uri;
mod values;
mod wasi;

use beni::{Error, Gem, Mrb};

/// The sandbox IO surface as an installable `beni::Gem`.
///
/// Initialization order inside `init` matters: the Kernel delegators
/// dispatch through the `$stdout` / `$stderr` globals, so the IO
/// surface is wired before the delegators register.
pub struct KobakoIo;

impl Gem for KobakoIo {
    fn init(mrb: &Mrb) -> Result<(), Error> {
        errno::init(mrb)?;
        let io = io::init(mrb)?;
        stream::init(mrb, io)?;
        file::init(mrb, io)?;
        dir::init(mrb)?;
        socket::init(mrb, io)?;
        select::init(mrb, io)?;
        http::init(mrb)?;
        uri::init(mrb)?;
        kernel_ext::init(mrb)?;
        exit::init(mrb)?;
        gc::init();
        Ok(())
    }
}
