//! A Guest Binary built as a component: the `kobako:abi` imports it links,
//! the downcall or the command's `run` it exports, and the instance the
//! runtime's host ABI endpoint drives through it.
//!
//! wasmtime runs the Canonical ABI for a component, lowering and lifting
//! every `list<u8>` over the component's own memory, so each list reaches
//! this module as bytes. What stays the host's is the 16 MiB message cap,
//! judged on a list's length before it is copied out. wasmtime's own
//! hostcall fuel, which the run's `memory_limit` sets, stops a list past
//! that limit first, as it does every copy out of the guest.
//!
//! A downcall's request goes in, the guest runs, and its answer comes back
//! as one call, so a failure in any of the three is the call's own: a block's
//! downcall that fails ends as `DowncallError::Trapped`, and only an answer
//! past the cap as `DowncallError::Unread`.

use std::sync::Arc;

use wasmtime::component::{Func, Linker, WasmList};
use wasmtime::{AsContextMut, StoreContextMut};
use wasmtime_wasi::I32Exit;

use kobako_runtime::endpoint::{self, Calls, DowncallError, GuestInstance, ImportEnd, TooLarge};
use kobako_runtime::error::{SetupError, Trap};
use kobako_runtime::memcg::MemoryBudget;
use kobako_transport::abi::{HOST_INTERFACE, MAX_MESSAGE_LEN, PREAMBLE, UPCALL};

use crate::cache::load_engine;
use crate::exports::EntryPoint;
use crate::invocation::Invocation;
use crate::preview2;
use crate::trap;

/// The linker a component resolves its imports against: the WASI 0.2
/// functions the Wasm Driver answers, then the `upcall` and `preamble` of
/// `kobako:abi`, and nothing else, so a component importing anything more
/// fails to link.
pub(crate) fn linker() -> Result<Linker<Invocation>, SetupError> {
    let mut linker: Linker<Invocation> = Linker::new(load_engine()?);
    preview2::add_to_component_linker(&mut linker)
        .map_err(|e| SetupError::Dead(format!("failed to set up the WASI runtime: {e}")))?;
    let bridge = |e: wasmtime::Error| {
        SetupError::Dead(format!("failed to set up the host callback bridge: {e}"))
    };
    let mut host = linker.instance(HOST_INTERFACE).map_err(bridge)?;
    host.func_wrap(
        UPCALL,
        |mut store: StoreContextMut<'_, Invocation>,
         (request,): (WasmList<u8>,)|
         -> wasmtime::Result<(Vec<u8>,)> {
            let request = read_list(&request, &store).map_err(|err| err.reason("request"));
            let reply = endpoint::handle(&mut ComponentGuest(store.as_context_mut()), request)
                .map_err(to_import_error)?;
            Ok((reply,))
        },
    )
    .map_err(bridge)?;
    host.func_wrap(
        PREAMBLE,
        |mut store: StoreContextMut<'_, Invocation>, (): ()| -> wasmtime::Result<(Arc<[u8]>,)> {
            let preamble = store.data().preamble();
            endpoint::hand_preamble(&mut ComponentGuest(store.as_context_mut()), &preamble)
                .map_err(to_import_error)?;
            Ok((preamble,))
        },
    )
    .map_err(bridge)?;
    Ok(linker)
}

/// The trap a host import ends the invocation with instead of answering.
pub(crate) fn to_import_error(end: ImportEnd<wasmtime::Error>) -> wasmtime::Error {
    match end {
        ImportEnd::Fault(trap) => trap,
        ImportEnd::Stopped(signal) => trap::error_of(signal),
        ImportEnd::Unwritable(reason) => wasmtime::Error::msg(reason),
    }
}

/// Call `downcall` with `request`. A fault of the call is the outer `Err`;
/// an answer past the cap, refused before it is copied, the inner one.
pub(crate) fn call_downcall(
    downcall: &Func,
    mut store: impl AsContextMut<Data = Invocation>,
    request: &[u8],
) -> wasmtime::Result<Result<Vec<u8>, TooLarge>> {
    let typed = downcall.typed::<(&[u8],), (WasmList<u8>,)>(&store)?;
    let (answer,) = typed.call(&mut store, (request,))?;
    Ok(read_list(&answer, &store))
}

/// Call a command's `run`, answering what ended it: its exit, or its fault.
/// A `run` that returns exits with 0, or with 1 for an `Err`, as wasmtime's
/// command line ends one.
pub(crate) fn call_run(
    run: &Func,
    mut store: impl AsContextMut<Data = Invocation>,
) -> wasmtime::Error {
    let returned = run
        .typed::<(), (Result<(), ()>,)>(&store)
        .and_then(|run| run.call(&mut store, ()));
    match returned {
        Ok((result,)) => I32Exit(i32::from(result.is_err())).into(),
        Err(end) => end,
    }
}

/// The bytes of `list`, or the refusal of one past the 16 MiB cap.
fn read_list(
    list: &WasmList<u8>,
    store: impl wasmtime::AsContext<Data = Invocation>,
) -> Result<Vec<u8>, TooLarge> {
    if list.len() > MAX_MESSAGE_LEN {
        return Err(TooLarge);
    }
    Ok(list.as_le_slice(&store).to_vec())
}

/// One component instance as the runtime's host ABI endpoint drives it, from
/// the invocation body's `Store` and from a host import's store alike.
pub(crate) struct ComponentGuest<'a>(pub(crate) StoreContextMut<'a, Invocation>);

impl GuestInstance for ComponentGuest<'_> {
    type Fault = wasmtime::Error;

    fn calls(&mut self) -> &mut Calls<wasmtime::Error> {
        self.0.data_mut().calls_mut()
    }

    fn downcall(
        &mut self,
        request: &[u8],
    ) -> Option<Result<Vec<u8>, DowncallError<wasmtime::Error>>> {
        let EntryPoint::Downcall(downcall) = self.0.data().entry_point()? else {
            return None;
        };
        let answer = match call_downcall(&downcall, &mut self.0, request) {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(err)) => Err(DowncallError::Unread(err)),
            Err(fault) => Err(DowncallError::Trapped(fault)),
        };
        Some(answer)
    }

    fn trap_of(&mut self, fault: &wasmtime::Error) -> Trap {
        trap::to_trap(fault)
    }

    fn memory_budget(&mut self) -> &MemoryBudget {
        self.0.data().memory_budget()
    }
}
