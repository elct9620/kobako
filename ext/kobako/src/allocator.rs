//! The extension's global allocator, which has Ruby's GC count native memory.
//! What a Ruby object owns there, as a Tmpfs's files, goes only when Ruby
//! collects that object, so Ruby must count it to know when to collect.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};

/// `System`, with what every thread allocates and frees reported to Ruby as a
/// `Thread` of Ruby's next allocates.
///
/// Ruby frees its counters as the process exits, once its `Thread`s ended, and
/// nothing tells another thread when. A guest's thread still ending its run
/// would write to them freed, and so would a `Thread` of Ruby's freeing its
/// thread-locals past its end, so neither reports.
pub(crate) struct TrackingAllocator;

/// What was allocated less what was freed since the last report.
static UNREPORTED_BYTES: AtomicIsize = AtomicIsize::new(0);

fn count(bytes: isize) {
    UNREPORTED_BYTES.fetch_add(bytes, Ordering::Relaxed);
}

/// Report to Ruby where the calling thread is Ruby's. Reporting never
/// collects.
fn report() {
    // SAFETY: `ruby_native_thread_p` asks only whether the calling thread is
    // Ruby's, on any thread.
    if unsafe { rb_sys::ruby_native_thread_p() } != 0 {
        let bytes = UNREPORTED_BYTES.swap(0, Ordering::Relaxed);
        rb_sys::tracking_allocator::TrackingAllocator::adjust_memory_usage(bytes);
    }
}

/// `ptr`, its `bytes` counted and reported unless `System` had no room for
/// them.
fn track(ptr: *mut u8, bytes: isize) -> *mut u8 {
    if !ptr.is_null() {
        count(bytes);
        report();
    }
    ptr
}

// SAFETY: `System` serves every request as it came; counting and reporting
// allocate nothing.
unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps `alloc`'s contract.
        track(unsafe { System.alloc(layout) }, layout.size().cast_signed())
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps `alloc_zeroed`'s contract.
        track(
            unsafe { System.alloc_zeroed(layout) },
            layout.size().cast_signed(),
        )
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller keeps `dealloc`'s contract.
        unsafe { System.dealloc(ptr, layout) };
        count(-(layout.size().cast_signed()));
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller keeps `realloc`'s contract.
        track(
            unsafe { System.realloc(ptr, layout, new_size) },
            new_size.cast_signed() - layout.size().cast_signed(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;

    use magnus::Ruby;
    use rb_sys_test_helpers::ruby_test;

    use super::*;

    /// Far past what the tests beside it allocate meanwhile.
    const LARGE: usize = 256 << 20;
    const MOST_OF_LARGE: isize = (LARGE / 2).cast_signed();

    fn bytes_ruby_counts(ruby: &Ruby) -> isize {
        ruby.eval("GC.stat(:malloc_increase_bytes)").unwrap()
    }

    #[ruby_test]
    fn memory_a_guest_thread_allocates_is_reported_by_a_thread_of_rubys() {
        let ruby = Ruby::get().unwrap();
        let _: bool = ruby.eval("GC.disable").unwrap();
        let before = bytes_ruby_counts(&ruby);

        let (allocation, unreported_bytes) = std::thread::spawn(|| {
            let allocation = black_box(Vec::<u8>::with_capacity(LARGE));
            (allocation, UNREPORTED_BYTES.load(Ordering::Relaxed))
        })
        .join()
        .unwrap();
        assert!(
            unreported_bytes > MOST_OF_LARGE,
            "a thread that is not Ruby's must leave the {LARGE} bytes it allocated unreported, as \
             Ruby may be freeing its counters; it left {unreported_bytes}"
        );

        drop(black_box(Box::new(0_u64)));
        let growth = bytes_ruby_counts(&ruby) - before;
        assert!(
            growth > MOST_OF_LARGE,
            "the next allocation on a Thread of Ruby's must report the {LARGE} bytes another \
             thread allocated; GC.stat(:malloc_increase_bytes) grew by {growth}"
        );
        drop(allocation);
        let _: bool = ruby.eval("GC.enable").unwrap();
    }
}
