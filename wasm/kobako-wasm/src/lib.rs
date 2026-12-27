//! kobako-wasm — Guest Binary crate root.
//!
//! This crate is the source of `kobako.wasm`, the Guest Binary
//! artifact. It is the leaf
//! shell over the published guest stack: `kobako-mruby` supplies the
//! `MrbGuest` harness (provided flows + the built-in `KobakoBridge`
//! gem), `kobako-io` the IO capability gem, and
//! `kobako-core` the ABI contract whose `export_guest!` macro emits
//! the wasm exports here — the exact composition path any
//! third-party guest takes.

mod guest;

/// A script's garbage fills guest memory well before mruby collects by its
/// count of objects, so an allocation that finds no room collects first.
#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOCATOR: beni::EmergencyGcAllocator = beni::EmergencyGcAllocator::new(std::alloc::System);

/// Build-time wizer pre-initialization entry: bakes the canonical boot
/// state into the artifact's memory image.
/// The Guest Binary build runs wizer over the linked module and this function is
/// consumed there — it is never called at Sandbox runtime. wizer names the
/// entry `wizer-initialize` in a component, whose world `wit/bake.wit`
/// declares it. The core export takes the Canonical ABI's `cm32p2||` name,
/// because wizer drops a core export spelled as the component's own and
/// leaves the lift naming nothing.
#[unsafe(export_name = "cm32p2||wizer-initialize")]
pub extern "C" fn wizer_initialize() {
    kobako_core::abi::run_ctors_once();
    <guest::KobakoGuest as kobako_mruby::MrbGuest>::bake_boot();
}
