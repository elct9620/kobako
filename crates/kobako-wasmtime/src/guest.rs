//! One wasmtime instance as the runtime's host ABI endpoint drives it, from the
//! invocation body's `Store` and from a host import's `Caller` alike.

use kobako_runtime::endpoint::{Calls, GuestInstance};
use kobako_runtime::error::Trap;
use kobako_runtime::snapshot;
use wasmtime::StoreContextMut;

use crate::invocation::Invocation;
use crate::trap;

pub(crate) struct Guest<'a>(pub(crate) StoreContextMut<'a, Invocation>);

impl GuestInstance for Guest<'_> {
    type Fault = wasmtime::Error;

    fn calls(&mut self) -> &mut Calls<wasmtime::Error> {
        self.0.data_mut().calls_mut()
    }

    fn memory(&mut self) -> Option<&mut [u8]> {
        let memory = self.0.data().exports()?.memory?;
        Some(memory.data_mut(&mut self.0))
    }

    fn realloc(
        &mut self,
        old_ptr: u32,
        old_len: u32,
        align: u32,
        new_len: u32,
    ) -> Option<wasmtime::Result<u32>> {
        let realloc = self.0.data().exports()?.realloc?;
        Some(realloc.call(&mut self.0, (old_ptr, old_len, align, new_len)))
    }

    fn downcall(&mut self, ptr: i32, len: i32) -> Option<wasmtime::Result<u32>> {
        let downcall = self.0.data().exports()?.downcall?;
        Some(downcall.call(&mut self.0, (ptr, len)))
    }

    fn step_trap_of(step: &str, fault: &wasmtime::Error) -> Trap {
        trap::step_trap_of(step, fault)
    }

    fn trap_of(&mut self, fault: &wasmtime::Error) -> Trap {
        snapshot::attributed_trap(trap::to_trap(fault), self.0.data().memory_budget())
    }
}
