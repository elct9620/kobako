//! The Canonical ABI's `list<u8>` laid over a core module's linear memory,
//! whether the invocation body or an upcall moves one: the host takes room
//! from the guest's `cabi_realloc`, and a return area names each list the
//! guest answers.
//!
//! A return area is two little-endian u32, the list's place then its length,
//! 4-byte aligned, as the Canonical ABI lays a `list<u8>` out. Every failure
//! is reported as the endpoint's `WriteError` or `ReadError`, so the endpoint
//! says what it means at the depth it happens.

use kobako_runtime::endpoint::{
    checked_payload_len, ReadError, WriteError, INCOMPATIBLE_RUNTIME_MESSAGE,
    NOT_KOBAKO_RUNTIME_MESSAGE,
};
use kobako_runtime::error::{InvokeError, Trap};
use kobako_transport::abi::MAX_MESSAGE_LEN;

use crate::trap;

/// The bytes of a return area: a u32 place, then a u32 length.
const RETURN_AREA_SIZE: usize = 8;

/// The alignment a return area keeps, its u32's own.
const RETURN_AREA_ALIGN: u32 = 4;

/// A core module's memory and allocator, as a list crosses into it. A method
/// answering `None` names an export the module does not have.
pub(crate) trait CoreMemory {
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
    ) -> Option<wasmtime::Result<u32>>;
}

/// Take room from the guest's `cabi_realloc` and copy `bytes` into it,
/// answering the room's address and length.
pub(crate) fn alloc_and_write(
    guest: &mut impl CoreMemory,
    bytes: &[u8],
) -> Result<(u32, u32), WriteError<wasmtime::Error>> {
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
pub(crate) fn lower_list(
    guest: &mut impl CoreMemory,
    bytes: &[u8],
    ret: u32,
) -> Result<(), WriteError<wasmtime::Error>> {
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
pub(crate) fn lift_list(guest: &mut impl CoreMemory, ret: u32) -> Result<Vec<u8>, ReadError> {
    let memory = guest
        .memory()
        .ok_or(ReadError::Refused(NOT_KOBAKO_RUNTIME_MESSAGE))?;
    let area = return_area_range(ret, memory.len()).map_err(|_| ReadError::OutOfBounds)?;
    let ([ptr, len], []) = memory[area].as_chunks::<4>() else {
        return Err(ReadError::OutOfBounds);
    };
    read_buffer(memory, u32::from_le_bytes(*ptr), u32::from_le_bytes(*len))
}

/// Copy out the buffer the guest names at `(ptr, len)`; a length past the
/// 16 MiB cap is refused before memory is touched.
pub(crate) fn read_list(
    guest: &mut impl CoreMemory,
    ptr: u32,
    len: u32,
) -> Result<Vec<u8>, ReadError> {
    let memory = guest
        .memory()
        .ok_or(ReadError::Refused(NOT_KOBAKO_RUNTIME_MESSAGE))?;
    read_buffer(memory, ptr, len)
}

/// Write the invocation's request into room the guest gives, answering
/// where. A missing allocator, or one that traps for want of room, is a
/// `Trap`.
pub(crate) fn write_request(
    guest: &mut impl CoreMemory,
    request: &[u8],
) -> Result<(u32, u32), InvokeError> {
    let other = |message: String| -> InvokeError { Trap::Other(message).into() };
    alloc_and_write(guest, request).map_err(|err| match err {
        WriteError::Refused(message) => other(message.to_string()),
        WriteError::Trapped(e) => trap::to_trap(&e)
            .in_step("could not allocate input buffer")
            .into(),
        WriteError::OutOfBounds => {
            other("the input buffer lies outside the Sandbox's memory".to_string())
        }
    })
}

/// The answer the downcall named in the return area at `ret`, or the trap of
/// one the host cannot read.
pub(crate) fn read_result(guest: &mut impl CoreMemory, ret: u32) -> Result<Vec<u8>, Trap> {
    lift_list(guest, ret).map_err(|err| Trap::Other(err.reason("result")))
}

fn read_buffer(data: &[u8], ptr: u32, len: u32) -> Result<Vec<u8>, ReadError> {
    let len = usize::try_from(len)
        .ok()
        .filter(|&len| len <= MAX_MESSAGE_LEN)
        .ok_or(ReadError::TooLarge)?;
    let range = guest_buffer_range(ptr, len, data.len()).map_err(|_| ReadError::OutOfBounds)?;
    Ok(data[range].to_vec())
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
    use kobako_runtime::error::{InvokeError, Trap};
    use kobako_runtime::sched::FatalSignal;

    use super::{guest_buffer_range, lift_list, lower_list, write_request, CoreMemory};
    use crate::trap;

    /// Guest memory with an allocator that answers `room`, counting how
    /// often it gave any, or fails with `fault`.
    #[derive(Default)]
    struct Memory {
        memory: Vec<u8>,
        room: u32,
        given: u32,
        fault: Option<fn() -> wasmtime::Error>,
    }

    impl CoreMemory for Memory {
        fn memory(&mut self) -> Option<&mut [u8]> {
            Some(&mut self.memory)
        }

        fn realloc(&mut self, _: u32, _: u32, _: u32, _: u32) -> Option<wasmtime::Result<u32>> {
            if let Some(fault) = self.fault {
                return Some(Err(fault()));
            }
            self.given += 1;
            Some(Ok(self.room))
        }
    }

    #[test]
    fn a_request_lands_at_the_room_the_allocator_gives() {
        let mut guest = Memory {
            memory: vec![0; 64],
            room: 16,
            ..Memory::default()
        };
        let answered = write_request(&mut guest, b"request").ok();
        assert_eq!(
            (answered, &guest.memory[16..23]),
            (Some((16, 7)), &b"request"[..]),
            "a request written into a core module must land at the address its allocator \
             answers"
        );
    }

    #[test]
    fn a_request_past_the_payload_cap_traps_naming_the_cap() {
        let mut guest = Memory {
            memory: vec![0; 64],
            ..Memory::default()
        };
        let trap = match write_request(&mut guest, &vec![0; (16 << 20) + 1]) {
            Err(InvokeError::Trap(trap)) => trap.to_string(),
            _ => String::new(),
        };
        assert_eq!(
            (trap.as_str(), guest.given),
            ("payload exceeds the 16 MiB limit", 0),
            "a request past the 16 MiB cap written into a core module must trap with the cap's \
             own reason before the guest allocates"
        );
    }

    // An interrupt or an abandonment landing as the request is written is the
    // allocator failing with the host's trap.
    // @behavior S-311
    #[test]
    fn a_failed_allocation_keeps_the_hosts_trap_and_names_any_other() {
        let faults: [fn() -> wasmtime::Error; 2] = [
            || trap::error_of(FatalSignal::Interrupt),
            || wasmtime::Error::msg("unreachable"),
        ];
        let written = faults.map(|fault| {
            let mut guest = Memory {
                memory: vec![0; 64],
                fault: Some(fault),
                ..Memory::default()
            };
            match write_request(&mut guest, b"request") {
                Err(InvokeError::Trap(trap)) => trap,
                other => Trap::Other(format!("{other:?}")),
            }
        });
        assert_eq!(
            written.map(|trap| format!("{trap:?}")),
            [
                format!("{:?}", Trap::from(FatalSignal::Interrupt)),
                r#"Other("could not allocate input buffer: unreachable")"#.to_string(),
            ],
            "a request whose buffer the host ended the run while allocating must fail with the \
             host's trap alone, and one whose allocation faulted otherwise must name the step"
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
    fn memory_naming(answer: &[u8]) -> Memory {
        let mut memory = vec![0; 64];
        memory[8..12].copy_from_slice(&32u32.to_le_bytes());
        let len = u32::try_from(answer.len()).expect("an answer fits the memory");
        memory[12..16].copy_from_slice(&len.to_le_bytes());
        memory[32..32 + answer.len()].copy_from_slice(answer);
        Memory {
            memory,
            ..Memory::default()
        }
    }

    // @behavior WE-092
    #[test]
    fn a_return_area_names_its_answers_place_then_its_length() {
        let mut guest = memory_naming(b"answer");

        assert_eq!(
            lift_list(&mut guest, 8).ok(),
            Some(b"answer".to_vec()),
            "a return area holding 32 then 6, read by the host, must answer the 6 bytes at 32"
        );
    }

    // @behavior WE-093
    #[test]
    fn a_return_area_off_its_alignment_or_past_memory_is_refused() {
        let mut guest = memory_naming(b"answer");
        // At 1, off alignment, the same place and length the area at 8 holds.
        guest.memory.copy_within(8..16, 1);

        assert!(
            [1, 60, u32::MAX - 3]
                .iter()
                .all(|&ret| lift_list(&mut guest, ret).is_err()),
            "a return area at 1 (unaligned, naming a list inside memory), 60 (past 64 bytes), or \
             u32::MAX - 3, read by the host, must be refused"
        );
    }

    // @behavior WE-093
    #[test]
    fn an_answer_for_a_return_area_the_guest_cannot_hold_is_never_copied() {
        let mut guest = Memory {
            memory: vec![0; 64],
            room: 32,
            ..Memory::default()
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
