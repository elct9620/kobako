//! What a Tmpfs answers where the host has no memory left. The allocator fails on
//! demand, as Linux's `failslab` makes one do, so this stands in a binary of its own.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr;
use std::sync::Arc;

use kobako_runtime::Errno;
use kobako_runtime::cred::Cred;
use kobako_runtime::filesystem::{Filesystem, Tmpfs};
use kobako_runtime::grant::Grant;
use kobako_runtime::mount::{Access, Mount};
use kobako_runtime::security::{prepare_creds, restrict_self};
use kobako_runtime::vfs::{self, File, OpenHow};

thread_local! {
    /// How many more allocations this thread is given, or no bound.
    static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
}

struct FailingAllocator;

/// Whether this thread is given one more allocation.
fn may_allocate() -> bool {
    LEFT.with(|left| match left.get() {
        None => true,
        Some(0) => false,
        Some(count) => {
            left.set(Some(count - 1));
            true
        }
    })
}

// SAFETY: every call goes on to `System` as it came, or answers the null a failure is.
unsafe impl GlobalAlloc for FailingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if may_allocate() {
            unsafe { System.alloc(layout) }
        } else {
            ptr::null_mut()
        }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe { System.dealloc(at, layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if may_allocate() {
            unsafe { System.realloc(at, layout, size) }
        } else {
            ptr::null_mut()
        }
    }
}

#[global_allocator]
static ALLOCATOR: FailingAllocator = FailingAllocator;

/// Run `call` with `count` allocations left to it.
fn with_allocations<T>(count: usize, call: impl FnOnce() -> T) -> T {
    LEFT.set(Some(count));
    let answer = call();
    LEFT.set(None);
    answer
}

/// A new file in `tmpfs`, which must be mounted to change.
fn create(cred: &Arc<Cred>, mount: &Mount) -> File {
    let mut how = OpenHow::default();
    how.read = true;
    how.write = true;
    how.create = true;
    how.truncate = true;
    let op = vfs::build_open_flags(&how).expect("a read and write means an open");
    let root = File::root(mount.mnt(), cred).expect("the root must open");
    vfs::do_file_open(cred, root.path(), "file", &op).expect("the file must open")
}

/// What `file` holds, however far it reaches.
fn content(file: &mut File) -> Vec<u8> {
    let mut buf = vec![0; 8 * 4096];
    let read = file.pread(&mut buf, 0).expect("the file must read");
    buf.truncate(read);
    buf
}

// Each allocation a write makes fails in turn, until one has all it needs. The size
// holds what that write takes and no more, so room a refusal kept shows there.
// @behavior FS-026
#[test]
fn a_write_the_host_has_no_memory_for_is_refused() {
    let tmpfs = Tmpfs::new().with_size(Some(5 * 4096));
    let filesystem = Filesystem::new(tmpfs).expect("the instance must stand");
    let mount = Mount::new("/data", filesystem, Access::ReadWrite).expect("/data is a guest path");
    let cred = restrict_self(&prepare_creds(&[], None), [&Grant::Mount(mount.clone())])
        .expect("the Mount stands");
    let write_with = |allocations| {
        let mut file = create(&cred, &mount);
        file.pwrite(b"held", 0).expect("the first bytes must land");
        let answer = with_allocations(allocations, || file.pwrite(&[b'x'; 4 * 4096], 4096));
        (answer, content(&mut file))
    };
    // Four new pages, the list of them, the last page the file outgrows, and the index.
    for allocations in 0..7 {
        assert_eq!(
            write_with(allocations),
            (Err(Errno::StorageFull), b"held".to_vec()),
            "a write of four pages past the end of a Tmpfs file, given {allocations} \
             allocations by the host, must answer ENOSPC and leave the file as it was"
        );
    }
    let expected = [b"held".to_vec(), vec![0; 4092], vec![b'x'; 4 * 4096]].concat();
    assert_eq!(
        write_with(64),
        (Ok(4 * 4096), expected),
        "a write a Tmpfs has just the room for must land once the host has the memory, however \
         often it was refused before"
    );
}
