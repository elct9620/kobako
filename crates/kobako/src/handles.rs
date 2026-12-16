//! Per-invocation capability-Handle table and its receiver-facing
//! view.
//!
//! Guests never hold host objects — they hold opaque `ext 0x01` Handle
//! ids that resolve against this table. Ids are issued by a
//! monotonically increasing counter starting at 1, and each invocation
//! gets a fresh table, so no Handle survives an invocation boundary.
//! The entries are `Arc<dyn Receiver>`, so a Handle used as a dispatch
//! target answers methods the same way a bound Service does.

use std::fmt;
use std::sync::{Arc, Mutex};

use crate::receiver::{Fault, FaultKind, Receiver};

/// The most Handles one invocation issues, as wasmtime's `ResourceTable`
/// holds at most 1,000,000 of what a host hands its guest: the table is
/// kobako's own, so it stays bounded whatever a Service returns.
const MAX_HANDLES: u32 = 1_000_000;

/// Why `Handles::alloc` bound nothing: the invocation's table already holds
/// every Handle one invocation may issue.
///
/// A table issues Handles in two positions, and each has its own failure
/// shape, so this converts into both: the `Fault` a Receiver answers a
/// dispatch with, and the `Error` a run fails with before the guest starts.
/// `?` therefore reports it whichever position the allocation sits in.
///
/// Non-exhaustive because only a table produces one.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct HandleExhaustedError;

impl fmt::Display for HandleExhaustedError {
    /// The message the Ruby allocator raises.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Out of handle allocations: too many host objects were \
             referenced in a single invocation (limit {MAX_HANDLES})"
        )
    }
}

impl std::error::Error for HandleExhaustedError {}

impl From<HandleExhaustedError> for Fault {
    /// A dispatch whose answer cannot be bound is kobako failing the
    /// service, not the service failing, so it answers on `internal`.
    fn from(err: HandleExhaustedError) -> Self {
        Fault::new(FaultKind::Internal, err.to_string())
    }
}

/// The Sandbox-owned table: live entries plus the per-invocation
/// monotonic counter. Ids are `1..=entries.len()`, so the entry vector
/// doubles as the id map.
#[derive(Default)]
pub(crate) struct HandleTable {
    entries: Vec<Arc<dyn Receiver>>,
}

impl HandleTable {
    /// Bind `object` and return its fresh id, or refuse past `MAX_HANDLES`.
    pub(crate) fn alloc(&mut self, object: Arc<dyn Receiver>) -> Result<u32, HandleExhaustedError> {
        let id = u32::try_from(self.entries.len() + 1)
            .ok()
            .filter(|&id| id <= MAX_HANDLES)
            .ok_or(HandleExhaustedError)?;
        self.entries.push(object);
        Ok(id)
    }

    pub(crate) fn get(&self, id: u32) -> Option<Arc<dyn Receiver>> {
        let index = (id as usize).checked_sub(1)?;
        self.entries.get(index).cloned()
    }
}

/// The receiver-facing view of the invocation's Handle table, handed
/// to every dispatch alongside the call.
///
/// `alloc` is how a receiver hands the guest a stateful host object: the
/// returned id rides the wire as an opaque token, and the guest routes
/// later calls on it back to the object. `resolve` is the inverse for
/// arguments: a Handle id the guest passed resolves to the live object
/// it stands for.
pub struct Handles<'a> {
    table: &'a Mutex<HandleTable>,
}

impl<'a> Handles<'a> {
    pub(crate) fn new(table: &'a Mutex<HandleTable>) -> Self {
        Handles { table }
    }

    /// Bind a host object into the invocation's table and return the id
    /// that stands for it on the wire.
    ///
    /// An id rather than a `Value::Handle`, because each schema spells a
    /// Handle for itself; `Value::Handle(id)` is the bundled codec's spelling.
    pub fn alloc(&self, object: Arc<dyn Receiver>) -> Result<u32, HandleExhaustedError> {
        self.table
            .lock()
            .expect("the Handle table mutex is never poisoned")
            .alloc(object)
    }

    /// Resolve a Handle id to the live host object it stands for; `None`
    /// for an id with no live binding. Upcast the `Arc` to
    /// `Arc<dyn Any + Send + Sync>` and `downcast` to recover the
    /// concrete receiver type.
    pub fn resolve(&self, id: u32) -> Option<Arc<dyn Receiver>> {
        self.table
            .lock()
            .expect("the Handle table mutex is never poisoned")
            .get(id)
    }
}

/// A Handle table standing on its own, so a `Receiver` can be exercised
/// without driving a guest.
///
/// `Receiver::call` takes a `Handles`, and every real one belongs to an
/// invocation: the Sandbox mints a fresh table per run, hands it to the
/// dispatch handler, and leaves it on the returned `Execution` for the
/// caller to resolve against. That is where a Handle's lifetime comes
/// from, and it would leave an implementation written outside this crate
/// with no way to call its own method except through a whole run.
///
/// A detached table answers `alloc` and `resolve` the same way; what it
/// does not have is a guest on the other end, so the ids it issues name
/// nothing beyond it.
#[derive(Default)]
pub struct DetachedHandles(Mutex<HandleTable>);

impl DetachedHandles {
    pub fn new() -> Self {
        DetachedHandles::default()
    }

    /// This table as the `Handles` a `Receiver` takes.
    pub fn as_handles(&self) -> Handles<'_> {
        Handles::new(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receiver::AnswersNothing;

    // @behavior T-009
    #[test]
    fn ids_start_at_one_and_increase_monotonically() {
        let mut table = HandleTable::default();
        assert_eq!(table.alloc(Arc::new(AnswersNothing)), Ok(1));
        assert_eq!(table.alloc(Arc::new(AnswersNothing)), Ok(2));
    }

    // @behavior T-012 T-185
    #[test]
    fn the_millionth_handle_is_issued_and_the_next_is_refused() {
        let mut table = HandleTable::default();
        let object: Arc<dyn Receiver> = Arc::new(AnswersNothing);
        let last = (0..1_000_000).map(|_| table.alloc(object.clone())).last();
        let past = table.alloc(object);
        assert_eq!(
            (last, past.is_err()),
            (Some(Ok(1_000_000)), true),
            "binding 1,000,000 objects in one run must issue the last the handle id \
             1,000,000, and must refuse to bind the next"
        );
    }

    #[test]
    fn exhaustion_answers_a_dispatch_as_kobakos_own_failure() {
        assert_eq!(
            Fault::from(HandleExhaustedError).kind,
            FaultKind::Internal,
            "a dispatch whose answer cannot be bound to a Handle must reach the guest as \
             kobako's internal failure, not as the Service raising"
        );
    }

    // @behavior T-017
    #[test]
    fn get_rejects_the_zero_sentinel_and_unissued_ids() {
        let mut table = HandleTable::default();
        table.alloc(Arc::new(AnswersNothing)).unwrap();
        assert!(table.get(0).is_none());
        assert!(table.get(2).is_none());
    }

    // @behavior T-010
    #[test]
    fn facade_round_trips_an_object_through_alloc_and_resolve() {
        let table = Mutex::new(HandleTable::default());
        let handles = Handles::new(&table);
        let object: Arc<dyn Receiver> = Arc::new(AnswersNothing);
        let token = handles.alloc(object.clone()).unwrap();
        let resolved = handles.resolve(token).expect("the id is live");
        assert!(
            Arc::ptr_eq(&resolved, &object),
            "an id through Handles::resolve must yield the very object alloc bound"
        );
    }

    // @behavior T-175
    #[test]
    fn a_resolved_receiver_downcasts_to_its_concrete_type() {
        let table = Mutex::new(HandleTable::default());
        let handles = Handles::new(&table);
        let token = handles.alloc(Arc::new(AnswersNothing)).unwrap();
        let resolved = handles.resolve(token).expect("the id is live");

        let any: Arc<dyn std::any::Any + Send + Sync> = resolved;

        assert!(
            any.downcast::<AnswersNothing>().is_ok(),
            "a resolved Handle through the Any upcast must recover the concrete receiver type"
        );
    }
}
