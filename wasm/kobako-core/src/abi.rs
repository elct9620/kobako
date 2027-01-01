//! Guest ABI machinery: the host imports (`upcall`, `preamble`), the guest
//! memory the host writes into (`realloc`) and gives back once read
//! (`dealloc`), the downcall a guest answers (`handle`, its Reply
//! handed back through `return_reply`), and the one run of the static
//! constructors (`run_ctors_once`).
//!
//! The names the ABI fixes are `kobako_transport::abi`'s. The exports
//! themselves are `crate::export_guest!`'s; this module carries only what
//! they delegate to.

mod downcall;
mod memory;

pub use downcall::handle;
pub use memory::{dealloc, realloc, return_reply, run_ctors_once};

use kobako_transport::envelope::EncodeError;

/// The bytes of a message the guest built. A length in a 32-bit memory
/// always fits the `u32` that prefixes it, so a guest's message always
/// frames.
pub(crate) fn expect_message(message: Result<Vec<u8>, EncodeError>) -> Vec<u8> {
    message.expect("a length in a 32-bit memory fits the u32 that prefixes it")
}

/// Declare the host imports under the host interface's literal name, the
/// only form `wasm_import_module` accepts.
#[cfg(target_arch = "wasm32")]
macro_rules! host_imports {
    ($module:literal) => {
        #[link(wasm_import_module = $module)]
        unsafe extern "C" {
            /// The guest writes a Call at `[ptr, ptr + len)`; the host writes
            /// the Reply into room it took from `cabi_realloc` and names it in
            /// the two u32 at `ret`. Crate-internal: guests dispatch through
            /// `proxy`, never the raw import.
            pub(crate) fn upcall(ptr: u32, len: u32, ret: u32);

            /// The host writes this Invocation's Preamble into room it took
            /// from `cabi_realloc` and names it in the two u32 at `ret`.
            pub(crate) fn preamble(ret: u32);
        }
    };
}

#[cfg(target_arch = "wasm32")]
kobako_transport::abi_name!(host => host_imports);

/// A list the host wrote into this instance and handed over, read where it
/// stands and freed when dropped, as a Canonical ABI callee owns the lists
/// it is passed.
#[cfg(target_arch = "wasm32")]
pub(crate) struct HostList {
    ptr: u32,
    len: u32,
}

#[cfg(target_arch = "wasm32")]
impl core::ops::Deref for HostList {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: `take_list`'s caller promised `[ptr, ptr + len)` is a list
        // the host handed over, which only this value frees.
        unsafe { core::slice::from_raw_parts(self.ptr as *const u8, self.len as usize) }
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for HostList {
    fn drop(&mut self) {
        // SAFETY: the list came from `cabi_realloc` at the alignment of a
        // byte, and nothing borrows it past this value.
        unsafe { dealloc(self.ptr, self.len, 1) };
    }
}

/// The list a host names by `(ptr, len)` in a return area. An empty list
/// names nothing to read.
///
/// # Safety
///
/// The host wrote `area` and promises `[ptr, ptr + len)` is a list it took
/// from `cabi_realloc` and hands over.
#[cfg(target_arch = "wasm32")]
pub(crate) unsafe fn take_list(area: [u32; 2]) -> HostList {
    let [ptr, len] = area;
    HostList { ptr, len }
}
