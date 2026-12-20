//! kobako-wasmtime — the wasmtime implementation of the kobako runtime
//! contract.
//!
//! `Driver` implements `kobako_runtime::runtime::Runtime` over wasmtime:
//! every invocation instantiates a fresh instance from a pre-linked
//! template and discards the whole Store afterwards — the
//! per-invocation instance discipline. Everything engine-bound
//! lives behind the contract surface, so a frontend sees no wasmtime
//! type.
//!
//! Each module holds one responsibility and opens with its own doc.

mod abi;
mod ambient;
mod cache;
mod component;
mod componentize;
mod config;
mod driver;
mod exports;
#[cfg(test)]
mod guest_binary;
mod instance_pre;
mod invocation;
mod limiter;
mod preview2;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod testsuite;
mod trap;
#[cfg(test)]
mod waits;
mod wasi;

pub use config::Config;
pub use driver::Driver;

/// What `run` answers as a run ending its waits at `deadline`, unrecorded, for
/// a test that reads only the answer.
#[cfg(test)]
fn run_task<T>(deadline: Option<std::time::Instant>, run: impl FnOnce() -> T) -> T {
    kobako_runtime::sched::run_task(deadline, None, None, run).0
}
