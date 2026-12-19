//! One core module instance as the runtime's host ABI endpoint drives it,
//! from the invocation body's `Store` and from a host import's `Caller`
//! alike.

use kobako_runtime::endpoint::{Calls, DowncallError, GuestInstance};
use kobako_runtime::error::Trap;
use kobako_runtime::memcg::MemoryBudget;
use wasmtime::StoreContextMut;

use crate::canonical::{self, CoreMemory};
use crate::exports::{Exports, ModuleExports};
use crate::invocation::Invocation;
use crate::trap;

pub(crate) struct ModuleGuest<'a>(pub(crate) StoreContextMut<'a, Invocation>);

impl ModuleGuest<'_> {
    /// The handles of the core module instance, if it is one.
    fn exports(&self) -> Option<ModuleExports> {
        match self.0.data().exports()? {
            Exports::Module(exports) => Some(exports),
            Exports::Component(_) => None,
        }
    }
}

impl CoreMemory for ModuleGuest<'_> {
    fn memory(&mut self) -> Option<&mut [u8]> {
        let memory = self.exports()?.memory?;
        Some(memory.data_mut(&mut self.0))
    }

    fn realloc(
        &mut self,
        old_ptr: u32,
        old_len: u32,
        align: u32,
        new_len: u32,
    ) -> Option<wasmtime::Result<u32>> {
        let realloc = self.exports()?.realloc?;
        Some(realloc.call(&mut self.0, (old_ptr, old_len, align, new_len)))
    }
}

impl GuestInstance for ModuleGuest<'_> {
    type Fault = wasmtime::Error;

    fn calls(&mut self) -> &mut Calls<wasmtime::Error> {
        self.0.data_mut().calls_mut()
    }

    /// The request goes into room the guest gives, and the answer comes out
    /// of the return area the downcall names, as the Canonical ABI lowers
    /// and lifts a `list<u8>`.
    fn downcall(
        &mut self,
        request: &[u8],
    ) -> Option<Result<Vec<u8>, DowncallError<wasmtime::Error>>> {
        let downcall = self.exports()?.downcall?;
        let answer = canonical::alloc_and_write(self, request)
            .map_err(DowncallError::Unsent)
            .and_then(|(ptr, len)| {
                downcall
                    .call(&mut self.0, (ptr, len))
                    .map_err(DowncallError::Trapped)
            })
            .and_then(|ret| canonical::lift_list(self, ret).map_err(DowncallError::Unread));
        Some(answer)
    }

    fn trap_of(&mut self, fault: &wasmtime::Error) -> Trap {
        trap::to_trap(fault)
    }

    fn memory_budget(&mut self) -> &MemoryBudget {
        self.0.data().memory_budget()
    }
}
