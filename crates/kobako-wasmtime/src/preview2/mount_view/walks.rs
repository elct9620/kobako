//! How a walk answers a trailing slash, a dot, a link, and a Policy's
//! judgment, and what an open that may create or a size or offset asks.

use kobako_runtime::security::prepare_creds;
use kobako_runtime::vfs;

use super::support::{
    ChangesNothing, FailsLookingUpDir, LinkedHost, MakesLinks, RecordsAsks, RefusesMkdir,
    RefusesTheRoot, directory_with_key, file_and_directory, host_entries, tmpfs_with, write_key,
};
use super::wrap::Wrap;
use super::*;
use crate::preview2::bindings::wasi::filesystem::types::DescriptorType;

/// Whether `path` stands in `filesystem`, as the host walks it.
fn stands(filesystem: &Arc<impl FileSystemType>, path: &str) -> bool {
    vfs::vfs_fstatat(&prepare_creds(&[], None), &host(filesystem), path, false).is_ok()
}

/// Whether an open answered a descriptor, or the code it answered instead.
fn open_result(answer: Result<Descriptor, ErrorCode>) -> Result<(), ErrorCode> {
    answer.map(drop)
}

/// A guest over `host` as a Bind Mount taking `access` and `policy`.
fn bind_guest(
    host: &HostDir,
    access: Access,
    policy: Option<Arc<dyn for<'a> Policy<MountRequest<'a>>>>,
) -> Guest {
    let directory = Arc::new(Bind::new(host).expect("the host directory must open"));
    Guest::new(&[grant(directory, access, policy)])
}

fn make_directory(target: &std::path::Path) {
    std::fs::create_dir(target).expect("the host directory must be created");
}

/// A guest over a Policy's Mount over `file_and_directory`, and the Policy.
fn guest_and_policy(access: Access) -> (Guest, Arc<RecordsAsks>) {
    let policy = Arc::new(RecordsAsks::default());
    let guest = Guest::new(&[root_mount_with_policy(
        file_and_directory(),
        access,
        policy.clone(),
    )]);
    (guest, policy)
}

fn asks(policy: &RecordsAsks) -> Vec<(String, Access)> {
    policy.0.lock().unwrap().clone()
}

// The link points at nothing, so only an unlink that follows no link
// finds it there to answer not-directory rather than no-entry.
// @behavior RT-134
#[test]
fn an_unlink_with_a_trailing_slash_answers_for_the_name_itself() {
    let host = HostDir::new("p2-granted-unlink-slash");
    std::fs::create_dir_all(host.join("dir")).expect("the host directory must be created");
    std::fs::write(host.join("file.txt"), "granted").expect("the host file must be written");
    symlink("nowhere", host.join("gone"));
    let mut guest = bind_guest(&host, Access::ReadWrite, None);
    let root = guest.root();
    let answers =
        ["dir/", "file.txt/", "gone/", "new.txt/"].map(|path| guest.unlink_file_at(root, path));
    let exists = ["dir", "file.txt", "gone"].map(|name| host.join(name).symlink_metadata().is_ok());
    assert_eq!(
        (answers, exists),
        (
            [
                Err(ErrorCode::IsDirectory),
                Err(ErrorCode::NotDirectory),
                Err(ErrorCode::NotDirectory),
                Err(ErrorCode::NoEntry)
            ],
            [true; 3]
        ),
        "unlink-file-at of a directory, a file, a link to nothing, and a missing name, each \
         named with a trailing slash beneath a read-write Bind Mount through wasi:filesystem, \
         must answer is-directory, not-directory, not-directory, and no-entry as Linux does and \
         remove nothing"
    );
}

// The opens follow no link, so only the trailing `/` can make one reach the
// directory the link points at, as Linux's `open` does.
// @behavior RT-100
#[test]
fn an_open_following_no_link_refuses_a_link_to_a_directory() {
    let (_host, mut guest) = mount_link("open-nofollow", make_directory, Access::Read, None);
    let answers = ["file.txt", "file.txt/"].map(|path| {
        open_result(guest.open_nofollow(path, OpenFlags::empty(), DescriptorFlags::READ))
    });
    assert_eq!(
        answers,
        [Err(ErrorCode::Loop), Ok(())],
        "open-at following no link of a host link to a directory beneath a Bind Mount through \
         wasi:filesystem must answer loop, and with a trailing slash open the directory"
    );
}

// The link itself is allowed; only judging where it leads refuses the key, so
// a walk that took the link's own path for the answer would hand it over.
// @behavior RT-101
#[test]
fn a_path_through_a_link_beneath_a_mount_with_a_policy_is_judged_where_it_leads() {
    let (host, mut guest) = mount_link(
        "policy-link-refused",
        directory_with_key,
        Access::ReadWrite,
        Some(Arc::new(Refuses("/target/key"))),
    );
    let root = guest.root();
    let results = [
        guest.read_file("file.txt/key").map(drop),
        guest.unlink_file_at(root, "file.txt/key"),
    ];
    let exists = host.join("target/key").exists();
    let (_host, mut guest) = mount_link(
        "policy-link-allowed",
        directory_with_key,
        Access::ReadWrite,
        Some(Arc::new(AllowsAll)),
    );
    let through_link = [
        guest.read_file("file.txt/key").map(drop),
        open_result(guest.open("file.txt", OpenFlags::empty(), DescriptorFlags::READ)),
    ];
    assert_eq!(
        (results, exists, through_link),
        ([Err(ErrorCode::Access); 2], true, [Ok(()); 2]),
        "open-at and unlink-file-at through a host link beneath a Mount with a Policy through \
         wasi:filesystem must answer what the Policy says of where the link leads, access for a \
         refused path, changing nothing, and follow it to an allowed one"
    );
}

// A Policy changes nothing of where a link may lead: one out of the Bind escapes
// it and one into itself loops, as beneath a Mount without a Policy, and an unlink
// acts on the link itself.
// @behavior RT-125
#[test]
fn a_link_out_of_a_directory_or_into_a_loop_answers_as_without_a_policy() {
    let outside = HostDir::new("p2-outside");
    write_key(&outside);
    let targets = [
        outside.to_string_lossy().into_owned(),
        format!("../{}", outside.file_name().unwrap().to_string_lossy()),
        "file.txt".to_string(),
    ];
    let answers: Vec<_> = targets
        .iter()
        .enumerate()
        .map(|(index, target)| {
            let host = HostDir::new(&format!("p2-granted-escaping-{index}"));
            symlink(target, host.join("file.txt"));
            let mut guest = bind_guest(&host, Access::ReadWrite, Some(Arc::new(AllowsAll)));
            let root = guest.root();
            let answers = [
                guest.read_file("file.txt/key").map(drop),
                guest.unlink_file_at(root, "file.txt"),
            ];
            let removed = host.join("file.txt").symlink_metadata().is_err();
            (answers, removed)
        })
        .collect();
    let exists = outside.join("key").exists();
    assert_eq!(
        (answers, exists),
        (
            vec![
                ([Err(ErrorCode::NoEntry), Ok(())], true),
                ([Err(ErrorCode::NoEntry), Ok(())], true),
                ([Err(ErrorCode::Loop), Ok(())], true),
            ],
            true
        ),
        "open-at through a host link out of a Bind, by an absolute or a relative target, \
         beneath a Mount with a Policy through wasi:filesystem must look within the guest's root \
         and leave the host file alone, into a loop answer loop, and unlink-file-at of each link \
         must remove it"
    );
}

// The Filesystem fails only the lookup of `dir`, which the open needs no answer
// from but the walk on its way does.
// @behavior RT-126
#[test]
fn a_lookup_that_fails_fails_the_call_beneath_a_policy() {
    let filesystem = Wrap::new(
        tmpfs_holding(&[("dir/file.txt", "granted")]),
        Arc::new(FailsLookingUpDir),
    );
    let mut guest = Guest::new(&[root_mount_with_policy(
        filesystem,
        Access::Read,
        Arc::new(AllowsAll),
    )]);
    assert_eq!(
        guest.read_file("dir/file.txt"),
        Err(ErrorCode::Io),
        "open-at of a file beneath a directory the Filesystem fails to look up, beneath a Mount \
         with a Policy through wasi:filesystem, must answer that failure"
    );
}

// Each path lands on what the link's target or its parent holds, so only a
// walk taking `.` and `..` from where the link led answers.
// @behavior RT-119
#[test]
fn a_step_out_of_a_link_lands_where_it_leads() {
    let (_host, mut guest) = mount_link("dot-link", directory_with_key, Access::Read, None);
    let root = guest.root();
    let kinds = [
        (PathFlags::SYMLINK_FOLLOW, "file.txt/."),
        (PathFlags::empty(), "file.txt/../file.txt"),
    ]
    .map(|(flags, path)| guest.stat_at(root, flags, path).map(|stat| stat.type_));
    assert_eq!(
        kinds,
        [
            Ok(DescriptorType::Directory),
            Ok(DescriptorType::SymbolicLink)
        ],
        "stat-at of `file.txt/.` and `file.txt/../file.txt`, where `file.txt` is a host link to \
         a directory, beneath a Bind Mount through wasi:filesystem must answer the directory it \
         leads to and the link beside it, as Linux's walk does"
    );
}

// The second `..` leaves `sub`, where `in` led, two names after the link, so
// only a walk standing where the link led reaches `sub/y` from `dir`.
// @behavior RT-119
#[test]
fn a_step_out_of_where_a_link_led_lands_beside_it() {
    let host = LinkedBeneath::new("p2-led");
    let answer = |overlay| {
        let mut guest = beneath(&host, overlay);
        let dir = guest.open_dir().expect("dir must open as a directory");
        open_result(guest.open_at(
            dir,
            PathFlags::empty(),
            "in/inner/../../sub/y",
            OpenFlags::empty(),
            DescriptorFlags::READ,
        ))
    };
    assert_eq!(
        (answer(false), answer(true)),
        (Ok(()), Ok(())),
        "an open-at through wasi:filesystem of `in/inner/../../sub/y`, where `in` is a link \
         within a directory opened beneath a Bind Mount or an Overlay's Bind Layer, must reach \
         the file beside where the link points, as Linux's walk does"
    );
}

// The Mount allows every change and has no Policy, so only the module the
// Driver was built with refuses the make.
// @behavior RT-329
#[test]
fn a_security_module_the_driver_was_built_with_judges_the_guest() {
    let tmpfs = file_and_directory();
    let mut guest = Guest::with_security(
        vec![Arc::new(RefusesMkdir)],
        &[root_mount(tmpfs.clone(), Access::ReadWrite)],
    );
    let root = guest.root();
    assert_eq!(
        (
            guest.create_directory_at(root, "new.txt/"),
            stands(&tmpfs, "new.txt")
        ),
        (Err(ErrorCode::Access), false),
        "create-directory-at beneath a Mount through wasi:filesystem, the Driver built with a \
         security module refusing it, must answer access and make nothing, as an LSM stacked at \
         boot refuses security_path_mkdir"
    );
}

// A `.` after a name resolves through it, so Linux and macOS both refuse
// `missing/.` at the missing name rather than make it.
// @behavior RT-109
#[test]
fn a_path_ending_in_a_dot_makes_nothing_where_no_directory_stands() {
    let tmpfs = file_and_directory();
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    let root = guest.root();
    let answers = [
        guest.create_directory_at(root, "missing/."),
        open_result(guest.open_nofollow("missing/.", OpenFlags::CREATE, DescriptorFlags::READ)),
    ];
    assert_eq!(
        (answers, stands(&tmpfs, "missing")),
        ([Err(ErrorCode::NoEntry); 2], false),
        "create-directory-at, and open-at with create, of missing/. beneath a Mount through \
         wasi:filesystem must answer no-entry, as Linux does, and make nothing named missing"
    );
}

// Resolving `dir/.` reaches `dir` itself, so only refusing the path as
// written keeps either call from taking `dir`.
// @behavior RT-102
#[test]
fn a_path_ending_in_a_dot_is_neither_removed_nor_moved() {
    let tmpfs = file_and_directory();
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    let root = guest.root();
    let answers = [
        guest.remove_directory_at(root, "dir/."),
        guest.remove_directory_at(root, "dir/.."),
        guest.rename_at(root, "dir/.", root, "moved"),
        guest.rename_at(root, "dir/..", root, "moved"),
        guest.remove_directory_at(root, "file.txt/.."),
        guest.rename_at(root, "file.txt/..", root, "moved"),
    ];
    assert_eq!(
        (answers, stands(&tmpfs, "dir/inner")),
        (
            [
                Err(ErrorCode::Invalid),
                Err(ErrorCode::NotEmpty),
                Err(ErrorCode::Busy),
                Err(ErrorCode::Busy),
                Err(ErrorCode::NotDirectory),
                Err(ErrorCode::NotDirectory)
            ],
            true
        ),
        "remove-directory-at of a path ending in . or .., and rename-at of one, beneath a Mount \
         through wasi:filesystem must answer invalid for . and not-empty for .. and busy, as \
         Linux does, or not-directory where a file stands before the dot, and leave the \
         directory in place"
    );
}

// The Mount only reads, so only judging a create of what already stands
// as no change lets the open through.
// @behavior RT-103
#[test]
fn a_create_of_what_already_stands_changes_nothing() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::Read)]);
    let answers = ["file.txt", "dir"].map(|path| {
        open_result(guest.open_nofollow(path, OpenFlags::CREATE, DescriptorFlags::READ))
    });
    assert_eq!(
        answers,
        [Ok(()), Err(ErrorCode::IsDirectory)],
        "open-at with create and no write of an existing file beneath a read-only Mount through \
         wasi:filesystem must open it, and of an existing directory answer is-directory, as \
         Linux does"
    );
}

// The host file only reads, so a host open asking to create, and so to
// write, would be refused where the guest asked only to read.
// @behavior RT-103
#[test]
fn a_create_of_a_host_file_that_only_reads_opens_it() {
    let host = HostDir::new("p2-granted-creat");
    let file = host.join("file.txt");
    std::fs::write(&file, "granted").expect("the host file must be written");
    let mut read_only = std::fs::metadata(&file)
        .expect("the host file must stand")
        .permissions();
    read_only.set_readonly(true);
    std::fs::set_permissions(&file, read_only).expect("the host file must become read-only");
    let answer = bind_guest(&host, Access::ReadWrite, None).open_nofollow(
        "file.txt",
        OpenFlags::CREATE,
        DescriptorFlags::READ,
    );
    assert_eq!(
        open_result(answer),
        Ok(()),
        "open-at with create and no write of a read-only host file beneath a Bind Mount through \
         wasi:filesystem must open it"
    );
}

// The link stands before the dot, so it is followed as Linux follows a
// link that is not the last name, and the dot answers as one through a
// directory does.
// @behavior RT-161
#[test]
fn a_path_ending_in_a_dot_through_a_link_is_neither_removed_nor_moved() {
    let host = LinkedHost::new("p2-dot-link");
    let mut guest = bind_guest(&host.0, Access::ReadWrite, None);
    let root = guest.root();
    let answers = [
        guest.remove_directory_at(root, "dir/."),
        guest.remove_directory_at(root, "dir/.."),
        guest.rename_at(root, "dir/.", root, "moved"),
        guest.rename_at(root, "dir/..", root, "moved"),
    ];
    assert_eq!(
        (answers, host.0.join("real/inner").is_dir()),
        (
            [
                Err(ErrorCode::Invalid),
                Err(ErrorCode::NotEmpty),
                Err(ErrorCode::Busy),
                Err(ErrorCode::Busy)
            ],
            true
        ),
        "remove-directory-at and rename-at of dir/. and dir/.., dir a host link to a directory \
         beneath a Bind Mount, through wasi:filesystem must answer invalid, not-empty, and busy, \
         as Linux does, and leave the directory"
    );
}

// The dot is the last name, which these act on rather than land on, so
// nothing of where the link points shows, and the answers are Linux's.
// @behavior RT-219
#[test]
fn a_change_naming_a_dot_through_a_link_answers_as_linux() {
    let host = LinkedHost::new("p2-dot-change");
    let mut guest = bind_guest(&host.0, Access::ReadWrite, None);
    let root = guest.root();
    assert_eq!(
        (
            guest.create_directory_at(root, "dir/."),
            guest.unlink_file_at(root, "dir/."),
            host.0.join("real/inner").is_dir()
        ),
        (Err(ErrorCode::Exist), Err(ErrorCode::IsDirectory), true),
        "create-directory-at and unlink-file-at of dir/., dir a host link to a directory beneath \
         a Bind Mount, through wasi:filesystem must answer exist and is-directory, as Linux does, \
         and leave the directory"
    );
}

// No security module is registered, so were the link followed the file would
// be made where it points, and only the exclusive create keeps that from
// happening.
// @behavior RT-220
#[test]
fn an_exclusive_create_follows_no_link_at_the_end() {
    let host = LinkedHost::new("p2-excl-link");
    let answer = bind_guest(&host.0, Access::ReadWrite, None).open(
        "gone",
        OpenFlags::CREATE | OpenFlags::EXCLUSIVE,
        DescriptorFlags::WRITE,
    );
    assert_eq!(
        (open_result(answer), host.0.join("nowhere").exists()),
        (Err(ErrorCode::Exist), false),
        "open-at following links, with create and exclusive, of a link to nothing beneath a Bind \
         Mount through wasi:filesystem must answer exist, as Linux's O_EXCL does, and make \
         nothing"
    );
}

// Linux answers the trailing slash of a create before it would follow the
// link, which points at nothing a create could make.
// @behavior RT-162
#[test]
fn a_create_through_a_trailing_slash_answers_eisdir_before_following_a_link() {
    let host = LinkedHost::new("p2-slash-link");
    let answer = bind_guest(&host.0, Access::ReadWrite, None).open_nofollow(
        "gone/",
        OpenFlags::CREATE,
        DescriptorFlags::READ,
    );
    assert_eq!(
        (open_result(answer), host.0.join("nowhere").exists()),
        (Err(ErrorCode::IsDirectory), false),
        "open-at with create of gone/, gone a host link to nothing beneath a Bind Mount, through \
         wasi:filesystem must answer is-directory, as Linux does, and make nothing"
    );
}

// A Tmpfs clamps a read past its end and tries to grow for a write or a
// size, so only the check before the Filesystem answers each as Linux does.
// @behavior RT-116
#[test]
fn an_offset_past_the_largest_signed_offset_is_invalid() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::ReadWrite)]);
    let file = guest
        .open(
            "file.txt",
            OpenFlags::empty(),
            DescriptorFlags::READ | DescriptorFlags::WRITE,
        )
        .expect("file.txt must open to read and write");
    assert_eq!(
        (
            guest.read(file, 64, 1 << 63).map(drop),
            guest.write(file, b"hello", 1 << 63).map(drop),
            guest.set_size(file, 1 << 63)
        ),
        (
            Err(ErrorCode::Invalid),
            Err(ErrorCode::Invalid),
            Err(ErrorCode::Invalid)
        ),
        "read, write, and set-size past the largest signed 64-bit offset of a Tmpfs file beneath \
         a Mount through wasi:filesystem must answer invalid, as Linux does"
    );
}

// The file is far shorter than either offset, so a read reaching the
// Filesystem answers its end; only the refusal before it answers invalid.
// @behavior RT-136
#[test]
fn a_read_whose_end_passes_the_largest_signed_offset_is_invalid() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::ReadWrite)]);
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::READ)
        .expect("file.txt must open to read");
    assert_eq!(
        (
            guest.read(file, 64, i64::MAX as u64 - 10),
            guest.read(file, 64, i64::MAX as u64 - 64),
        ),
        (Err(ErrorCode::Invalid), Ok((Vec::new(), true))),
        "read of 64 bytes from ten before the largest signed 64-bit offset of a file beneath a \
         Mount through wasi:filesystem must answer invalid as Linux does, while a read ending at \
         it answers the file's end"
    );
}

// The same file opened with the same flags, so only its Mount's access
// tells the two refusals apart.
// @behavior RT-137
#[test]
fn sizing_a_file_opened_only_to_read_answers_by_its_mount_then_as_linux_does() {
    let size = |access, flags| {
        let mut guest = Guest::new(&[root_mount(file_and_directory(), access)]);
        let file = guest
            .open("file.txt", OpenFlags::empty(), flags)
            .expect("file.txt must open");
        guest.set_size(file, 1)
    };
    assert_eq!(
        (
            size(Access::Read, DescriptorFlags::READ),
            size(Access::ReadWrite, DescriptorFlags::READ),
            size(Access::ReadWrite, DescriptorFlags::WRITE),
        ),
        (Err(ErrorCode::Invalid), Err(ErrorCode::Invalid), Ok(())),
        "set-size on a file opened only to read through wasi:filesystem must answer invalid \
         beneath a read-only and a read-write Mount, as Linux's ftruncate does, while a file \
         opened to write is sized"
    );
}

// The Mount is made read-only, so only a Mount allowing writes lets the size
// through. The Policy is asked only by the open before the call, so a size
// asking it as well adds an ask the literal list below does not hold.
// @behavior RT-139
#[test]
fn a_mount_whose_policy_decides_may_be_written() {
    let (mut guest, policy) = guest_and_policy(Access::ReadWrite);
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::WRITE)
        .expect("file.txt must open to write");
    assert_eq!(
        (guest.set_size(file, 1), asks(&policy)),
        (Ok(()), vec![("/file.txt".to_owned(), Access::ReadWrite)]),
        "through wasi:filesystem beneath a read-write Mount whose Policy allows every change, \
         set-size on a file opened to write must size it, the Policy asked only by the open"
    );
}

// Each open asks without the right to write, so only its create makes it a
// change; that is asked before the walk knows the file stands, as Linux's
// `may_o_create` is, and the open of the file then asks as a read.
// @behavior RT-146
#[test]
fn an_open_that_may_create_asks_to_make_the_file_before_it_finds_what_stands() {
    let open = |path| {
        let (mut guest, policy) = guest_and_policy(Access::ReadWrite);
        let answer =
            open_result(guest.open_nofollow(path, OpenFlags::CREATE, DescriptorFlags::READ));
        (answer, asks(&policy))
    };
    assert_eq!(
        (open("new.txt"), open("file.txt")),
        (
            (Ok(()), vec![("/new.txt".to_owned(), Access::ReadWrite)]),
            (
                Ok(()),
                vec![
                    ("/file.txt".to_owned(), Access::ReadWrite),
                    ("/file.txt".to_owned(), Access::Read),
                ]
            ),
        ),
        "open-at with create and no write of a missing path and of an existing file beneath a \
         Mount whose Policy allows every change through wasi:filesystem must ask the Policy a \
         change for each, then a read for the file, as lookup_open asks may_o_create first"
    );
}

// A Policy opening its Mount's root itself would refuse the invocation before
// the guest runs, so only a root opened before the Policy applies lets the
// read through.
// @behavior RT-290
#[test]
fn a_mount_whose_policy_refuses_its_root_still_reads_beneath_it() {
    let policy = Arc::new(RefusesTheRoot::default());
    let mut guest = Guest::new(&[root_mount_with_policy(
        file_and_directory(),
        Access::Read,
        policy.clone(),
    )]);
    let read = guest.read_file("file.txt");
    let paths = policy.0.lock().unwrap().clone();
    assert_eq!(
        (read, paths),
        (Ok(b"granted".to_vec()), vec!["/file.txt".to_owned()]),
        "open-at of a file beneath a Mount whose Policy refuses its root, through \
         wasi:filesystem, must read the file and ask the Policy only about it, as a Linux task \
         opens what it keeps before landlock_restrict_self"
    );
}

// The open asks to write a path nothing stands at, so only the lookup
// before the Mount judges it answers no-entry, as Linux does on a read-only
// mount, rather than the read-only the same open of a file answers.
// @behavior RT-147
#[test]
fn an_open_of_a_missing_path_that_makes_nothing_answers_enoent() {
    let write_new = |guest: &mut Guest| {
        open_result(guest.open_nofollow("new.txt", OpenFlags::empty(), DescriptorFlags::WRITE))
    };
    let read_only = write_new(&mut Guest::new(&[root_mount(
        file_and_directory(),
        Access::Read,
    )]));
    let (mut guest, policy) = guest_and_policy(Access::Read);
    let with_policy = write_new(&mut guest);
    assert_eq!(
        (read_only, with_policy, asks(&policy)),
        (Err(ErrorCode::NoEntry), Err(ErrorCode::NoEntry), Vec::new()),
        "open-at to write a missing path without create beneath a read-only Mount and beneath a \
         Mount with a Policy through wasi:filesystem must answer no-entry and ask the Policy \
         nothing"
    );
}

// The Mount is read-only, so an open judged before what stands at its
// path is looked up would answer read-only for both.
// @behavior RT-148
#[test]
fn what_stands_at_a_path_answers_before_a_read_only_mount_refuses() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::Read)]);
    assert_eq!(
        (
            open_result(guest.open_nofollow(
                "file.txt",
                OpenFlags::CREATE | OpenFlags::EXCLUSIVE,
                DescriptorFlags::READ
            )),
            open_result(guest.open_nofollow("dir", OpenFlags::empty(), DescriptorFlags::WRITE)),
        ),
        (Err(ErrorCode::Exist), Err(ErrorCode::IsDirectory)),
        "open-at with create and exclusive of a file, and to write a directory, beneath a \
         read-only Mount through wasi:filesystem must answer exist and is-directory, as Linux \
         does"
    );
}

// wasi-testsuite makes a file asking no right, so only an open that reads
// lets the descriptor read what it made or emptied.
// @behavior RT-303
#[test]
fn an_open_making_or_emptying_a_file_with_no_right_opens_it_to_read() {
    let tmpfs = file_and_directory();
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    let mut read_unasked = |path, open_flags| {
        let file = guest.open_nofollow(path, open_flags, DescriptorFlags::empty())?;
        guest.read(file, 64, 0)
    };
    let answers = (
        read_unasked("new.txt", OpenFlags::CREATE),
        read_unasked("file.txt", OpenFlags::TRUNCATE),
    );
    assert_eq!(
        (
            answers,
            contents(&host(&tmpfs), "new.txt"),
            contents(&host(&tmpfs), "file.txt")
        ),
        (
            (Ok((Vec::new(), true)), Ok((Vec::new(), true))),
            Some(Vec::new()),
            Some(Vec::new())
        ),
        "open-at asking neither read nor write, with create or with truncate, of a Tmpfs beneath \
         a read-write Mount through wasi:filesystem must make or empty the file and open it to \
         read, as an O_RDONLY open does"
    );
}

// The Filesystem has nothing to answer these with, so each code is the
// runtime's, the one Linux's VFS answers for a NULL in `inode_operations`.
// @behavior RT-175
#[test]
fn the_runtime_answers_for_an_operation_a_filesystem_lacks() {
    let filesystem = Arc::new(ChangesNothing(file_and_directory()));
    let mut guest = Guest::new(&[root_mount(filesystem, Access::ReadWrite)]);
    let root = guest.root();
    assert_eq!(
        (
            guest.create_directory_at(root, "new.txt"),
            open_result(guest.open_nofollow("new.txt", OpenFlags::CREATE, DescriptorFlags::READ)),
            guest.remove_directory_at(root, "dir"),
            guest.unlink_file_at(root, "file.txt"),
            guest.rename_at(root, "file.txt", root, "moved"),
        ),
        (
            Err(ErrorCode::NotPermitted),
            Err(ErrorCode::Access),
            Err(ErrorCode::NotPermitted),
            Err(ErrorCode::NotPermitted),
            Err(ErrorCode::NotPermitted)
        ),
        "create-directory-at, open-at with create, remove-directory-at, unlink-file-at, and \
         rename-at through wasi:filesystem, of a Filesystem lacking each operation, must answer \
         not-permitted, access, not-permitted, not-permitted, and not-permitted"
    );
}

// @behavior RT-188
#[test]
fn a_link_no_filesystem_makes_is_answered_by_what_stands() {
    let tmpfs = tmpfs_with("file.txt", "granted");
    let mut guest = Guest::new(&[root_mount(tmpfs.clone(), Access::ReadWrite)]);
    let root = guest.root();
    assert_eq!(
        (
            guest.link_at(root, "missing", "new"),
            guest.link_at(root, "file.txt", "file.txt"),
            guest.link_at(root, "file.txt", "new"),
            guest.symlink_at(root, "target", "file.txt"),
            guest.symlink_at(root, "target", "new"),
            host_entries(&tmpfs),
        ),
        (
            Err(ErrorCode::NoEntry),
            Err(ErrorCode::Exist),
            Err(ErrorCode::NotPermitted),
            Err(ErrorCode::Exist),
            Err(ErrorCode::NotPermitted),
            Ok(vec!["file.txt".to_string()]),
        ),
        "link-at and symlink-at through wasi:filesystem, of a Tmpfs making no links, must answer \
         no-entry for a missing source, exist for a name that stands, and otherwise \
         not-permitted, making nothing"
    );
}

// No built-in Filesystem makes a link, so only one that would shows the
// call stopped before it.
// @behavior RT-202
#[test]
fn a_link_to_an_absolute_path_is_not_made() {
    let mut guest = Guest::new(&[root_mount(Arc::new(MakesLinks), Access::ReadWrite)]);
    let root = guest.root();
    assert_eq!(
        (
            guest.symlink_at(root, "/target", "name"),
            guest.symlink_at(root, "target", "name"),
        ),
        (Err(ErrorCode::NotPermitted), Ok(())),
        "symlink-at through wasi:filesystem to an absolute target must answer not-permitted, as \
         wasi-testsuite requires, and to a relative one must reach the Filesystem"
    );
}

// The trailing `/` follows the link, so what is read stands at the
// directory, where a walk reporting the link as itself would reach the hook.
// @behavior RT-221
#[test]
fn a_trailing_slash_on_a_link_to_a_directory_reads_no_link() {
    let host = LinkedHost::new("p2-readlink-slash");
    let mut guest = bind_guest(&host.0, Access::ReadWrite, None);
    let root = guest.root();
    assert_eq!(
        (
            guest.readlink_at(root, "dir"),
            guest.readlink_at(root, "dir/")
        ),
        (Err(ErrorCode::Unsupported), Err(ErrorCode::Invalid)),
        "readlink-at through wasi:filesystem of dir, a host link to a directory beneath a Bind \
         Mount, must be refused by kobako's readlink hook, and of dir/ must answer invalid \
         before the hook is asked, as Linux follows the link first"
    );
}

// The Mount is read-only, so only a call that returns before asking the
// Mount answers success where setting a time answers read-only.
// @behavior RT-187
#[test]
fn a_call_asking_no_time_succeeds() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::Read)]);
    let root = guest.root();
    assert_eq!(
        (
            guest.touch_at(root, "missing", false),
            guest.touch(root, false),
            guest.touch(root, true),
        ),
        (Ok(()), Ok(()), Err(ErrorCode::ReadOnly)),
        "set-times-at and set-times through wasi:filesystem asking no time, of a missing path and \
         of the root of a read-only Mount, must succeed, as utimensat returns before it looks; \
         asking now of the root must answer read-only"
    );
}

// @behavior RT-289
#[test]
fn a_readlink_of_an_empty_path_answers_enoent() {
    let mut guest = Guest::new(&[root_mount(file_and_directory(), Access::ReadWrite)]);
    let root = guest.root();
    let file = guest
        .open("file.txt", OpenFlags::empty(), DescriptorFlags::READ)
        .expect("the file must open");
    assert_eq!(
        (guest.readlink_at(root, ""), guest.readlink_at(file, "")),
        (Err(ErrorCode::NoEntry), Err(ErrorCode::NoEntry)),
        "readlink-at through wasi:filesystem of an empty path, from the root or from a file, must \
         answer no-entry, as Linux's readlinkat does without AT_EMPTY_PATH"
    );
}
