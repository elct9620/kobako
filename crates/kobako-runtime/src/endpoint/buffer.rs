//! Guest linear-memory I/O for the ABI's list handoffs, whether the
//! invocation body or an upcall drives one.
//!
//! Every list the ABI carries is named by a return area: two little-endian
//! u32, its place then its length, 4-byte aligned, as the Canonical ABI lays
//! a `list<u8>` out. The shared steps answer an error kind, and each caller
//! carries it, because depth decides what the same problem means: before the
//! export call it is a `Trap`, inside a callback it is a wire failure the
//! guest receives. An oversized payload reads the same at either depth.

use kobako_transport::abi::MAX_MESSAGE_LEN;
use kobako_transport::envelope::EncodeError;

use super::{GuestInstance, INCOMPATIBLE_RUNTIME_MESSAGE, NOT_KOBAKO_RUNTIME_MESSAGE};

// The size-limit messages here and in the endpoint name the cap as 16 MiB, so
// moving the cap fails the build until they are reworded with it.
const _: () = assert!(MAX_MESSAGE_LEN == 16 << 20);

/// For a payload the host would write past the cap, at any write boundary.
const OVERSIZED_PAYLOAD_MESSAGE: &str = "payload exceeds the 16 MiB limit";

/// The bytes of a return area: a u32 place, then a u32 length.
const RETURN_AREA_SIZE: usize = 8;

/// The alignment a return area keeps, its u32's own.
const RETURN_AREA_ALIGN: u32 = 4;

/// Why a host write into guest memory failed.
pub(super) enum WriteError<F> {
    /// The host refuses the write: the bytes are past the payload cap, or
    /// the allocator or the memory is missing or mistyped. Carries why.
    Refused(&'static str),
    Trapped(F),
    OutOfBounds,
}

/// Why a host read of a guest-named buffer failed.
pub(super) enum ReadError {
    TooLarge,
    OutOfBounds,
}

impl ReadError {
    /// Why the host could not read the guest's `what`, whichever depth
    /// carries it.
    pub(super) fn reason(&self, what: &str) -> String {
        match self {
            Self::TooLarge => format!("{what} {OVERSIZED_PAYLOAD_MESSAGE}"),
            Self::OutOfBounds => format!("the Sandbox produced an out-of-bounds {what}"),
        }
    }
}

/// Take room from the guest's `cabi_realloc` and copy `bytes` into it,
/// answering the room's address and length.
pub(super) fn alloc_and_write<G: GuestInstance>(
    guest: &mut G,
    bytes: &[u8],
) -> Result<(u32, u32), WriteError<G::Fault>> {
    let len = checked_payload_len(bytes.len()).map_err(WriteError::Refused)?;
    if guest.memory().is_none() {
        return Err(WriteError::Refused(NOT_KOBAKO_RUNTIME_MESSAGE));
    }
    // Fresh room for a `list<u8>`, which the Canonical ABI aligns to 1.
    let ptr = guest
        .realloc(0, 0, 1, len)
        .ok_or(WriteError::Refused(INCOMPATIBLE_RUNTIME_MESSAGE))?
        .map_err(WriteError::Trapped)?;
    let memory = guest
        .memory()
        .ok_or(WriteError::Refused(NOT_KOBAKO_RUNTIME_MESSAGE))?;
    let range =
        guest_buffer_range(ptr, bytes.len(), memory.len()).map_err(|_| WriteError::OutOfBounds)?;
    memory[range].copy_from_slice(bytes);
    Ok((ptr, len))
}

/// Write `bytes` into the guest and name them in the return area at `ret`.
/// A return area the guest cannot hold is refused before the guest gives
/// room for the answer; memory only grows, so it still holds after.
pub(super) fn lower_list<G: GuestInstance>(
    guest: &mut G,
    bytes: &[u8],
    ret: u32,
) -> Result<(), WriteError<G::Fault>> {
    let mem_size = guest
        .memory()
        .ok_or(WriteError::Refused(NOT_KOBAKO_RUNTIME_MESSAGE))?
        .len();
    let area = return_area_range(ret, mem_size).map_err(|_| WriteError::OutOfBounds)?;
    let (ptr, len) = alloc_and_write(guest, bytes)?;
    let memory = guest
        .memory()
        .ok_or(WriteError::Refused(NOT_KOBAKO_RUNTIME_MESSAGE))?;
    memory[area.start..area.start + 4].copy_from_slice(&ptr.to_le_bytes());
    memory[area.start + 4..area.end].copy_from_slice(&len.to_le_bytes());
    Ok(())
}

/// Copy out the list the return area at `ret` names; a length past the
/// 16 MiB cap is refused before the list is touched.
pub(super) fn lift_list(memory: &[u8], ret: u32) -> Result<Vec<u8>, ReadError> {
    let area = return_area_range(ret, memory.len()).map_err(|_| ReadError::OutOfBounds)?;
    let word =
        |at: usize| u32::from_le_bytes(memory[at..at + 4].try_into().expect("a u32's width"));
    let (ptr, len) = (word(area.start), word(area.start + 4));
    read_buffer(memory, ptr, len)
}

/// Copy out the buffer the guest names; a length past the 16 MiB cap is
/// refused before memory is touched.
pub(super) fn read_buffer(data: &[u8], ptr: u32, len: u32) -> Result<Vec<u8>, ReadError> {
    let len = usize::try_from(len)
        .ok()
        .filter(|&len| len <= MAX_MESSAGE_LEN)
        .ok_or(ReadError::TooLarge)?;
    let range = guest_buffer_range(ptr, len, data.len()).map_err(|_| ReadError::OutOfBounds)?;
    Ok(data[range].to_vec())
}

/// Every host write boundary routes its length through here, and takes it
/// back as the ABI's width, which the cap keeps whole.
pub(super) fn checked_payload_len(len: usize) -> Result<u32, &'static str> {
    u32::try_from(len)
        .ok()
        .filter(|_| len <= MAX_MESSAGE_LEN)
        .ok_or(OVERSIZED_PAYLOAD_MESSAGE)
}

/// A message the host could not encode, read as past the cap: a field
/// outgrew its `u32` prefix, and the ABI names a message's length in a
/// `u32` too, so no cap holds such a message.
pub(super) fn oversized(_: EncodeError) -> &'static str {
    OVERSIZED_PAYLOAD_MESSAGE
}

/// `bytes`, held to the cap before a write boundary is reached, for a
/// caller that answers an oversized message differently from the write.
pub(super) fn within_cap(bytes: Vec<u8>) -> Result<Vec<u8>, &'static str> {
    checked_payload_len(bytes.len())?;
    Ok(bytes)
}

/// The bytes of guest memory a `(ptr, len)` names. A guest address stays
/// the ABI's `u32` until here, where it indexes host memory.
fn guest_buffer_range(
    ptr: u32,
    len: usize,
    mem_size: usize,
) -> Result<core::ops::Range<usize>, &'static str> {
    const PAST_MEMORY: &str = "range exceeds Sandbox memory size";
    let ptr = usize::try_from(ptr).map_err(|_| PAST_MEMORY)?;
    let end = ptr.checked_add(len).ok_or("ptr + len overflow")?;
    if end > mem_size {
        return Err(PAST_MEMORY);
    }
    Ok(ptr..end)
}

/// The bytes of guest memory the return area at `ret` covers, refused off
/// its alignment or reaching past memory.
fn return_area_range(ret: u32, mem_size: usize) -> Result<core::ops::Range<usize>, &'static str> {
    if !ret.is_multiple_of(RETURN_AREA_ALIGN) {
        return Err("the return area is not aligned");
    }
    guest_buffer_range(ret, RETURN_AREA_SIZE, mem_size)
}

#[cfg(test)]
mod tests {
    use super::{checked_payload_len, guest_buffer_range, lift_list, lower_list, MAX_MESSAGE_LEN};
    use crate::endpoint::tests::unbounded_budget;
    use crate::endpoint::{Calls, GuestInstance};
    use crate::error::Trap;
    use crate::memcg::MemoryBudget;

    /// 64 bytes of guest memory whose allocator counts the room it gave.
    #[derive(Default)]
    struct CountsRoom {
        memory: Vec<u8>,
        given: u32,
        calls: Calls<String>,
    }

    impl GuestInstance for CountsRoom {
        type Fault = String;

        fn calls(&mut self) -> &mut Calls<String> {
            &mut self.calls
        }

        fn memory(&mut self) -> Option<&mut [u8]> {
            Some(&mut self.memory)
        }

        fn realloc(&mut self, _: u32, _: u32, _: u32, _: u32) -> Option<Result<u32, String>> {
            self.given += 1;
            Some(Ok(32))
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

    // @behavior WE-059
    #[test]
    fn a_transfer_of_nothing_or_at_the_cap_is_admitted() {
        assert_eq!(
            (
                checked_payload_len(0),
                checked_payload_len(MAX_MESSAGE_LEN).map(usize::try_from)
            ),
            (Ok(0), Ok(Ok(MAX_MESSAGE_LEN))),
            "0 bytes and MAX_MESSAGE_LEN bytes through checked_payload_len must be admitted"
        );
    }

    // @behavior WE-060
    #[test]
    fn a_transfer_past_the_cap_is_refused() {
        assert!(
            checked_payload_len(MAX_MESSAGE_LEN + 1).is_err()
                && checked_payload_len(usize::MAX).is_err(),
            "one byte past MAX_MESSAGE_LEN and usize::MAX through checked_payload_len must be \
             refused"
        );
    }

    // @behavior WE-061
    #[test]
    fn a_guest_buffer_is_read_half_open() {
        assert_eq!(
            guest_buffer_range(10, 5, 100),
            Ok(10..15),
            "5 bytes at 10 in 100 bytes of memory through guest_buffer_range must answer 10..15"
        );
    }

    // @behavior WE-062
    #[test]
    fn a_buffer_of_no_length_is_read_at_any_pointer_inside_memory() {
        assert_eq!(
            (guest_buffer_range(0, 0, 0), guest_buffer_range(42, 0, 100)),
            (Ok(0..0), Ok(42..42)),
            "no bytes at 0 in no memory and at 42 in 100 bytes through guest_buffer_range must \
             answer an empty range there"
        );
    }

    // @behavior WE-063
    #[test]
    fn a_pointer_and_length_that_overflow_are_refused() {
        assert!(
            guest_buffer_range(u32::MAX, usize::MAX, usize::MAX).is_err(),
            "usize::MAX bytes at u32::MAX through guest_buffer_range must be refused"
        );
    }

    // @behavior WE-064
    #[test]
    fn a_buffer_ending_past_memory_is_refused() {
        assert_eq!(
            (guest_buffer_range(10, 100, 50).is_err(), guest_buffer_range(0, 50, 50)),
            (true, Ok(0..50)),
            "100 bytes at 10 in 50 bytes of memory through guest_buffer_range must be refused, and \
             50 bytes at 0 admitted"
        );
    }

    /// 64 bytes of memory holding `answer` at 32, named by a return area at 8.
    fn memory_naming(answer: &[u8]) -> Vec<u8> {
        let mut memory = vec![0; 64];
        memory[8..12].copy_from_slice(&32u32.to_le_bytes());
        let len = u32::try_from(answer.len()).expect("an answer fits the memory");
        memory[12..16].copy_from_slice(&len.to_le_bytes());
        memory[32..32 + answer.len()].copy_from_slice(answer);
        memory
    }

    // @behavior WE-092
    #[test]
    fn a_return_area_names_its_answers_place_then_its_length() {
        let memory = memory_naming(b"answer");

        assert_eq!(
            lift_list(&memory, 8).ok(),
            Some(b"answer".to_vec()),
            "a return area holding 32 then 6, read by the host, must answer the 6 bytes at 32"
        );
    }

    // @behavior WE-093
    #[test]
    fn a_return_area_off_its_alignment_or_past_memory_is_refused() {
        let mut memory = memory_naming(b"answer");
        // At 1, off alignment, the same place and length the area at 8 holds.
        memory.copy_within(8..16, 1);

        assert!(
            [1, 60, u32::MAX - 3]
                .iter()
                .all(|&ret| lift_list(&memory, ret).is_err()),
            "a return area at 1 (unaligned, naming a list inside memory), 60 (past 64 bytes), or \
             u32::MAX - 3, read by the host, must be refused"
        );
    }

    // @behavior WE-093
    #[test]
    fn an_answer_for_a_return_area_the_guest_cannot_hold_is_never_copied() {
        let mut guest = CountsRoom {
            memory: vec![0; 64],
            ..CountsRoom::default()
        };
        let refused = [1, 60, u32::MAX - 3]
            .iter()
            .all(|&ret| lower_list(&mut guest, b"answer", ret).is_err());

        assert_eq!(
            (
                refused,
                guest.given,
                guest.memory.iter().all(|&byte| byte == 0)
            ),
            (true, 0, true),
            "an answer written for a return area at 1 (unaligned), 60 (past 64 bytes), or \
             u32::MAX - 3 must be refused before the guest's allocator gives it room or any byte \
             lands in guest memory"
        );
    }
}
