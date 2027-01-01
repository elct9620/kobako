//! What the runtime refuses before a Filesystem is asked: the Mount's root,
//! an empty or NUL path, and a link leading out of an opened directory.

use std::sync::atomic::Ordering;

use super::support::{CountsChanges, file_and_directory, host_entries};
use super::*;

// A Tmpfs would refuse the bytes for want of space, so only the refusal
// before the Filesystem is asked answers invalid.
// @behavior RT-133
#[test]
fn a_write_ending_past_the_largest_signed_offset_is_invalid() {
    let tmpfs = file_and_directory();
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::WRITE)
        .expect("file.txt must open");
    let answers = (
        guest.write(file, b"hello", i64::MAX as u64),
        guest.write(file, b"hello", i64::MAX as u64 - 1),
    );
    assert_eq!(
        (answers, contents(&host(&tmpfs), "file.txt")),
        (
            (Err(ErrorCode::Invalid), Err(ErrorCode::Invalid)),
            Some(b"granted".to_vec())
        ),
        "a write at the largest signed 64-bit offset, and from one before it, of a Tmpfs file \
         beneath a Mount through wasi:filesystem must answer invalid, as Linux does, and leave \
         the file as it was"
    );
}

// @behavior RT-130
#[test]
fn an_advice_reaching_past_the_largest_signed_offset_is_invalid() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::ReadWrite)]);
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::READ)
        .expect("file.txt must open");
    assert_eq!(
        (
            guest.advise(file, 1 << 63, 0),
            guest.advise(file, 0, 1 << 63),
            guest.advise(file, 0, 0)
        ),
        (Err(ErrorCode::Invalid), Err(ErrorCode::Invalid), Ok(())),
        "advise of a Tmpfs file beneath a Mount through wasi:filesystem must answer invalid from \
         an offset or for a length past the largest signed 64-bit offset, as Linux's \
         generic_fadvise does"
    );
}

// @behavior RT-105
#[test]
fn a_file_moved_beneath_itself_is_no_directory() {
    let tmpfs = file_and_directory();
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    let root = guest.root();
    let answer = guest.rename_at(root, "file.txt", root, "file.txt/x");
    assert_eq!(
        (answer, contents(&host(&tmpfs), "file.txt")),
        (Err(ErrorCode::NotDirectory), Some(b"granted".to_vec())),
        "rename-at of a file to a path beneath it, beneath a Mount through wasi:filesystem, must \
         answer not-directory as Linux does and leave the file in place"
    );
}

// The link points at nothing, so only the link itself, not a file it
// would follow to, can be what each open finds there.
// @behavior RT-106
#[test]
fn an_open_following_no_link_finds_a_dangling_link_as_itself() {
    let host = HostDir::new("refusals-granted-dangling");
    symlink("target", host.join("file.txt"));
    let directory = Bind::new(&host).expect("the host directory must open");
    let mut guest = Guest::new(&[root_mount(Arc::new(directory), Access::ReadWrite)]);
    let mut open = |open_flags| {
        guest
            .open_nofollow("file.txt", open_flags, DescriptorFlags::READ)
            .map(drop)
    };
    let answers = [
        open(OpenFlags::empty()),
        open(OpenFlags::CREATE | OpenFlags::EXCLUSIVE),
    ];
    assert_eq!(
        (answers, host.join("target").exists()),
        ([Err(ErrorCode::Loop), Err(ErrorCode::Exist)], false),
        "open-at following no link of a dangling host link beneath a Bind Mount through \
         wasi:filesystem must answer loop, and with create and exclusive exist, as Linux does, \
         making nothing where it points"
    );
}

/// A call changing what the guest's root names.
type RootChange = fn(&mut Guest, Descriptor) -> Result<(), ErrorCode>;

/// What each root-changing call answers, and how many changes the
/// Filesystem was asked for along the way.
fn change_root(calls: &[RootChange]) -> (Vec<Result<(), ErrorCode>>, usize) {
    let (counter, filesystem) = CountsChanges::over_file();
    let mut guest = Guest::new(&[root_mount(filesystem, Access::ReadWrite)]);
    let root = guest.root();
    let answers = calls.iter().map(|call| call(&mut guest, root)).collect();
    (answers, counter.changes.load(Ordering::Relaxed))
}

// @behavior RT-083
#[test]
fn removing_a_mounts_root_is_refused_as_invalid() {
    assert_eq!(
        change_root(&[|guest, root| guest.remove_directory_at(root, ".")]),
        (vec![Err(ErrorCode::Invalid)], 0),
        "remove-directory-at of `.` beneath a Mount through wasi:filesystem must answer invalid \
         without asking the Filesystem"
    );
}

// @behavior RT-084
#[test]
fn renaming_a_mounts_root_is_refused_as_busy() {
    assert_eq!(
        change_root(&[
            |guest, root| guest.rename_at(root, ".", root, "file.txt"),
            |guest, root| guest.rename_at(root, "file.txt", root, "."),
        ]),
        (vec![Err(ErrorCode::Busy), Err(ErrorCode::Busy)], 0),
        "rename-at from or onto `.` beneath a Mount through wasi:filesystem must answer busy \
         without asking the Filesystem"
    );
}

// @behavior RT-085
#[test]
fn unlinking_a_mounts_root_answers_that_it_is_a_directory() {
    assert_eq!(
        change_root(&[|guest, root| guest.unlink_file_at(root, ".")]),
        (vec![Err(ErrorCode::IsDirectory)], 0),
        "unlink-file-at of `.` beneath a Mount through wasi:filesystem must answer is-directory \
         without asking the Filesystem"
    );
}

/// What reading `path` answers beneath a read-only Mount holding
/// `file.txt`.
fn read_beneath(path: &str) -> Result<Vec<u8>, ErrorCode> {
    Guest::new(&[root_mount(
        tmpfs_holding(&[("file.txt", "granted")]),
        Access::Read,
    )])
    .read_file(path)
}

// @behavior RT-086
#[test]
fn an_empty_path_names_nothing_beneath_a_mount() {
    assert_eq!(
        read_beneath(""),
        Err(ErrorCode::NoEntry),
        "open-at of the empty path beneath a Mount through wasi:filesystem must answer no-entry"
    );
}

// @behavior RT-087
#[test]
fn a_dot_dot_after_a_missing_name_names_nothing() {
    assert_eq!(
        read_beneath("missing/../file.txt"),
        Err(ErrorCode::NoEntry),
        "open-at of `missing/../file.txt` beneath a Mount through wasi:filesystem must answer \
         no-entry"
    );
}

// The Tmpfs would hold `file.txt` and any other name, so only the NUL
// refuses the open.
// @behavior RT-122
#[test]
fn a_path_holding_a_nul_is_invalid() {
    assert_eq!(
        read_beneath("file.txt\0"),
        Err(ErrorCode::Invalid),
        "open-at of `file.txt\\0` beneath a Mount through wasi:filesystem must answer invalid"
    );
}

// @behavior RT-088
#[test]
fn a_dot_dot_after_a_file_is_not_a_directory() {
    assert_eq!(
        read_beneath("file.txt/.."),
        Err(ErrorCode::NotDirectory),
        "open-at of `file.txt/..` beneath a Mount through wasi:filesystem must answer \
         not-directory"
    );
}

// @behavior RT-089
#[test]
fn a_path_ending_in_a_slash_names_only_a_directory() {
    assert_eq!(
        read_beneath("file.txt/"),
        Err(ErrorCode::NotDirectory),
        "open-at of `file.txt/` beneath a Mount through wasi:filesystem must answer not-directory"
    );
}

// The target is the source's own path, so only the slash can refuse it.
// @behavior RT-093
#[test]
fn a_rename_of_a_file_onto_a_path_ending_in_a_slash_is_not_a_directory() {
    let tmpfs = tmpfs_holding(&[("file.txt", "granted")]);
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    let root = guest.root();
    assert_eq!(
        (
            guest.rename_at(root, "file.txt", root, "file.txt/"),
            contents(&host(&tmpfs), "file.txt")
        ),
        (Err(ErrorCode::NotDirectory), Some(b"granted".to_vec())),
        "rename-at of `file.txt` onto `file.txt/` beneath a Mount through wasi:filesystem must \
         answer not-directory and leave the file"
    );
}

// @behavior RT-090
#[test]
fn a_file_created_at_a_path_ending_in_a_slash_is_refused_as_a_directory() {
    let tmpfs = Arc::new(Tmpfs::new());
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    assert_eq!(
        (
            guest.write_file("new.txt/", b"hello"),
            host_entries(&tmpfs).map(|entries| entries.len())
        ),
        (Err(ErrorCode::IsDirectory), Ok(0)),
        "open-at creating `new.txt/` beneath a Mount through wasi:filesystem must answer \
         is-directory and make no file"
    );
}

/// What opening `path` with `open_flags` to read answers beneath a
/// read-write Tmpfs holding `file.txt`, and the names it holds after.
fn open_flagged(path: &str, open_flags: OpenFlags) -> (Result<(), ErrorCode>, Vec<String>) {
    let tmpfs = tmpfs_holding(&[("file.txt", "granted")]);
    let answer = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)])
        .open(path, open_flags, DescriptorFlags::READ)
        .map(drop);
    let names = host_entries(&tmpfs).expect("the root must list");
    (answer, names)
}

// @behavior RT-092
#[test]
fn an_open_of_a_directory_answers_its_other_flags_as_linux_does() {
    let names = vec!["file.txt".to_string()];
    assert_eq!(
        (
            open_flagged("new.txt/", OpenFlags::DIRECTORY | OpenFlags::CREATE),
            open_flagged("file.txt", OpenFlags::DIRECTORY | OpenFlags::TRUNCATE),
            open_flagged("file.txt", OpenFlags::DIRECTORY),
        ),
        (
            (Err(ErrorCode::Invalid), names.clone()),
            (Err(ErrorCode::NotDirectory), names.clone()),
            (Err(ErrorCode::NotDirectory), names)
        ),
        "open-at with the directory open-flag beneath a Mount through wasi:filesystem must \
         answer invalid with create and not-directory for a file, and make nothing, as Linux does"
    );
}

// Each link names a real file outside `dir` yet inside the Mount, so only
// a link kept within the descriptor, not the Mount's root, is refused.
// @behavior RT-140
#[test]
fn a_link_leading_out_of_an_opened_directory_escapes_it() {
    let host = LinkedBeneath::new("refusals-out");
    let answers = |overlay| {
        let mut guest = beneath(&host, overlay);
        let dir = guest.open_dir().expect("dir must open");
        let follow = PathFlags::SYMLINK_FOLLOW;
        [
            guest
                .open_at(dir, follow, "up", OpenFlags::empty(), DescriptorFlags::READ)
                .map(drop),
            guest.stat_at(dir, follow, "up").map(drop),
            guest
                .open_at(
                    dir,
                    PathFlags::empty(),
                    "updir/x",
                    OpenFlags::empty(),
                    DescriptorFlags::READ,
                )
                .map(drop),
            guest.stat_at(dir, follow, "updir/x").map(drop),
            guest
                .open_at(
                    dir,
                    follow,
                    "dangle",
                    OpenFlags::CREATE,
                    DescriptorFlags::WRITE,
                )
                .map(drop),
        ]
    };
    assert_eq!(
        (
            answers(false),
            answers(true),
            host.0.join("escaped").exists()
        ),
        (
            [Err(ErrorCode::NotPermitted); 5],
            [Err(ErrorCode::NotPermitted); 5],
            false
        ),
        "an open-at, a stat-at, or a creating open-at through wasi:filesystem of a path whose \
         link leads out of a directory opened beneath a Bind Mount, or an Overlay's Bind Layer, \
         must answer not-permitted, as a `..` leading out does, and create nothing"
    );
}

// A Policy lets no directory move, and each side of the rename is walked
// on its own, so only a rename recognised as onto its own path, rather
// than by the directory each walk opened, changes nothing and succeeds.
// @behavior RT-155
#[test]
fn a_directory_renamed_onto_its_own_path_beneath_a_policy_stays() {
    let host = LinkedBeneath::new("refusals-onto-itself");
    let directory = Arc::new(Bind::new(&host.0).expect("the host directory must open"));
    let mut guest = Guest::new(&[root_mount_with_policy(
        directory,
        Access::ReadWrite,
        Arc::new(AllowsAll),
    )]);
    let root = guest.root();
    assert_eq!(
        (
            guest.rename_at(root, "dir/sub", root, "dir/sub"),
            host.0.join("dir/sub/y").is_file()
        ),
        (Ok(()), true),
        "rename-at of `dir/sub` onto itself beneath a Bind Mount with a Policy through \
         wasi:filesystem must change nothing and succeed, as rename(2) does"
    );
}

// The two paths differ, so only the walk ending on one dentry tells the
// rename it is onto itself; otherwise it waits on that name's lock twice.
// @behavior RT-168
#[test]
fn a_file_renamed_onto_itself_through_a_link_stays() {
    let host = LinkedBeneath::new("refusals-onto-itself-linked");
    let mut guest = beneath(&host, false);
    let root = guest.root();
    assert_eq!(
        (
            guest.rename_at(root, "dir/in/y", root, "dir/sub/y"),
            host.0.join("dir/sub/y").is_file()
        ),
        (Ok(()), true),
        "rename-at of `dir/in/y` onto `dir/sub/y`, where `in` links to `sub`, beneath a Bind \
         Mount through wasi:filesystem must change nothing and succeed, as rename(2) does"
    );
}

/// What opening `path` to read from `dir`, following links, answers.
fn open_following_beneath_dir(guest: &mut Guest, path: &str) -> Result<(), ErrorCode> {
    let dir = guest.open_dir().expect("dir must open");
    guest
        .open_at(
            dir,
            PathFlags::SYMLINK_FOLLOW,
            path,
            OpenFlags::empty(),
            DescriptorFlags::READ,
        )
        .map(drop)
}

// @behavior RT-154
#[test]
fn a_link_loop_answers_eloop() {
    let host = LinkedBeneath::new("refusals-loop");
    let answers = |overlay| open_following_beneath_dir(&mut beneath(&host, overlay), "loop");
    assert_eq!(
        (answers(false), answers(true)),
        (Err(ErrorCode::Loop), Err(ErrorCode::Loop)),
        "an open-at through wasi:filesystem following a link pointing at itself, beneath a \
         Directory Mount or an Overlay's Bind Layer, must answer loop"
    );
}

// @behavior RT-141
#[test]
fn a_link_staying_within_an_opened_directory_is_followed() {
    let host = LinkedBeneath::new("refusals-in");
    let answers = |overlay| {
        let mut guest = beneath(&host, overlay);
        [
            open_following_beneath_dir(&mut guest, "in/y"),
            open_following_beneath_dir(&mut guest, "twisty"),
        ]
    };
    assert_eq!(
        (answers(false), answers(true)),
        ([Ok(()); 2], [Ok(()); 2]),
        "an open-at through wasi:filesystem of a path whose links stay within a directory opened \
         beneath a Bind Mount, or an Overlay's Bind Layer, must reach the file they lead to"
    );
}

// An Overlay's change lands in its upper, so only a Bind shows it on the host.
// @behavior RT-142
#[test]
fn a_create_through_a_dangling_link_beneath_an_opened_directory_makes_its_target() {
    let answers = |name, overlay| {
        let host = LinkedBeneath::new(name);
        let mut guest = beneath(&host, overlay);
        let dir = guest.open_dir().expect("dir must open");
        let answer = guest
            .open_at(
                dir,
                PathFlags::SYMLINK_FOLLOW,
                "nowhere",
                OpenFlags::CREATE,
                DescriptorFlags::WRITE,
            )
            .map(drop);
        (answer, host.0.join("dir/missing").exists())
    };
    assert_eq!(
        (
            answers("refusals-dangle", false),
            answers("refusals-dangle-overlay", true)
        ),
        ((Ok(()), true), (Ok(()), false)),
        "an open-at through wasi:filesystem creating a file through a link pointing at nothing \
         beneath a directory opened beneath a Bind Mount must make the file where the link \
         points, as Linux's open does, and beneath an Overlay's Bind Layer must leave that Layer \
         as it was"
    );
}

// The link names a file outside the host directory by an absolute host
// path, which the walk follows from the guest's root, where nothing stands.
// @behavior RT-143
#[test]
fn an_absolute_link_leads_from_the_guests_root() {
    let host = LinkedBeneath::new("refusals-mount");
    let beside = HostDir::new("refusals-beneath-outside");
    let outside = beside.join("file");
    std::fs::write(&outside, "host").expect("the outside file must be written");
    std::fs::remove_file(host.0.join("dir/up")).expect("the link must be removed");
    symlink(&outside, host.0.join("dir/up"));
    let answer = beneath(&host, false)
        .open("dir/up", OpenFlags::empty(), DescriptorFlags::READ)
        .map(drop);
    assert_eq!(
        answer,
        Err(ErrorCode::NoEntry),
        "an open-at through wasi:filesystem from the guest's root of an absolute link to a host \
         file outside a Bind's host directory must follow it from the guest's root, as Linux's \
         does from a task's root, and answer no-entry where nothing stands there"
    );
}

// The swap happens inside the Policy's own judgment, after the walk opened
// `pub`, so only a call acting on the directory it walked to, rather than
// on the path again, keeps from reading `secret/x`. Windows refuses to move a
// directory the walk holds open, so there no swap can be staged.
// @behavior RT-145
#[cfg(unix)]
#[test]
fn a_link_swapped_in_after_a_policy_judges_a_path_is_not_followed() {
    use super::support::SwapsWhileAsked;

    let host = HostDir::new("refusals-swapped");
    for dir in ["pub", "secret"] {
        std::fs::create_dir_all(host.join(dir)).expect("the host directory must be created");
        std::fs::write(host.join(dir).join("x"), dir).expect("the host file must be written");
    }
    let policy = SwapsWhileAsked(host.to_path_buf(), std::sync::atomic::AtomicBool::new(true));
    let directory = Bind::new(&host).expect("the host directory must open");
    let mut guest = Guest::new(&[root_mount_with_policy(
        Arc::new(directory),
        Access::Read,
        Arc::new(policy),
    )]);
    assert_eq!(
        guest.read_file("pub/x"),
        Ok(b"pub".to_vec()),
        "a read through wasi:filesystem beneath a Bind Mount with a Policy, of a path whose \
         directory another writer swaps for a link as the Policy judges it, must read the \
         directory the walk held and nothing where the link points"
    );
}
