//! The host ABI endpoint: everything the kobako ABI asks of a host that no
//! Engine decides, so a Wasm Driver for any Engine implements `GuestInstance`
//! over its own exports, and links the `upcall` and `preamble` imports to
//! `handle` and `hand_preamble`. Each list the ABI carries crosses this seam
//! as bytes; how they reach the guest's memory is the Wasm Driver's.
//!
//! Only this endpoint and its guest counterpart read or write an envelope's
//! bytes.

mod cap;
mod dispatch;
mod instrument;
mod invoke;

use std::fmt::Display;

use kobako_transport::abi::{ABI_VERSION, DOWNCALL_EXPORT, GUEST_INTERFACE};

use crate::error::{SetupError, Trap};
use crate::memcg::MemoryBudget;

pub use cap::{checked_payload_len, ReadError, WriteError};
pub use dispatch::{hand_preamble, handle, Calls, ImportEnd};
pub use invoke::{
    compile_request, compiled_bytecodes, preamble_bytes, read_compile_reply, read_outcome,
    request_of,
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
pub const NOT_KOBAKO_RUNTIME_MESSAGE: &str =
    "the loaded Wasm module is not a Kobako-compatible runtime";

/// Why a downcall from inside a callback answered no list.
pub enum DowncallError<F> {
    /// The request could not be handed to the guest.
    Unsent(WriteError<F>),
    /// The guest trapped in the downcall.
    Trapped(F),
    /// The list the guest answered could not be read.
    Unread(ReadError),
}

/// One guest instance as the endpoint drives it: what a Wasm Driver gives it
/// of an Engine, from the invocation body and from inside a host import alike.
/// A method answering `None` names an export the guest does not have.
pub trait GuestInstance {
    /// What a call into the guest raises, kept as it is so an invocation ends
    /// with its own kind.
    type Fault: Display;

    /// The state of the Calls open on this instance.
    fn calls(&mut self) -> &mut Calls<Self::Fault>;

    /// Call the downcall with `request`, answering the list it returns.
    fn downcall(&mut self, request: &[u8]) -> Option<Result<Vec<u8>, DowncallError<Self::Fault>>>;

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
    //! of no more than its Calls answers an upcall and the Preamble as bytes.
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

    /// An instance with no guest code behind it: it holds its Calls and
    /// serves no downcall.
    #[derive(Default)]
    struct Plain {
        calls: Calls<String>,
    }

    impl GuestInstance for Plain {
        type Fault = String;

        fn calls(&mut self) -> &mut Calls<String> {
            &mut self.calls
        }

        fn downcall(&mut self, _request: &[u8]) -> Option<Result<Vec<u8>, DowncallError<String>>> {
            None
        }

        fn trap_of(&mut self, fault: &String) -> Trap {
            Trap::Other(fault.clone())
        }

        fn memory_budget(&mut self) -> &MemoryBudget {
            unbounded_budget()
        }
    }

    /// Where an answer the endpoint hands over lands, as a Wasm Driver would
    /// hand it to the guest.
    fn kept(
        answer: &mut Option<Vec<u8>>,
    ) -> impl FnOnce(&mut Plain, &[u8]) -> Result<(), WriteError<String>> + '_ {
        |_, bytes| {
            *answer = Some(bytes.to_vec());
            Ok(())
        }
    }

    // A tag the host does not serve needs no handler bound to be answered.
    // @behavior RT-191
    #[test]
    fn an_upcall_answers_through_any_instance() {
        let mut answer = None;
        assert!(
            handle(
                &mut Plain::default(),
                Ok(b"not a call".to_vec()),
                kept(&mut answer)
            )
            .is_ok(),
            "the upcall must answer"
        );
        assert!(
            matches!(
                answer.as_deref().map(CallReply::decode),
                Some(Ok(CallReply::Unsupported(_)))
            ),
            "endpoint::handle through an instance of no more than its Calls must hand back the \
             answer to a request under an unserved tag as bytes"
        );
    }

    // @behavior RT-396
    #[test]
    fn the_preamble_is_the_same_however_often_the_guest_asks() {
        let mut guest = Plain::default();
        let answers: Vec<Vec<u8>> = (0..2)
            .map(|_| {
                let mut answer = None;
                assert!(hand_preamble(&mut guest, b"setup", kept(&mut answer)).is_ok());
                answer.unwrap_or_default()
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
        let mut guest = Plain::default();
        guest.calls.bind(std::sync::Arc::new(AbandonsCalls));
        let mut answer = None;
        assert!(
            matches!(
                hand_preamble(&mut guest, b"setup", kept(&mut answer)),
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
            let mut guest = Plain::default();
            guest.calls.bind(std::sync::Arc::new(AbandonsCalls));
            let (mut preamble, mut reply) = (None, None);
            [
                hand_preamble(&mut guest, b"setup", kept(&mut preamble)).err(),
                handle(&mut guest, Ok(b"not a call".to_vec()), kept(&mut reply)).err(),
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
