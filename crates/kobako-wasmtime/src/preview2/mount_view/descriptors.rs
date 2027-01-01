//! What a directory descriptor holds as its directory moves, is removed, or
//! loses its identity, and what a listing, a stat, and a file's times show.

use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kobako_runtime::Errno;
use kobako_runtime::sched::FatalSignal;
use kobako_runtime::security::prepare_creds;
use kobako_runtime::vfs::{self, PATH_MAX};

use super::support::{
    AppendsMeanwhile, FailsPastTheDots, ListsNames, MovesNothing, NamesNoIdentity, NotesTwoWrites,
    ReusesInodes, TakesAByte, directory_with_key, file_and_directory, host_dir_with_a_file,
    move_and_replace, overwrite, tmpfs_with,
};
use super::wrap::Wrap;
use super::*;
use crate::preview2::bindings::wasi::clocks::wall_clock::Datetime;
use crate::preview2::bindings::wasi::filesystem::types::{
    self, DescriptorType, HostDirectoryEntryStream,
};
use crate::preview2::bindings::wasi::io::streams::{
    HostInputStream, HostOutputStream, OutputStream,
};
use crate::run_task;
use crate::trap::signal_of;
use crate::waits::MAX_WAIT;

/// The access, modification, and status-change times `stat` reports.
fn times(stat: DescriptorStat) -> [Option<(u64, u32)>; 3] {
    [
        stat.data_access_timestamp,
        stat.data_modification_timestamp,
        stat.status_change_timestamp,
    ]
    .map(|time| time.as_ref().map(seconds_and_nanoseconds))
}

fn seconds_and_nanoseconds(time: &Datetime) -> (u64, u32) {
    (time.seconds, time.nanoseconds)
}

const AT_THE_EPOCH: [Option<(u64, u32)>; 3] = [Some((0, 0)); 3];

/// The kind each stat of a path with the given flags reports, beneath a
/// Bind Mount whose host directory holds `file.txt` as a link to `target`,
/// made by `make_target`.
fn kinds_of_link(
    name: &str,
    make_target: fn(&std::path::Path),
    paths: &[(&str, PathFlags)],
) -> Vec<Result<DescriptorType, ErrorCode>> {
    let (_host, mut guest) = mount_link(name, make_target, Access::Read, None);
    let root = guest.root();
    paths
        .iter()
        .map(|&(path, flags)| guest.stat_at(root, flags, path).map(|stat| stat.type_))
        .collect()
}

// @behavior RT-107
#[test]
fn a_listing_goes_on_over_the_entries_it_began_with() {
    let dir = host_dir_with_a_file("p2-goes-on");
    let bind = Arc::new(Bind::new(&dir).expect("the host directory must open"));
    let mut guest = Guest::new(&[grant(bind.clone(), Access::ReadWrite, None)]);
    let root = guest.root();
    let listing = guest
        .host()
        .read_directory(root.handle())
        .into_answer()
        .expect("read-directory must answer the guest")
        .expect("the listing must begin");
    overwrite(&host(&bind), "b.txt");
    let mut gone_on = Vec::new();
    while let Some(entry) = guest
        .host()
        .read_directory_entry(again(&listing))
        .into_answer()
        .expect("read-directory-entry must answer the guest")
        .expect("the listing must go on")
    {
        gone_on.push(entry.name);
    }
    assert_eq!(
        gone_on,
        ["a.txt"],
        "a listing going on through wasi:filesystem's read-directory-entry must read the \
         entries it began with"
    );
    let mut from_the_start = guest.list(root).expect("the listing must succeed");
    from_the_start.sort();
    assert_eq!(
        from_the_start,
        ["a.txt", "b.txt"],
        "a listing from the start through wasi:filesystem's read-directory must read the \
         directory as it stands"
    );
}

// The Filesystem hands the dots before it fails, so only a listing that
// answers the failure, rather than what it read so far, reports it.
// @behavior RT-301
#[test]
fn a_listing_failing_once_it_has_handed_entries_answers_the_error() {
    let mut guest = Guest::new(&[root_mount(Arc::new(FailsPastTheDots), Access::Read)]);
    let root = guest.root();
    assert_eq!(
        guest.list(root),
        Err(ErrorCode::Io),
        "read-directory through wasi:filesystem of a Filesystem failing after it hands the dots \
         must answer the error"
    );
}

// A built-in Filesystem cannot hold such a name, so only one that hands it
// over shows the listing refuses it. A plain name comes before it, and the
// call still answers the error.
// @behavior RT-212
#[test]
fn a_listing_refuses_a_name_no_directory_can_hold() {
    let list = |bad: &'static str| {
        let mut guest = Guest::new(&[root_mount(Arc::new(ListsNames(bad)), Access::Read)]);
        let root = guest.root();
        guest.list(root)
    };
    assert_eq!(
        (list("../escape"), list("")),
        (Err(ErrorCode::Io), Err(ErrorCode::Io)),
        "read-directory through wasi:filesystem of a Filesystem listing `ok` and then a name \
         with a `/` or an empty one must answer io, handing over no name"
    );
}

// A descriptor confines the guest to what lies beneath it, as cap-std
// confines wasmtime-wasi's, even where its Mount reaches further.
// @behavior RT-115
#[test]
fn a_path_above_the_directory_it_is_opened_beneath_is_refused() {
    let mut guest = Guest::new(&[root_mount(
        tmpfs_holding(&[("file.txt", "granted"), ("dir/inner.txt", "beneath")]),
        Access::Read,
    )]);
    let dir = guest.open_dir().expect("dir must open as a directory");
    assert_eq!(
        guest
            .open_at(
                dir,
                PathFlags::empty(),
                "../file.txt",
                OpenFlags::empty(),
                DescriptorFlags::READ
            )
            .map(drop),
        Err(ErrorCode::NotPermitted),
        "open-at of a path climbing above a non-preopened directory descriptor through \
         wasi:filesystem must answer not-permitted, as wasmtime-wasi does"
    );
}

/// What a stat of `inner` answers through `dir` opened, beneath a Mount
/// with `policy`, once `change` ran on the host's root of the Tmpfs
/// holding it.
fn stat_after(
    policy: Option<Arc<dyn for<'a> Policy<MountRequest<'a>>>>,
    change: impl FnOnce(&vfs::Path),
) -> Result<(), ErrorCode> {
    let tmpfs = file_and_directory();
    let mut guest = Guest::new(&[grant(tmpfs.clone(), Access::ReadWrite, policy)]);
    let dir = guest.open_dir().expect("dir must open as a directory");
    change(&host(&tmpfs));
    guest.stat_at(dir, PathFlags::empty(), "inner").map(drop)
}

// A directory made at the path holds an `inner` of its own, so only the
// descriptor still standing for the removed one keeps it from reaching it.
// @behavior RT-117
#[test]
fn a_directory_made_in_a_removed_directorys_place_is_not_reached_through_it() {
    let answer = stat_after(None, |root| {
        vfs::filename_unlinkat(&prepare_creds(&[], None), root, "dir/inner").unwrap();
        vfs::filename_rmdir(&prepare_creds(&[], None), root, "dir").unwrap();
        vfs::filename_mkdirat(&prepare_creds(&[], None), root, "dir").unwrap();
        overwrite(root, "dir/inner");
    });
    assert_eq!(
        answer,
        Err(ErrorCode::NoEntry),
        "stat-at through a directory descriptor beneath a Mount through wasi:filesystem must \
         answer no-entry once the directory was removed and another made at its path"
    );
}

// @behavior RT-149
#[test]
fn a_directory_moved_while_opened_is_reached_through_its_descriptor() {
    assert_eq!(
        stat_after(None, move_and_replace),
        Ok(()),
        "stat-at through a directory descriptor beneath a Mount without a Policy through \
         wasi:filesystem must reach the directory where it moved"
    );
}

// A Bind opens a directory a walk only steps through when a call needs
// it, so only an open that holds the host directory at once keeps the
// descriptor on it once another stands at its path.
// @behavior RT-149
#[cfg(unix)]
#[test]
fn a_host_directory_moved_while_opened_is_reached_through_its_descriptor() {
    let host = HostDir::new("p2-moved-open");
    std::fs::create_dir_all(host.join("dir/inner")).expect("the host tree must be made");
    let bind = Bind::new(&host).expect("the host directory must open");
    let mut guest = Guest::new(&[grant(Arc::new(bind), Access::ReadWrite, None)]);
    let dir = guest.open_dir().expect("dir must open");
    std::fs::rename(host.join("dir"), host.join("moved")).expect("the directory must move");
    std::fs::create_dir(host.join("dir")).expect("another directory must be made");
    assert_eq!(
        guest.stat_at(dir, PathFlags::empty(), "inner").map(drop),
        Ok(()),
        "stat-at of inner through a descriptor of a host directory beneath a Bind Mount, moved \
         away after it opened and another made at its path, through wasi:filesystem must reach \
         the directory where it moved"
    );
}

// The move goes through another Filesystem instance, which the guest's
// dentries never see, so only the Tmpfs answering the descriptor's dentry
// stale, once another directory stands at its path, refuses the call.
// @behavior RT-150
#[test]
fn a_directory_moved_while_opened_beneath_a_policy_is_not_reached() {
    assert_eq!(
        stat_after(Some(Arc::new(AllowsAll)), move_and_replace),
        Err(ErrorCode::NoEntry),
        "stat-at through a directory descriptor beneath a Mount with a Policy through \
         wasi:filesystem must answer no-entry once the directory moved away"
    );
}

/// What `call` answers through the directory a guest holds beneath a Policy,
/// once the directory moved away outside the runtime.
fn answer_once_moved_away(
    call: impl FnOnce(&mut Guest, Descriptor) -> Result<(), ErrorCode>,
) -> Result<(), ErrorCode> {
    let tmpfs = file_and_directory();
    let mut guest = Guest::new(&[root_mount_with_policy(
        tmpfs.clone(),
        Access::ReadWrite,
        Arc::new(AllowsAll),
    )]);
    let dir = guest.open_dir().expect("dir must open");
    move_and_replace(&host(&tmpfs));
    call(&mut guest, dir)
}

// A Policy judges no stat or listing, so nothing asks whether the descriptor's
// dentry still stands; the descriptor answers as its Filesystem holds it.
// @behavior RT-226
#[test]
fn a_descriptor_moved_beneath_a_policy_still_reports_itself() {
    assert_eq!(
        answer_once_moved_away(|guest, dir| guest.stat(dir).map(drop)),
        Ok(()),
        "stat of a directory descriptor beneath a Mount with a Policy through wasi:filesystem \
         must succeed once the directory moved away"
    );
}

// @behavior RT-227
#[test]
fn a_descriptor_moved_beneath_a_policy_still_lists_itself() {
    assert_eq!(
        answer_once_moved_away(|guest, dir| guest.list(dir).map(drop)),
        Ok(()),
        "read-directory of a directory descriptor beneath a Mount with a Policy through \
         wasi:filesystem must succeed once the directory moved away"
    );
}

// The second Mount shares the instance's dentries, so the move carries
// the descriptor's along, and the Policy judges the path it moved to:
// allowed there it reaches `inner`, refused there it answers access.
// @behavior RT-170
#[test]
fn a_directory_moved_beneath_another_mount_of_its_instance_is_reached_beneath_a_policy() {
    let open_after_move = |policy: Arc<dyn for<'a> Policy<MountRequest<'a>>>| {
        let instance = Filesystem::new(file_and_directory()).expect("the instance must stand");
        let mount = Mount::new("/", instance, Access::ReadWrite).expect("/ is a guest path");
        let mut guest = Guest::new(&[Grant::Mount(mount.clone().with_policy(policy))]);
        let dir = guest.open_dir().expect("dir must open");
        let other = vfs::Path::root(mount.mnt());
        vfs::filename_renameat2(&prepare_creds(&[], None), &other, "dir", &other, "moved")
            .expect("the directory must move");
        vfs::filename_mkdirat(&prepare_creds(&[], None), &other, "dir")
            .expect("another directory must be made");
        guest
            .open_at(
                dir,
                PathFlags::empty(),
                "inner",
                OpenFlags::empty(),
                DescriptorFlags::READ,
            )
            .map(drop)
    };
    assert_eq!(
        (
            open_after_move(Arc::new(AllowsAll)),
            open_after_move(Arc::new(Refuses("/moved/inner")))
        ),
        (Ok(()), Err(ErrorCode::Access)),
        "open-at of inner through a directory descriptor beneath a Mount with a Policy, once the \
         directory moved beneath another Mount of the same Filesystem instance, through \
         wasi:filesystem must reach it where it moved, as the Policy judges that path"
    );
}

// The Filesystem gives the new `dir` the old one's number unless the
// directory opened there is still open, and beneath a Policy the
// descriptor finds its directory again by that number, so only the
// descriptor keeping the directory open refuses the call.
// @behavior RT-121
#[test]
fn a_directory_descriptor_holds_its_directory_while_open() {
    let tmpfs = file_and_directory();
    let reuses = Wrap::new(tmpfs.clone(), Arc::new(ReusesInodes::default()));
    let mut guest = Guest::new(&[root_mount_with_policy(
        reuses.clone(),
        Access::ReadWrite,
        Arc::new(AllowsAll),
    )]);
    let dir = guest.open_dir().expect("dir must open as a directory");
    let outside = host(&reuses);
    vfs::filename_unlinkat(&prepare_creds(&[], None), &outside, "dir/inner").unwrap();
    vfs::filename_rmdir(&prepare_creds(&[], None), &outside, "dir").unwrap();
    vfs::filename_mkdirat(&prepare_creds(&[], None), &outside, "dir").unwrap();
    overwrite(&host(&tmpfs), "dir/inner");
    assert_eq!(
        guest.stat_at(dir, PathFlags::empty(), "inner").map(drop),
        Err(ErrorCode::NoEntry),
        "stat-at through a directory descriptor beneath a Mount through wasi:filesystem, once \
         its directory is removed and made again on a Filesystem reusing inode numbers, must \
         answer no-entry"
    );
}

/// A guest holding `dir` opened beneath a Mount with a Policy, over a
/// Filesystem reporting no identity for anything it holds.
fn guest_holding_dir_without_identity() -> (Guest, Descriptor) {
    let mut guest = Guest::new(&[root_mount_with_policy(
        Wrap::new(file_and_directory(), Arc::new(NamesNoIdentity)),
        Access::ReadWrite,
        Arc::new(AllowsAll),
    )]);
    let dir = guest.open_dir().expect("dir must open as a directory");
    (guest, dir)
}

// Without an identity the descriptor cannot tell its directory from one
// made in its place, so beneath a Policy it answers less rather than
// reach another.
// @behavior RT-151
#[test]
fn a_directory_without_an_identity_is_not_reached_again_beneath_a_policy() {
    let (mut guest, dir) = guest_holding_dir_without_identity();
    assert_eq!(
        guest.stat_at(dir, PathFlags::empty(), "inner").map(drop),
        Err(ErrorCode::NoEntry),
        "stat-at through a directory descriptor beneath a Mount with a Policy, over a Filesystem \
         reporting no identity, through wasi:filesystem must answer no-entry"
    );
}

// @behavior RT-233
#[test]
fn a_directory_without_an_identity_still_reports_itself_beneath_a_policy() {
    let (mut guest, dir) = guest_holding_dir_without_identity();
    assert_eq!(
        guest.stat(dir).map(drop),
        Ok(()),
        "stat of a directory descriptor beneath a Mount with a Policy, over a Filesystem \
         reporting no identity, through wasi:filesystem must succeed"
    );
}

// The guest holds the three standard streams and its root alone, so a
// missing path, or one no call can take, could only answer as a full table
// does by asking the table first. A path of `PATH_MAX` bytes is too long,
// and an empty one or one holding a NUL names nothing.
// @behavior RT-190
#[test]
fn a_full_table_answers_io_whatever_the_path_names() {
    let mut guest = Guest::with_open_file_limit(
        Some(4),
        &[root_mount(file_and_directory(), Access::ReadWrite)],
    );
    let too_long = "x".repeat(PATH_MAX);
    let answers = ["missing/../file.txt", "", "file.txt\0", too_long.as_str()].map(|path| {
        guest
            .open(path, OpenFlags::empty(), DescriptorFlags::READ)
            .map(drop)
    });
    assert_eq!(
        answers,
        [Err(ErrorCode::Io); 4],
        "open-at of a missing, empty, NUL-holding, or too long path through wasi:filesystem \
         with no file left to open must answer io, the code wasi:filesystem gives EMFILE, as \
         Linux's FD_ADD takes one before do_file_open answers for the name"
    );
}

/// Whether `file.txt` opens again while a stream `make` took from it outlives
/// its descriptor, and once `drop` lets the stream go, in a guest with one
/// file left past the standard streams and the root.
fn reopens_beside<S>(
    make: fn(&mut Invocation, Resource<SharedFile>) -> Resource<S>,
    drop: fn(&mut Invocation, Resource<S>) -> wasmtime::Result<()>,
) -> [Result<(), ErrorCode>; 2] {
    let mut guest = Guest::with_open_file_limit(
        Some(5),
        &[root_mount(file_and_directory(), Access::ReadWrite)],
    );
    let both = DescriptorFlags::READ | DescriptorFlags::WRITE;
    let file = guest
        .open("file.txt", OpenFlags::empty(), both)
        .expect("one file is left");
    let stream = make(guest.host(), file.handle());
    types::HostDescriptor::drop(guest.host(), Resource::new_own(file.0))
        .expect("a descriptor drops beside its stream");
    let beside = guest.open("file.txt", OpenFlags::empty(), both).map(|_| ());
    drop(guest.host(), stream).expect("the stream drops");
    let after = guest.open("file.txt", OpenFlags::empty(), both).map(|_| ());
    [beside, after]
}

// @behavior RT-460
#[test]
fn a_file_a_stream_keeps_open_counts_until_the_stream_goes() {
    let answers = [
        reopens_beside(
            |host, file| {
                host.read_via_stream(file, 0)
                    .into_answer()
                    .unwrap()
                    .unwrap()
            },
            HostInputStream::drop,
        ),
        reopens_beside(
            |host, file| {
                host.write_via_stream(file, 0)
                    .into_answer()
                    .unwrap()
                    .unwrap()
            },
            HostOutputStream::drop,
        ),
        reopens_beside(
            |host, file| host.append_via_stream(file).into_answer().unwrap().unwrap(),
            HostOutputStream::drop,
        ),
    ];
    assert_eq!(
        answers,
        [[Err(ErrorCode::Io), Ok(())]; 3],
        "a file whose descriptor is dropped while a read, a write, or an append stream stands \
         on it must count against the open file limit until that stream drops, as Linux counts \
         a descriptor until its close"
    );
}

// @behavior RT-464
#[test]
fn a_directory_hands_out_no_read_stream() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::Read)]);
    let root = guest.root();
    let answer = guest
        .host()
        .read_via_stream(root.handle(), 0)
        .into_answer()
        .expect("read-via-stream must answer the guest")
        .map(drop);
    assert_eq!(
        answer,
        Err(ErrorCode::IsDirectory),
        "read-via-stream of a directory through wasi:filesystem must answer is-directory itself, \
         as wasmtime-wasi does"
    );
}

// The last second a u64 counts leaves no room for the one these nanoseconds
// carry into it.
// @behavior RT-465
#[test]
fn a_time_past_what_a_clock_counts_is_invalid() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::ReadWrite)]);
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::WRITE)
        .expect("file.txt must open to write");
    let past = |seconds, nanoseconds| {
        NewTimestamp::Timestamp(Datetime {
            seconds,
            nanoseconds,
        })
    };
    let answers = [(u64::MAX, 1_000_000_000), (u64::MAX, 0)].map(|(seconds, nanoseconds)| {
        guest
            .host()
            .set_times(
                file.handle(),
                NewTimestamp::NoChange,
                past(seconds, nanoseconds),
            )
            .into_answer()
            .expect("set-times must answer the guest")
    });
    assert_eq!(
        answers,
        [Err(ErrorCode::Invalid); 2],
        "set-times through wasi:filesystem to a time past what the host's clock counts must \
         answer invalid, its nanoseconds carrying past the last second or not"
    );
}

// @behavior RT-461
#[test]
fn a_directory_listing_takes_an_open_file() {
    let mut guest =
        Guest::with_open_file_limit(Some(5), &[root_mount(file_and_directory(), Access::Read)]);
    let root = guest.root();
    let mut begin = || {
        guest
            .host()
            .read_directory(root.handle())
            .into_answer()
            .unwrap()
    };
    let first = begin().expect("one file is left");
    let past = begin().map(|_| ());
    HostDirectoryEntryStream::drop(guest.host(), first).expect("the listing drops");
    let after_drop = guest.list(root).map(|names| names.is_empty());
    assert_eq!(
        (past, after_drop),
        (Err(ErrorCode::Io), Ok(false)),
        "read-directory with one file left under the open file limit must take it, answer io, \
         the code wasi:filesystem gives EMFILE, for a second listing, and list again once the \
         first is dropped"
    );
}

/// List `root` until `read-directory-entry` hands `file.txt`.
fn list_up_to_the_file(guest: &mut Guest, root: Descriptor) {
    let stream = guest
        .host()
        .read_directory(root.handle())
        .into_answer()
        .expect("read-directory must answer the guest")
        .expect("the root must list");
    while guest
        .host()
        .read_directory_entry(again(&stream))
        .into_answer()
        .expect("read-directory-entry must answer the guest")
        .expect("the listing must go on")
        .expect("the root must list file.txt")
        .name
        != "file.txt"
    {}
}

/// Whether `metadata-hash-at` answers a hash, asked of `path` in `dir` twice.
fn hashes_twice(
    guest: &mut Guest,
    dir: Descriptor,
    flags: PathFlags,
    path: &str,
) -> [Result<(), ErrorCode>; 2] {
    [(); 2].map(|()| {
        guest
            .host()
            .metadata_hash_at(dir.handle(), flags, path.to_owned())
            .into_answer()
            .expect("metadata-hash-at must answer the guest")
            .map(drop)
    })
}

/// What `hashes_twice` answers in the root, or else in `dir`, once a listing
/// of the root handed `file.txt` and another guest removed the file.
fn hashes_once_another_removes_the_file(
    in_root: bool,
    flags: PathFlags,
    path: &str,
) -> [Result<(), ErrorCode>; 2] {
    let tmpfs = file_and_directory();
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::Read)]);
    let mut other = Guest::new(&[root_mount(tmpfs, Access::ReadWrite)]);
    let root = guest.root();
    let dir = if in_root {
        root
    } else {
        guest.open_dir().expect("dir must open")
    };
    list_up_to_the_file(&mut guest, root);
    let others_root = other.root();
    other
        .unlink_file_at(others_root, "file.txt")
        .expect("file.txt must be removed");
    hashes_twice(&mut guest, dir, flags, path)
}

// @behavior RT-467
#[test]
fn a_listed_entrys_metadata_hash_comes_from_the_listing_once() {
    let no_entry = Err(ErrorCode::NoEntry);
    assert_eq!(
        [
            hashes_once_another_removes_the_file(true, PathFlags::empty(), "file.txt"),
            hashes_once_another_removes_the_file(true, PathFlags::SYMLINK_FOLLOW, "file.txt"),
            hashes_once_another_removes_the_file(true, PathFlags::empty(), "other.txt"),
            hashes_once_another_removes_the_file(false, PathFlags::empty(), "file.txt"),
        ],
        [
            [Ok(()), no_entry],
            [no_entry; 2],
            [no_entry; 2],
            [no_entry; 2]
        ],
        "metadata-hash-at of the name read-directory-entry just handed, removed since by \
         another guest, must answer once from the listing and no-entry after; following links, \
         another name, and another directory must answer no-entry at once"
    );
}

// @behavior RT-467
#[test]
fn a_guest_reads_its_own_removal_of_a_listed_entry_at_once() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::ReadWrite)]);
    let root = guest.root();
    list_up_to_the_file(&mut guest, root);
    guest
        .unlink_file_at(root, "file.txt")
        .expect("file.txt must be removed");
    assert_eq!(
        hashes_twice(&mut guest, root, PathFlags::empty(), "file.txt"),
        [Err(ErrorCode::NoEntry); 2],
        "metadata-hash-at of a name read-directory-entry just handed must answer no-entry once \
         the guest itself removed it, as Linux's fstatat does"
    );
}

// @behavior RT-429
#[test]
fn a_listed_entrys_metadata_hash_is_the_one_a_walk_answers() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::Read)]);
    let root = guest.root();
    let stream = guest
        .host()
        .read_directory(root.handle())
        .into_answer()
        .expect("read-directory must answer the guest")
        .expect("the root must list");
    let name = guest
        .host()
        .read_directory_entry(again(&stream))
        .into_answer()
        .expect("read-directory-entry must answer the guest")
        .expect("the listing must go on")
        .expect("the root must list an entry")
        .name;
    let [from_listing, from_walk] = [(); 2].map(|()| {
        guest
            .host()
            .metadata_hash_at(root.handle(), PathFlags::empty(), name.clone())
            .into_answer()
            .expect("metadata-hash-at must answer the guest")
            .map(|hash| (hash.lower, hash.upper))
    });
    assert_eq!(
        from_listing, from_walk,
        "metadata-hash-at of an entry just listed must answer the hash a walk to it answers, \
         so a guest tells the entry apart by one number"
    );
}

// @behavior RT-118
#[test]
fn a_directory_moved_back_to_its_path_is_reached_through_its_descriptor_again() {
    let answer = stat_after(None, |root| {
        vfs::filename_renameat2(&prepare_creds(&[], None), root, "dir", root, "moved").unwrap();
        vfs::filename_renameat2(&prepare_creds(&[], None), root, "moved", root, "dir").unwrap();
    });
    assert_eq!(
        answer,
        Ok(()),
        "stat-at through a directory descriptor beneath a Mount through wasi:filesystem must \
         reach the directory once it moves away and back"
    );
}

// The Policy allows everything, so only the rename's own refusal of a
// directory keeps `secret` from taking a path the Policy never judged.
// @behavior RT-094
#[test]
fn a_directory_beneath_a_mount_with_a_policy_does_not_move() {
    let tmpfs = tmpfs_holding(&[("dir/secret", "x")]);
    let mut guest = Guest::new(&[root_mount_with_policy(
        tmpfs.clone(),
        Access::ReadWrite,
        Arc::new(AllowsAll),
    )]);
    let root = guest.root();
    assert_eq!(
        (
            guest.rename_at(root, "dir", root, "moved"),
            vfs::vfs_fstatat(
                &prepare_creds(&[], None),
                &host(&tmpfs),
                "dir/secret",
                false
            )
            .map(|stat| stat.file_type)
        ),
        (
            Err(ErrorCode::CrossDevice),
            Ok(kobako_runtime::filesystem::FileType::RegFile)
        ),
        "rename-at of a directory beneath a Mount with a Policy through wasi:filesystem must \
         answer cross-device and move nothing"
    );
}

// The other writer's `bbb` lands as the guest's append is made, so only
// an append the file places itself keeps from writing over it.
// @behavior RT-095
#[test]
fn an_append_lands_after_another_writers_append() {
    let tmpfs = tmpfs_with("file.txt", "granted");
    let filesystem = Wrap::new(tmpfs.clone(), Arc::new(AppendsMeanwhile));
    let mut guest = Guest::new(&[root_mount(filesystem, Access::ReadWrite)]);
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::WRITE)
        .expect("file.txt must open to write");
    let stream = guest
        .host()
        .append_via_stream(file.handle())
        .into_answer()
        .expect("append-via-stream must answer the guest")
        .expect("the stream must open to append");
    let written = guest
        .host()
        .blocking_write_and_flush(stream, b"hello".to_vec())
        .into_answer()
        .expect("blocking-write-and-flush must answer the guest")
        .is_ok();
    assert_eq!(
        (written, contents(&host(&tmpfs), "file.txt")),
        (true, Some(b"grantedbbbhello".to_vec())),
        "a write through append-via-stream beneath a Mount through wasi:filesystem must land \
         after what another writer appended meanwhile"
    );
}

// @behavior RT-468
#[test]
fn two_guests_writing_zeroes_at_once_have_the_host_hold_one_lot() {
    let writes = Arc::new(Mutex::new(Vec::new()));
    let results = thread::scope(|scope| {
        [(); 2]
            .map(|()| {
                let hook = Arc::new(NotesTwoWrites(writes.clone()));
                scope.spawn(move || {
                    let filesystem = Wrap::new(tmpfs_with("file.txt", "granted"), hook);
                    let mut guest = Guest::new(&[root_mount(filesystem, Access::ReadWrite)]);
                    let file = guest
                        .open("file.txt", OpenFlags::empty(), DescriptorFlags::WRITE)
                        .expect("file.txt must open to write")
                        .handle();
                    let host = guest.host();
                    let output = host.write_via_stream(file, 0).into_answer();
                    let output = output.unwrap().expect("the file is writable");
                    let permit = host.check_write(again(&output)).into_answer();
                    let permit = permit.unwrap().expect("a file permits a write");
                    host.write_zeroes(output, permit).into_answer().is_ok()
                })
            })
            .map(|guest| guest.join().unwrap())
    });
    let writes = writes.lock().unwrap();
    assert_eq!(
        (results, writes.len(), writes.first() == writes.last()),
        ([true; 2], 2, true),
        "output-stream.write-zeroes from two guests at once must write from the same zeroes, so \
         no guest has the host hold more by asking, as memory_limit bounds none of them"
    );
}

// @behavior RT-468
#[test]
fn a_file_takes_as_many_zeroes_as_its_permit_and_no_more() {
    let tmpfs = tmpfs_with("file.txt", "granted");
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::WRITE)
        .expect("file.txt must open to write")
        .handle();
    let streams = guest.host();
    let output = streams.write_via_stream(again(&file), 0).into_answer();
    let output = output.unwrap().expect("the file is writable");
    let mut write = |past: u64| {
        let permit = streams.check_write(again(&output)).into_answer();
        let permit = permit.unwrap().expect("a file permits a write");
        let result = streams.write_zeroes(again(&output), permit.saturating_add(past));
        (permit, result.into_answer().is_ok())
    };
    let (permit, whole) = write(0);
    let results = [write(1).1, write(u64::MAX).1];
    let size = guest
        .stat(Descriptor::of(&file))
        .expect("the stat must succeed")
        .size;
    let start = contents(&host(&tmpfs), "file.txt");
    assert_eq!(
        (whole, results, size, start),
        (true, [false; 2], permit, Some(vec![0; 64])),
        "output-stream.write-zeroes of all check-write permits on a file must write that many \
         zeroes, and of one more, or of any number past it, must trap and write none"
    );
}

/// How a blocking read and a blocking write of a file moving nothing, as
/// `answer` says, end within a run whose deadline is `deadline` away.
fn blocking_on_nothing(
    answer: fn() -> Result<usize, Errno>,
    deadline: Duration,
) -> [Result<bool, FatalSignal>; 2] {
    let filesystem = Wrap::new(
        tmpfs_with("file.txt", "granted"),
        Arc::new(MovesNothing(answer)),
    );
    let mut guest = Guest::new(&[root_mount(filesystem, Access::ReadWrite)]);
    let both = DescriptorFlags::READ | DescriptorFlags::WRITE;
    let file = guest
        .open("file.txt", OpenFlags::empty(), both)
        .expect("file.txt must open")
        .handle();
    let host = guest.host();
    let input = host.read_via_stream(again(&file), 0).into_answer();
    let input = input.unwrap().expect("the file is readable");
    let output = host.write_via_stream(file, 0).into_answer();
    let output = output.unwrap().expect("the file is writable");
    let to_signal = |trap: wasmtime::Error| signal_of(&trap).expect("only a signal ends the run");
    let read = run_task(Some(Instant::now() + deadline), || {
        host.blocking_read(input, 8).into_answer()
    });
    let result = run_task(Some(Instant::now() + deadline), || {
        host.blocking_write_and_flush(output, b"hello".to_vec())
            .into_answer()
    });
    [
        read.map(|answer| answer.is_ok()).map_err(to_signal),
        result.map(|answer| answer.is_ok()).map_err(to_signal),
    ]
}

// @behavior RT-462
#[test]
fn a_blocking_call_on_a_file_never_moving_a_byte_ends_at_the_deadline() {
    let answers = blocking_on_nothing(|| Err(Errno::WouldBlock), Duration::from_millis(50));
    assert_eq!(
        answers,
        [Err(FatalSignal::Deadline); 2],
        "input-stream.blocking-read and output-stream.blocking-write-and-flush of a file that \
         polls ready and answers EAGAIN each time must end the run as timed out at its deadline"
    );
}

// @behavior RT-463
#[test]
fn a_blocking_write_a_file_takes_none_of_fails() {
    let [_, result] = blocking_on_nothing(|| Ok(0), MAX_WAIT);
    assert_eq!(
        result,
        Ok(false),
        "output-stream.blocking-write-and-flush to a file taking no byte of a write must fail, \
         as Rust's write_all fails on one, rather than write again until the deadline"
    );
}

/// How many writes a file taking one byte of each is handed for one `write` of
/// five bytes made past the run's deadline.
fn writes_past_the_deadline(
    write: impl FnOnce(&mut Invocation, Resource<OutputStream>, Vec<u8>),
) -> usize {
    let hook = TakesAByte::default();
    let writes = hook.0.clone();
    let filesystem = Wrap::new(tmpfs_with("file.txt", "granted"), Arc::new(hook));
    let mut guest = Guest::new(&[root_mount(filesystem, Access::ReadWrite)]);
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::WRITE)
        .expect("file.txt must open to write")
        .handle();
    let host = guest.host();
    let output = host.write_via_stream(file, 0).into_answer();
    let output = output.unwrap().expect("the file is writable");
    let permit = host.check_write(again(&output)).into_answer();
    permit.unwrap().expect("a file permits a write");
    run_task(Some(Instant::now()), || {
        write(host, output, b"hello".to_vec());
    });
    writes.load(Ordering::SeqCst)
}

// @behavior RT-476
#[test]
fn a_write_past_the_deadline_hands_a_file_no_further_part() {
    let write_count = writes_past_the_deadline(|host, output, contents| {
        let _ = HostOutputStream::write(host, output, contents);
    });
    let flush_count = writes_past_the_deadline(|host, output, contents| {
        let _ = host.blocking_write_and_flush(output, contents);
    });
    assert_eq!(
        (write_count, flush_count),
        (1, 1),
        "output-stream.write and blocking-write-and-flush of five bytes to a file taking one at a \
         time must hand it no second part once the run is past its deadline"
    );
}

// A FIFO with no writer would hold an open that waits for one, so only
// an open refused before it waits returns at all.
// @behavior RT-127
#[cfg(unix)]
#[test]
fn a_guest_sees_a_fifo_as_one_and_cannot_open_it() {
    let host = HostDir::new("p2-granted-fifo");
    let status = std::process::Command::new("mkfifo")
        .arg(host.join("file.txt"))
        .status()
        .expect("mkfifo must run");
    assert!(status.success(), "the FIFO must be made");
    let directory = Bind::new(&host).expect("the host directory must open");
    let mut guest = Guest::new(&[grant(Arc::new(directory), Access::Read, None)]);
    let stat = guest
        .lstat("file.txt")
        .map(|stat| (stat.type_, stat.link_count));
    let result = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::READ)
        .map(drop);
    assert_eq!(
        (stat, result),
        (Ok((DescriptorType::Fifo, 1)), Err(ErrorCode::Access)),
        "stat-at of a FIFO beneath a Bind Mount through wasi:filesystem must report a FIFO \
         named once, and open-at of it must answer access"
    );
}

// Bound and never accepted, so an open reaching it would answer ENXIO rather
// than the refusal asserted here.
// @behavior RT-196
#[cfg(unix)]
#[test]
fn a_guest_sees_a_socket_as_one_and_cannot_open_it() {
    let host = HostDir::new("p2-granted-sock");
    let _socket = std::os::unix::net::UnixListener::bind(host.join("file.txt"))
        .expect("the socket must be bound");
    let directory = Bind::new(&host).expect("the host directory must open");
    let mut guest = Guest::new(&[grant(Arc::new(directory), Access::Read, None)]);
    let stat = guest.lstat("file.txt").map(|stat| stat.type_);
    let result = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::READ)
        .map(drop);
    assert_eq!(
        (stat, result),
        (Ok(DescriptorType::Socket), Err(ErrorCode::Access)),
        "stat-at of a socket beneath a Bind Mount through wasi:filesystem must report a socket, \
         and open-at of it must answer access"
    );
}

// The link points at a regular file, so only a stat that follows none
// can answer a link.
// @behavior RT-097
#[test]
fn a_stat_following_no_link_reports_the_link_itself() {
    let kinds = kinds_of_link(
        "lstat",
        |target| std::fs::write(target, "granted").expect("the host file must be written"),
        &[
            ("file.txt", PathFlags::SYMLINK_FOLLOW),
            ("file.txt", PathFlags::empty()),
        ],
    );
    assert_eq!(
        kinds,
        [
            Ok(DescriptorType::RegularFile),
            Ok(DescriptorType::SymbolicLink)
        ],
        "stat-at of a host link beneath a Bind Mount through wasi:filesystem must report the \
         file it points to when following links, and a symbolic link when following none"
    );
}

/// One Tmpfs read-write, as an invocation on each profile is handed it.
fn tmpfs_grant(tmpfs: &Arc<Tmpfs>) -> [Grant; 1] {
    [root_mount(tmpfs.clone(), Access::ReadWrite)]
}

// @behavior RT-156
#[test]
fn the_permissive_profile_sees_the_times_a_filesystem_keeps() {
    let mut guest = Guest::for_profile(Profile::Permissive, &tmpfs_grant(&Arc::new(Tmpfs::new())));
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the host clock stands past the epoch");
    assert_eq!(
        guest.write_file("file.txt", b"hello"),
        Ok(5),
        "the write must succeed"
    );
    let mtime = guest
        .lstat("file.txt")
        .expect("the stat must succeed")
        .data_modification_timestamp
        .as_ref()
        .map(seconds_and_nanoseconds);
    assert!(
        mtime >= Some((before.as_secs(), before.subsec_nanos())),
        "stat-at of a file written beneath a Mount through wasi:filesystem on the permissive \
         profile must report a modification time no earlier than the write, not {mtime:?}"
    );
}

// A Tmpfs records the host's real time, so only the profile's view turns it
// into the epoch.
// @behavior RT-157
#[test]
fn the_hermetic_profile_sees_every_time_at_the_unix_epoch() {
    let mut guest = Guest::for_profile(Profile::Hermetic, &tmpfs_grant(&Arc::new(Tmpfs::new())));
    assert_eq!(
        guest.write_file("file.txt", b"hello"),
        Ok(5),
        "the write must succeed"
    );
    let path_times = times(guest.lstat("file.txt").expect("the stat must succeed"));
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::READ)
        .expect("the file must open");
    let descriptor_times = times(guest.stat(file).expect("the stat must succeed"));
    assert_eq!(
        (path_times, descriptor_times),
        (AT_THE_EPOCH, AT_THE_EPOCH),
        "stat-at and stat of a written file through wasi:filesystem on the hermetic profile \
         must report each time as the Unix epoch"
    );
}

// @behavior RT-158
#[test]
fn a_time_another_profile_wrote_reaches_the_hermetic_profile_as_the_epoch() {
    let tmpfs = Arc::new(Tmpfs::new());
    let mut writer = Guest::for_profile(Profile::Permissive, &tmpfs_grant(&tmpfs));
    assert_eq!(
        writer.write_file("file.txt", b"hello"),
        Ok(5),
        "the write must succeed"
    );
    let mut reader = Guest::for_profile(Profile::Hermetic, &tmpfs_grant(&tmpfs));
    assert_eq!(
        times(reader.lstat("file.txt").expect("the stat must succeed")),
        AT_THE_EPOCH,
        "stat-at through wasi:filesystem on the hermetic profile, of a file the permissive \
         profile wrote into the same Tmpfs, must report each time as the Unix epoch"
    );
}

// The stat follows no link, so only the trailing `/` can make it reach
// the directory the link points at, as Linux's `lstat` does.
// @behavior RT-098
#[test]
fn a_stat_of_a_link_named_with_a_trailing_slash_reports_its_directory() {
    let kinds = kinds_of_link(
        "lstat-slash",
        |target| std::fs::create_dir(target).expect("the host directory must be created"),
        &[
            ("file.txt/", PathFlags::empty()),
            ("file.txt", PathFlags::empty()),
        ],
    );
    assert_eq!(
        kinds,
        [
            Ok(DescriptorType::Directory),
            Ok(DescriptorType::SymbolicLink)
        ],
        "stat-at following no link of a host link to a directory, named with a trailing slash, \
         beneath a Bind Mount through wasi:filesystem must report the directory, and without \
         the slash a symbolic link"
    );
}

/// What unlink-file-at and rename-at answer for the link `file.txt/` to a
/// directory beneath a read-write Bind Mount taking `policy`, and whether
/// the link stays; `name` keeps its host directory its own.
fn change_link_named_as_directory(
    name: &str,
    policy: Option<Arc<dyn for<'a> Policy<MountRequest<'a>>>>,
) -> ([Result<(), ErrorCode>; 2], bool) {
    let (host, mut guest) = mount_link(name, directory_with_key, Access::ReadWrite, policy);
    let root = guest.root();
    let answers = [
        guest.unlink_file_at(root, "file.txt/"),
        guest.rename_at(root, "file.txt/", root, "moved"),
    ];
    let kept = host.join("file.txt").symlink_metadata().is_ok();
    (answers, kept)
}

// Linux's `unlink` and `rename` both act on the link itself, which is no
// directory, so a Policy, refusing only a link a call follows, changes
// neither answer.
// @behavior RT-123
#[test]
fn a_link_named_with_a_trailing_slash_is_neither_removed_nor_moved() {
    assert_eq!(
        [
            change_link_named_as_directory("link-slash", None),
            change_link_named_as_directory("policy-link-slash", Some(Arc::new(AllowsAll))),
        ],
        [(
            [Err(ErrorCode::NotDirectory), Err(ErrorCode::NotDirectory)],
            true
        ); 2],
        "unlink-file-at and rename-at of a host link to a directory named with a trailing \
         slash, beneath a read-write Bind Mount with or without a Policy through \
         wasi:filesystem, must answer not-directory as Linux does and leave the link"
    );
}
