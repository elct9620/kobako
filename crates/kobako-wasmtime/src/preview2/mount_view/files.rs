//! What a call on an open file answers: a sync, and a walk starting from it.

use super::support::HoldsRefusingClose;
use super::*;

/// A guest holding a file open to read, whose Filesystem has no operation
/// to sync it.
fn holding_a_file() -> (Guest, Descriptor) {
    let mut guest = Guest::new(&[root_mount(Arc::new(HoldsRefusingClose), Access::Read)]);
    let file = guest
        .open("file", OpenFlags::empty(), DescriptorFlags::READ)
        .expect("the file must open");
    (guest, file)
}

// @behavior RT-176
#[test]
fn a_file_without_fsync_refuses_a_sync() {
    let (mut guest, file) = holding_a_file();
    assert_eq!(
        guest.sync(file),
        Err(ErrorCode::Invalid),
        "sync on a file whose Filesystem has no fsync must answer invalid, Linux's EINVAL"
    );
}

// @behavior RT-185
#[test]
fn a_path_call_starting_from_a_file_is_not_a_directory() {
    let (mut guest, file) = holding_a_file();
    assert_eq!(
        guest.create_directory_at(file, "a"),
        Err(ErrorCode::NotDirectory),
        "create-directory-at starting from a file through wasi:filesystem must answer \
         not-directory, as Linux refuses a walk starting there"
    );
}

// @behavior RT-455
#[test]
fn two_descriptors_are_the_same_object_when_they_open_one_file() {
    let mut guest = Guest::new(&[root_mount(
        tmpfs_holding(&[("f", "x"), ("g", "y")]),
        Access::Read,
    )]);
    let mut open = |path| {
        guest
            .open(path, OpenFlags::empty(), DescriptorFlags::READ)
            .expect("the file must open")
    };
    let (f, f_again, g) = (open("f"), open("f"), open("g"));
    let mut same = |a, b| {
        guest
            .host()
            .is_same_object(Descriptor::handle(a), Descriptor::handle(b))
            .expect("is-same-object must answer the guest")
    };
    assert_eq!(
        (same(f, f_again), same(f, g)),
        (true, false),
        "is-same-object of two descriptors opening one file must answer true, and of \
         descriptors opening two files false"
    );
}

// @behavior RT-392
#[test]
fn a_descriptor_reports_how_far_it_was_opened_to_sync() {
    let every = DescriptorFlags::DATA_INTEGRITY_SYNC
        | DescriptorFlags::FILE_INTEGRITY_SYNC
        | DescriptorFlags::REQUESTED_WRITE_SYNC;
    let mut guest = Guest::new(&[root_mount(tmpfs_holding(&[("f", "x")]), Access::ReadWrite)]);
    let mut sync_flags = |sync| {
        let file = guest
            .open("f", OpenFlags::empty(), DescriptorFlags::WRITE | sync)
            .expect("the file must open");
        guest
            .host()
            .get_flags(file.handle())
            .into_answer()
            .expect("get-flags must answer the guest")
            .expect("the descriptor must report itself")
            & every
    };
    assert_eq!(
        [
            sync_flags(DescriptorFlags::DATA_INTEGRITY_SYNC),
            sync_flags(DescriptorFlags::FILE_INTEGRITY_SYNC),
            sync_flags(DescriptorFlags::REQUESTED_WRITE_SYNC)
        ],
        [DescriptorFlags::DATA_INTEGRITY_SYNC, every, every],
        "get-flags must report data-integrity-sync alone for a file open-at opened with it, and \
         every sync flag for one opened with file-integrity-sync or requested-write-sync, as \
         Linux's O_RSYNC is O_SYNC"
    );
}

// Linux reads the flags before it looks at where a walk starts, so a Driver
// checking the start first would hide this.
// @behavior RT-225
#[test]
fn an_open_no_flags_can_mean_answers_before_where_it_starts() {
    let (mut guest, file) = holding_a_file();
    assert_eq!(
        guest.open_at(
            file,
            PathFlags::empty(),
            "a",
            OpenFlags::CREATE | OpenFlags::DIRECTORY,
            DescriptorFlags::READ,
        ),
        Err(ErrorCode::Invalid),
        "open-at with create and directory starting from a file through wasi:filesystem must \
         answer invalid, Linux's EINVAL, before the walk is refused"
    );
}

// Linux reads the path and the times before it looks at where a walk
// starts, so a Driver checking the start first would answer not-directory.
// @behavior RT-230 RT-231 RT-232
#[test]
fn a_call_no_walk_can_take_answers_before_where_it_starts() {
    let (mut guest, file) = holding_a_file();
    let overlong = "a".repeat(kobako_runtime::vfs::PATH_MAX);
    assert_eq!(
        (
            guest.create_directory_at(file, ""),
            guest.create_directory_at(file, &overlong),
            guest.touch_at(file, "a", false),
        ),
        (Err(ErrorCode::NoEntry), Err(ErrorCode::NameTooLong), Ok(())),
        "create-directory-at of an empty path and of an overlong one, and set-times-at setting \
         no time, each starting from a file through wasi:filesystem, must answer no-entry, \
         name-too-long, and success"
    );
}
