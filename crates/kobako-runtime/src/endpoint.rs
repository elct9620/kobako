//! The host ABI endpoint: everything the kobako ABI asks of a host that no
//! Engine decides, so a Wasm Driver for any Engine implements `GuestInstance`
//! over its own memory and exports, and links the `upcall` and `preamble`
//! imports to `handle` and `hand_preamble`.
//!
//! Only this endpoint and its guest counterpart read or write an envelope's
//! bytes.

mod buffer;
mod dispatch;
mod instrument;
mod invoke;

use std::fmt::Display;

use kobako_transport::abi::{ABI_VERSION, DOWNCALL_EXPORT, GUEST_INTERFACE};

use crate::error::{SetupError, Trap};
use crate::memcg::MemoryBudget;

pub use dispatch::{hand_preamble, handle, Calls, ImportEnd};
pub use invoke::{
    compile_request, compiled_bytecodes, preamble_bytes, read_compile_reply, read_outcome,
    request_of, write_request,
};

/// For a required guest export that is absent or mistyped, wherever it is
/// looked up. Names neither the export nor a frontend's artifact path;
/// what a caller can do is rebuild the runtime.
pub const INCOMPATIBLE_RUNTIME_MESSAGE: &str =
    "the Sandbox runtime is incompatible; rebuild it against the kobako version in use";

/// Accept a Guest Binary only when, among the names of its `exports`, its
/// downcall stands under the host's ABI version. Only rebuilding the artifact
/// fixes either refusal, so both are `Dead` and say so.
pub fn verify_abi_version<'a>(
    exports: impl IntoIterator<Item = &'a str>,
) -> Result<(), SetupError> {
    let interface = GUEST_INTERFACE
        .strip_suffix(ABI_VERSION)
        .expect("the guest interface carries the ABI version");
    let downcall = DOWNCALL_EXPORT
        .strip_prefix(GUEST_INTERFACE)
        .expect("the downcall export stands under the guest interface");
    let version = exports.into_iter().find_map(|name| {
        name.strip_prefix(interface)
            .and_then(|rest| rest.strip_suffix(downcall))
    });
    match version {
        None => Err(SetupError::Dead(format!(
            "the Guest Binary exports no {DOWNCALL_EXPORT}; \
             rebuild it against ABI version {ABI_VERSION}"
        ))),
        Some(version) if version != ABI_VERSION => Err(SetupError::Dead(format!(
            "the Guest Binary reports ABI version {version}, but this host \
             implements ABI version {ABI_VERSION}; rebuild the Guest Binary \
             against the host's version"
        ))),
        Some(_) => Ok(()),
    }
}

/// For the "the loaded Wasm module is not a Kobako-shaped runtime at all"
/// failure mode, such as an instance with no `memory` export.
const NOT_KOBAKO_RUNTIME_MESSAGE: &str =
    "the loaded Wasm module is not a Kobako-compatible runtime";

/// One guest instance as the endpoint drives it: what a Wasm Driver gives it
/// of an Engine, from the invocation body and from inside a host import alike.
/// A method answering `None` names an export the module does not have.
pub trait GuestInstance {
    /// What a call into the guest raises, kept as it is so an invocation ends
    /// with its own kind.
    type Fault: Display;

    /// The state of the Calls open on this instance.
    fn calls(&mut self) -> &mut Calls<Self::Fault>;

    /// The guest's linear memory.
    fn memory(&mut self) -> Option<&mut [u8]>;

    /// Call the guest's `cabi_realloc` with `old_ptr`, `old_len`, `align`,
    /// and `new_len`, as the Canonical ABI calls it, answering the room's
    /// address. A guest with no room left traps.
    fn realloc(
        &mut self,
        old_ptr: u32,
        old_len: u32,
        align: u32,
        new_len: u32,
    ) -> Option<Result<u32, Self::Fault>>;

    /// Call the downcall with a request at `ptr`, answering the return area
    /// that names its answer.
    fn downcall(&mut self, ptr: u32, len: u32) -> Option<Result<u32, Self::Fault>>;

    /// The kind of trap `fault` ends the invocation with, before the memory
    /// budget attributes it.
    fn trap_of(&mut self, fault: &Self::Fault) -> Trap;

    /// The budget the guest's growth is charged to, which keeps the growth it
    /// refused.
    fn memory_budget(&mut self) -> &MemoryBudget;
}

#[cfg(test)]
mod tests {
    //! Witness that the endpoint needs nothing of an Engine: an instance made
    //! of a plain buffer drives a whole request and upcall through it.
    use std::sync::{Arc, LazyLock};

    use kobako_transport::envelope::CallReply;

    use super::*;
    use crate::sched::FatalSignal;

    /// A budget that bounds nothing and never refuses, for an instance whose
    /// guest grows no memory.
    pub(super) fn unbounded_budget() -> &'static MemoryBudget {
        static BUDGET: LazyLock<Arc<MemoryBudget>> = LazyLock::new(|| MemoryBudget::new(None));
        &BUDGET
    }

    /// An instance holding a buffer and a bump allocator.
    struct BumpAllocates {
        memory: Vec<u8>,
        next: u32,
        calls: Calls<String>,
    }

    impl GuestInstance for BumpAllocates {
        type Fault = String;

        fn calls(&mut self) -> &mut Calls<String> {
            &mut self.calls
        }

        fn memory(&mut self) -> Option<&mut [u8]> {
            Some(&mut self.memory)
        }

        fn realloc(&mut self, _: u32, _: u32, _: u32, len: u32) -> Option<Result<u32, String>> {
            let ptr = self.next;
            self.next += len;
            Some(Ok(ptr))
        }

        fn downcall(&mut self, _ptr: u32, _len: u32) -> Option<Result<u32, String>> {
            None
        }

        fn trap_of(&mut self, fault: &String) -> Trap {
            Trap::Other(fault.clone())
        }

        fn memory_budget(&mut self) -> &MemoryBudget {
            unbounded_budget()
        }
    }

    fn instance() -> BumpAllocates {
        BumpAllocates {
            memory: vec![0; 1024],
            next: 16,
            calls: Calls::default(),
        }
    }

    /// The list the return area at `ret` names in `guest`.
    fn named_by(guest: &BumpAllocates, ret: usize) -> &[u8] {
        let word = |at: usize| u32::from_le_bytes(guest.memory[at..at + 4].try_into().unwrap());
        let (ptr, len) = (word(ret) as usize, word(ret + 4) as usize);
        &guest.memory[ptr..ptr + len]
    }

    // @behavior RT-191
    #[test]
    fn a_request_lands_in_guest_memory_through_any_instance() {
        let mut guest = instance();
        let answered = write_request(&mut guest, b"request").ok();
        assert_eq!(
            (answered, &guest.memory[16..23]),
            (Some((16, 7)), &b"request"[..]),
            "endpoint::write_request through an instance of a plain buffer must write the \
             request at the address its allocator answers"
        );
    }

    #[test]
    fn a_request_past_the_payload_cap_traps_naming_the_cap() {
        let mut guest = instance();
        let trap = match write_request(&mut guest, &vec![0; (16 << 20) + 1]) {
            Err(crate::InvokeError::Trap(trap)) => trap.to_string(),
            _ => String::new(),
        };
        assert_eq!(
            trap, "payload exceeds the 16 MiB limit",
            "endpoint::write_request of a request past the 16 MiB cap must trap with the cap's \
             own reason before the guest allocates"
        );
    }

    /// An instance whose allocator fails with `fault`, which the host ended
    /// the run with when it names the host.
    struct FailsToAllocate {
        fault: &'static str,
        memory: Vec<u8>,
        calls: Calls<String>,
    }

    impl GuestInstance for FailsToAllocate {
        type Fault = String;

        fn calls(&mut self) -> &mut Calls<String> {
            &mut self.calls
        }

        fn memory(&mut self) -> Option<&mut [u8]> {
            Some(&mut self.memory)
        }

        fn realloc(&mut self, _: u32, _: u32, _: u32, _: u32) -> Option<Result<u32, String>> {
            Some(Err(self.fault.to_string()))
        }

        fn downcall(&mut self, _ptr: u32, _len: u32) -> Option<Result<u32, String>> {
            None
        }

        fn trap_of(&mut self, fault: &String) -> Trap {
            match fault.strip_prefix("host: ") {
                Some(reason) => Trap::Host(reason.to_string()),
                None => Trap::Other(fault.clone()),
            }
        }

        fn memory_budget(&mut self) -> &MemoryBudget {
            unbounded_budget()
        }
    }

    // An interrupt or an abandonment landing as the request is written is the
    // allocator failing with the host's trap.
    // @behavior S-311
    #[test]
    fn a_failed_allocation_keeps_the_hosts_trap_and_names_any_other() {
        let written = ["host: interrupted", "unreachable"].map(|fault| {
            let mut guest = FailsToAllocate {
                fault,
                memory: vec![0; 64],
                calls: Calls::default(),
            };
            match write_request(&mut guest, b"request") {
                Err(crate::error::InvokeError::Trap(trap)) => format!("{trap:?}"),
                other => format!("{other:?}"),
            }
        });
        assert_eq!(
            written,
            [
                r#"Host("interrupted")"#.to_string(),
                r#"Other("could not allocate input buffer: unreachable")"#.to_string(),
            ],
            "a request whose buffer the host ended the run while allocating must fail with the \
             host's trap alone, and one whose allocation faulted otherwise must name the step"
        );
    }

    // A tag the host does not serve needs no handler bound to be answered.
    // @behavior RT-191
    #[test]
    fn an_upcall_answers_through_any_instance() {
        let mut guest = instance();
        let request = b"not a call";
        guest.memory[512..512 + request.len()].copy_from_slice(request);
        assert!(
            handle(
                &mut guest,
                512,
                u32::try_from(request.len()).expect("a request length"),
                8
            )
            .is_ok(),
            "the upcall must answer"
        );
        let reply = CallReply::decode(named_by(&guest, 8));
        assert!(
            matches!(reply, Ok(CallReply::Unsupported(_))),
            "endpoint::handle through an instance of a plain buffer must write the answer to a \
             request under an unserved tag back into guest memory"
        );
    }

    // @behavior RT-396
    #[test]
    fn the_preamble_is_the_same_however_often_the_guest_asks() {
        let mut guest = instance();
        let answers: Vec<Vec<u8>> = (0..2)
            .map(|_| {
                assert!(hand_preamble(&mut guest, b"setup", 8).is_ok());
                named_by(&guest, 8).to_vec()
            })
            .collect();
        assert_eq!(
            answers,
            [b"setup".to_vec(), b"setup".to_vec()],
            "endpoint::hand_preamble asked twice within one Invocation must name the same \
             Preamble bytes each time"
        );
    }

    /// A host that gave the invocation up and answers no Call.
    struct AbandonsCalls;

    impl crate::dispatch::DispatchHandler for AbandonsCalls {
        fn dispatch(
            &self,
            _call: kobako_transport::envelope::Call<'_>,
            _yielder: &mut dyn crate::yielder::Yielder,
        ) -> Result<crate::dispatch::Answer, Option<crate::dispatch::Exception>> {
            Err(None)
        }

        fn abandoned(&self) -> bool {
            true
        }
    }

    // @behavior RT-398
    #[test]
    fn the_preamble_asked_for_after_the_host_gave_up_ends_the_invocation() {
        let mut guest = instance();
        guest.calls.bind(std::sync::Arc::new(AbandonsCalls));
        assert!(
            matches!(
                hand_preamble(&mut guest, b"setup", 8),
                Err(ImportEnd::Stopped(FatalSignal::Interrupt))
            ),
            "endpoint::hand_preamble for an invocation its host gave up must end the invocation \
             rather than answer"
        );
    }

    // @behavior RT-439
    #[test]
    fn a_run_its_host_gave_up_past_its_deadline_ends_as_timed_out_at_each_import() {
        let past = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        let ends = crate::sched::testing::run_task(past, || {
            let mut guest = instance();
            guest.calls.bind(std::sync::Arc::new(AbandonsCalls));
            let request = b"not a call";
            guest.memory[512..512 + request.len()].copy_from_slice(request);
            [
                hand_preamble(&mut guest, b"setup", 8).err(),
                handle(
                    &mut guest,
                    512,
                    u32::try_from(request.len()).expect("a request length"),
                    8,
                )
                .err(),
            ]
        });
        assert!(
            ends.iter()
                .all(|end| matches!(end, Some(ImportEnd::Stopped(FatalSignal::Deadline)))),
            "the preamble and the upcall returning to a run its host gave up after its deadline \
             passed must end it as timed out, as a tick does"
        );
    }

    // @behavior RT-006
    #[test]
    fn a_guest_exporting_no_versioned_downcall_is_refused() {
        assert!(
            matches!(
                verify_abi_version(["__kobako_downcall", "memory"]),
                Err(SetupError::Dead(message)) if message.contains("exports no kobako:abi/guest@")
            ),
            "a Guest Binary whose exports hold no kobako:abi/guest downcall must be refused, \
             saying none is exported"
        );
    }

    // @behavior RT-007
    #[test]
    fn a_guest_exporting_another_version_is_refused() {
        assert!(
            matches!(
                verify_abi_version(["kobako:abi/guest@0.5.0#downcall"]),
                Err(SetupError::Dead(message)) if message.contains("reports ABI version 0.5.0")
            ),
            "a Guest Binary exporting its downcall under 0.5.0 must be refused, naming the \
             version it reports"
        );
        assert!(
            verify_abi_version([DOWNCALL_EXPORT]).is_ok(),
            "a Guest Binary exporting its downcall under the host's version must be accepted"
        );
    }
}
