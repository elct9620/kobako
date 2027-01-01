//! Compares the VFS and the built-in Filesystems with a real Linux: one seeded
//! sequence of calls goes through kobako and through a real tmpfs, overlayfs, or
//! directory, and each answer and the tree left behind are compared. This is
//! evidence for a change: the VFS's baseline is Linux VFS's shape, and a
//! Filesystem's is the specification.
//!
//! `linux-baseline-expected.txt` names the differences known so far, which a line
//! there does not settle. A new one fails, and so does one no sequence reaches any
//! more. `concurrent` holds calls
//! racing on one instance, and `permissions` what a Policy and another user are
//! refused. `rake crates:linux_baseline` runs this as root in a container, since
//! overlayfs needs a mount; a host that gives neither runs nothing and says so.

#![cfg(target_os = "linux")]

mod calls;
mod concurrent;
mod kobako;
mod linux;
mod permissions;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use kobako_runtime::filesystem::{Bind, Filesystem, Overlay, Tmpfs};
use kobako_runtime::mount::Access;

use calls::{Call, Rng};
use kobako::Kobako;
use linux::{Linux, missing_requirement, mount, on_tmpfs, snapshot_into, umount};

/// Every entry beneath a root, and what it shows.
pub type Snapshot = BTreeMap<String, String>;

/// The bytes of `content` that are not zero, each run after where it starts, so a
/// file with a hole shows as briefly as any.
fn nonzero_runs(content: &[u8]) -> String {
    let mut at = 0;
    let mut out = String::new();
    for run in content.split_inclusive(|byte| *byte == 0) {
        let bytes = run.strip_suffix(&[0]).unwrap_or(run);
        if !bytes.is_empty() {
            let _ = write!(out, " {at}:{:?}", String::from_utf8_lossy(bytes));
        }
        at += run.len();
    }
    out
}

/// Where each setup keeps its directories, a tmpfs in every container.
const BASE: &str = "/dev/shm/kobako-linux-baseline";

const KNOWN_DIFFERENCES: &str = include_str!("linux-baseline-expected.txt");

/// What an Overlay leaves out, turned off whatever this kernel defaults to, so
/// its answers are the ones kobako aligns with.
const OVERLAY_FEATURES_OFF: &str = "redirect_dir=off,metacopy=off,index=off,xino=off";

/// One setup runs at a time, as two sharing its directories would collide.
static SERIAL: Mutex<()> = Mutex::new(());

/// The turn a test runs in, or nothing where this host cannot run it: every
/// test here mounts, which takes root and the leave to mount. The test then
/// says what the host lacks and holds nothing.
fn turn() -> Option<MutexGuard<'static, ()>> {
    let turn = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    match missing_requirement() {
        None => Some(turn),
        Some(what) => {
            eprintln!("skipped: this host lacks {what}; run `rake crates:linux_baseline`");
            None
        }
    }
}

/// What a stat shows, the same on both sides. A directory merged from Layers
/// reports no size both sides could agree on, and a link's size is where it
/// points, which a Filesystem may report its own way.
pub fn describe(kind: &str, len: u64, nlink: u64, merged: bool) -> String {
    match (kind, merged) {
        ("dir", true) => format!("dir nlink={nlink}"),
        ("lnk", _) => "lnk".to_string(),
        _ => format!("{kind} len={len} nlink={nlink}"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Setup {
    Tmpfs,
    Overlay,
    OverlayNoUpper,
    Bind,
    ExclusiveBind,
    ReadOnlyBind,
}

impl Setup {
    fn name(self) -> &'static str {
        match self {
            Self::Tmpfs => "tmpfs",
            Self::Overlay => "overlay",
            Self::OverlayNoUpper => "overlay-no-upper",
            Self::Bind => "bind",
            Self::ExclusiveBind => "exclusive-bind",
            Self::ReadOnlyBind => "read-only-bind",
        }
    }

    fn dir(self, name: &str) -> String {
        format!("{BASE}/{}/{name}", self.name())
    }

    fn merged(self) -> bool {
        matches!(self, Self::Overlay | Self::OverlayNoUpper)
    }

    fn changes(self) -> bool {
        matches!(
            self,
            Self::Tmpfs | Self::Overlay | Self::Bind | Self::ExclusiveBind
        )
    }

    /// What a sequence walks. A Tmpfs holds no links.
    fn paths(self) -> Vec<String> {
        let mut paths: Vec<String> = [
            "", "a", "b", "c", "d", "e", "m", "d/f", "d/g", "d/e", "d/e/h", "m/s", "m/x", "a/",
            "b/", "d/", "d/.", "d/..", "d/../a", ".", "a/b", "b/c", "d/e/..",
        ]
        .map(str::to_string)
        .to_vec();
        paths.push("x/".repeat(2048));
        paths.push("N".repeat(256));
        paths.push(format!("d/{}", "N".repeat(256)));
        paths.push("M".repeat(255));
        paths.extend(
            [
                "d/f/", "d/f/.", "d/f/..", "a/..", "./a", "d//f", "d/./f", "./", "d/e/../f", "d/e/",
            ]
            .map(str::to_string),
        );
        if self != Self::Tmpfs {
            paths.extend(["h1", "h2", "l", "l/", "n", "n/f", "n/", "g", "g/"].map(str::to_string));
            paths.extend(["l/x", "n/..", "n/../a", "n/e", "g/x", "n/e/.."].map(str::to_string));
        }
        paths
    }

    /// Lay out what a run starts from. What only one side keeps beneath the
    /// other's view is laid out once, as nothing a run does reaches a lower Layer.
    fn prepare(self) {
        let _ = fs::remove_dir_all(format!("{BASE}/{}", self.name()));
        fs::create_dir_all(format!("{BASE}/{}", self.name())).expect("the setup's directory");
        if self.merged() {
            seed_directory(&self.dir("kobako-lower"));
            seed_directory(&self.dir("linux-lower"));
        }
        if self == Self::OverlayNoUpper {
            for side in ["kobako-second", "linux-second"] {
                let dir = self.dir(side);
                fs::create_dir_all(format!("{dir}/m/y")).expect("the Layer's directory");
                fs::create_dir_all(format!("{dir}/z")).expect("the Layer's directory");
                fs::write(format!("{dir}/m/x"), "hidden").expect("the Layer's file");
                fs::write(format!("{dir}/b"), "low").expect("the Layer's file");
            }
        }
    }

    fn start(self) -> (Kobako, Linux) {
        match self {
            Self::Tmpfs => {
                let filesystem = Filesystem::new(Tmpfs::new()).expect("the instance must stand");
                let mut kobako = Kobako::new(filesystem, Access::ReadWrite, false);
                let root = self.dir("linux");
                let _ = fs::remove_dir_all(&root);
                fs::create_dir_all(&root).expect("the tmpfs directory");
                let mut linux = Linux::new(&root, false);
                for call in tmpfs_seed() {
                    kobako.run(&call);
                    linux.run(&call);
                }
                (kobako, linux)
            }
            Self::Bind | Self::ExclusiveBind | Self::ReadOnlyBind => {
                let (kobako_dir, linux_dir) = (self.dir("kobako"), self.dir("linux"));
                let linux_root = self.dir("linux-mount");
                if self == Self::ReadOnlyBind {
                    umount(&linux_root);
                }
                seed_directory(&kobako_dir);
                seed_directory(&linux_dir);
                let bind = bind(&kobako_dir).with_exclusive(self == Self::ExclusiveBind);
                let filesystem = Filesystem::new(bind).expect("the instance must stand");
                let access = match self {
                    Self::ReadOnlyBind => Access::Read,
                    _ => Access::ReadWrite,
                };
                let kobako = Kobako::new(filesystem, access, false);
                if self != Self::ReadOnlyBind {
                    return (kobako, Linux::new(&linux_dir, false));
                }
                fs::create_dir_all(&linux_root).expect("the mount point");
                mount(&linux_dir, &linux_root, None, libc::MS_BIND, None);
                mount(
                    &linux_dir,
                    &linux_root,
                    None,
                    libc::MS_BIND | libc::MS_REMOUNT | libc::MS_RDONLY,
                    None,
                );
                (kobako, Linux::new(&linux_root, false))
            }
            Self::Overlay | Self::OverlayNoUpper => self.start_overlay(),
        }
    }

    fn start_overlay(self) -> (Kobako, Linux) {
        let root = self.dir("linux-merged");
        umount(&root);
        fs::create_dir_all(&root).expect("the mount point");
        let lower =
            Filesystem::new(bind(&self.dir("kobako-lower"))).expect("the instance must stand");
        let (overlay, data) = if self == Self::Overlay {
            let (upper, work) = (self.dir("linux-upper"), self.dir("linux-work"));
            for dir in [&upper, &work] {
                let _ = fs::remove_dir_all(dir);
                fs::create_dir_all(dir).expect("the overlayfs directory");
            }
            let upper_tmpfs = Filesystem::new(Tmpfs::new()).expect("the instance must stand");
            (
                Overlay::new(vec![lower], Some(upper_tmpfs)),
                format!(
                    "lowerdir={},upperdir={upper},workdir={work},{OVERLAY_FEATURES_OFF}",
                    self.dir("linux-lower")
                ),
            )
        } else {
            let second =
                Filesystem::new(bind(&self.dir("kobako-second"))).expect("the instance must stand");
            (
                Overlay::new(vec![lower, second], None),
                format!(
                    "lowerdir={}:{}",
                    self.dir("linux-lower"),
                    self.dir("linux-second")
                ),
            )
        };
        let overlay = overlay.unwrap_or_else(|error| panic!("the Overlay must stack: {error:?}"));
        mount("overlay", &root, Some("overlay"), 0, Some(&data));
        let filesystem = Filesystem::new(overlay).expect("the instance must stand");
        (
            Kobako::new(filesystem, Access::ReadWrite, true),
            Linux::new(&root, true),
        )
    }

    /// Let go of what a finished run left mounted, and hold a lower Layer to
    /// what it started as, as neither side's run may reach one.
    fn finish(self) {
        match self {
            Self::Overlay | Self::OverlayNoUpper => {
                umount(&self.dir("linux-merged"));
                let snapshot = |side: &str| {
                    let mut out = Snapshot::new();
                    snapshot_into(Path::new(&self.dir(side)), "", false, &mut out);
                    out
                };
                assert_eq!(
                    snapshot("kobako-lower"),
                    snapshot("linux-lower"),
                    "a sequence through an Overlay must leave its lower Layer as overlayfs leaves \
                     its own"
                );
            }
            Self::ReadOnlyBind => umount(&self.dir("linux-mount")),
            _ => {}
        }
    }
}

fn bind(dir: &str) -> Bind {
    Bind::new(dir).unwrap_or_else(|error| panic!("{dir} must bind: {error}"))
}

/// A directory holding what a walk meets: files, hard links, directories, and
/// links to a file, to a directory, and to nothing.
fn seed_directory(dir: &str) {
    let _ = fs::remove_dir_all(dir);
    for sub in ["d/e", "m/s"] {
        fs::create_dir_all(format!("{dir}/{sub}")).expect("the seeded directory");
    }
    for (file, content) in [
        ("a", "hello"),
        ("d/f", "inner"),
        ("m/x", "x"),
        ("h1", "hard"),
    ] {
        fs::write(format!("{dir}/{file}"), content).expect("the seeded file");
    }
    fs::hard_link(format!("{dir}/h1"), format!("{dir}/h2")).expect("the seeded hard link");
    for (target, name) in [("a", "l"), ("d", "n"), ("nowhere", "g")] {
        symlink(target, format!("{dir}/{name}")).expect("the seeded link");
    }
}

/// The same tree on a Tmpfs, which takes no seeded directory of the host's.
fn tmpfs_seed() -> Vec<Call> {
    let file = |path: &str, slot| {
        Call::Open(calls::Open {
            path: path.to_string(),
            read: true,
            write: true,
            create: true,
            slot,
            ..calls::Open::default()
        })
    };
    let mkdir = |path: &str| Call::Mkdir(None, path.to_string());
    vec![
        file("a", 0),
        Call::Write(0, 4),
        Call::Close(0),
        mkdir("d"),
        mkdir("d/e"),
        file("d/f", 0),
        Call::Write(0, 2),
        Call::Close(0),
        mkdir("m"),
        mkdir("m/s"),
    ]
}

/// A way one setup differs, by the shortest sequence that reaches it.
struct Difference {
    calls: Vec<Call>,
    detail: String,
}

fn class(call: &Call, kobako: &str, linux: &str) -> String {
    let brief = |answer: &str| {
        let answer = answer.split(':').next().unwrap_or(answer);
        answer.split(" len=").next().unwrap_or(answer).to_string()
    };
    // What a move starts from decides what a difference waives: a link of a lower
    // Layer is kept apart from any other entry refusing to move.
    let subject = match call {
        Call::Rename(_, from, _) => format!(" from={}", from.split('/').next().unwrap_or(from)),
        Call::Seek(_, _, calls::DATA) => " whence=data".to_string(),
        _ => String::new(),
    };
    format!(
        "{}{subject} kobako={} linux={}",
        call.kind(),
        brief(kobako),
        brief(linux)
    )
}

fn note(
    differences: &mut BTreeMap<String, Difference>,
    class: String,
    calls: &[Call],
    detail: String,
) {
    let difference = differences.entry(class).or_insert_with(|| Difference {
        calls: calls.to_vec(),
        detail: detail.clone(),
    });
    if calls.len() < difference.calls.len() {
        difference.calls = calls.to_vec();
        difference.detail = detail;
    }
}

/// Fail unless what `differences` holds is what the expected file names for `name`.
fn assert_named(name: &str, differences: &BTreeMap<String, Difference>) {
    let expected: BTreeSet<String> = KNOWN_DIFFERENCES
        .lines()
        .filter_map(|line| line.split('#').next())
        .filter_map(|line| line.trim().strip_prefix(name))
        .filter_map(|line| line.strip_prefix(' '))
        .map(|line| line.trim().to_string())
        .collect();
    let new: Vec<String> = differences
        .iter()
        .filter(|(class, _)| !expected.contains(*class))
        .map(|(class, difference)| {
            let calls: Vec<String> = difference
                .calls
                .iter()
                .map(|call| format!("    {call:?}"))
                .collect();
            format!(
                "{name} {class}\n  {}\n{}",
                difference.detail,
                calls.join("\n")
            )
        })
        .collect();
    let stale: Vec<&String> = expected
        .iter()
        .filter(|class| !differences.contains_key(*class))
        .collect();
    assert!(
        new.is_empty() && stale.is_empty(),
        "{name} must answer as Linux does, apart from what linux-baseline-expected.txt names.\nNew \
         differences:\n{}\nNamed but not reached:\n{stale:?}",
        new.join("\n")
    );
}

/// Fail unless what `differences` holds is what the expected file names for `setup`,
/// and unless every kind of call this setup can answer ever succeeded.
fn assert_holds(
    setup: Setup,
    differences: &BTreeMap<String, Difference>,
    ok_kinds: &BTreeSet<String>,
) {
    assert_named(setup.name(), differences);
    let mut kinds = vec![
        "Open", "Close", "Read", "Pread", "Seek", "Fstat", "Fsync", "Readdir", "Stat",
    ];
    if setup.changes() {
        kinds.extend([
            "Write", "Pwrite", "Truncate", "Mkdir", "Rmdir", "Unlink", "Rename",
        ]);
    }
    let missing: Vec<_> = kinds
        .into_iter()
        .filter(|kind| !ok_kinds.contains(*kind))
        .collect();
    assert!(
        missing.is_empty(),
        "{}: no sequence ever made {missing:?} succeed, so agreeing on them shows nothing",
        setup.name()
    );
}

/// Hold `setup` to Linux over `runs` sequences of at most `longest` calls.
fn holds(setup: Setup, runs: u64, longest: u64) {
    let paths = setup.paths();
    let Some((differences, ok_kinds)) = compare(setup, runs, |rng| {
        let length = 1 + rng.random_below(longest);
        (0..length).map(|_| rng.call(&paths)).collect()
    }) else {
        return;
    };
    assert_holds(setup, &differences, &ok_kinds);
}

/// Hold one file of `setup`, holes and all, to Linux.
fn holds_sparse(setup: Setup) {
    let Some((differences, _)) = compare(setup, 8_000, |rng| rng.sparse_sequence("a", 12)) else {
        return;
    };
    assert_named(&format!("{}-sparse", setup.name()), &differences);
}

/// Run `runs` sequences `draw` makes through `setup` and through Linux, answering
/// each way they differ and each kind of call that succeeded, or nothing where this
/// host cannot run it.
fn compare(
    setup: Setup,
    runs: u64,
    draw: impl Fn(&mut Rng) -> Vec<Call>,
) -> Option<(BTreeMap<String, Difference>, BTreeSet<String>)> {
    let _turn = turn()?;
    assert!(
        on_tmpfs("/dev/shm"),
        "/dev/shm must be a tmpfs, whose answers a Tmpfs is held to; run this through `rake \
         crates:linux_baseline`"
    );
    setup.prepare();
    let mut differences = BTreeMap::new();
    let mut ok_kinds = BTreeSet::new();
    for seed in 1..=runs {
        let mut rng = Rng::new(seed);
        let sequence = draw(&mut rng);
        let (mut kobako, mut linux) = setup.start();
        let mut agreed = true;
        for (at, call) in sequence.iter().enumerate() {
            let (theirs, ours) = (linux.run(call), kobako.run(call));
            if ours != theirs {
                let detail = format!("kobako={ours} linux={theirs}");
                note(
                    &mut differences,
                    class(call, &ours, &theirs),
                    &sequence[..=at],
                    detail,
                );
                agreed = false;
                break;
            }
            if ours.starts_with("ok") || ours.contains("len=") || ours == "dir" {
                ok_kinds.insert(call.kind().to_string());
            }
        }
        if agreed {
            let (ours, theirs) = (kobako.snapshot(), linux.snapshot());
            if let Some(path) = ours
                .keys()
                .chain(theirs.keys())
                .find(|path| ours.get(*path) != theirs.get(*path))
            {
                let detail = format!(
                    "{path}: kobako={:?} linux={:?}",
                    ours.get(path),
                    theirs.get(path)
                );
                note(&mut differences, "Tree".to_string(), &sequence, detail);
            }
        }
        drop((kobako, linux));
        setup.finish();
    }
    Some((differences, ok_kinds))
}

/// Hold `setup` to Linux over `rounds` of racing sequences of at most `longest`
/// calls each.
fn holds_racing(setup: Setup, rounds: u64, longest: u64) {
    let Some(_turn) = turn() else { return };
    setup.prepare();
    let mut report = concurrent::Report::default();
    for seed in 1..=rounds {
        let (kobako, linux) = setup.start();
        let kobako: Vec<Kobako> = (0..concurrent::THREADS).map(|_| kobako.another()).collect();
        let linux: Vec<Linux> = (0..concurrent::THREADS).map(|_| linux.another()).collect();
        drop(concurrent::round(seed, longest, kobako, linux, &mut report));
        setup.finish();
    }
    assert!(
        report.broken_by_linux.is_empty(),
        "{}: Linux itself broke a rule racing calls are held to, so the rule is wrong: {:#?}",
        setup.name(),
        report.broken_by_linux
    );
    let answers: Vec<_> = report.kobako.difference(&report.linux).collect();
    assert!(
        answers.is_empty() && report.broken_by_kobako.is_empty(),
        "{} racing on one instance must answer only what Linux answers and leave what any \
         interleaving leaves.\nAnswers Linux never gave: {answers:#?}\nBroken at rest: {:#?}",
        setup.name(),
        report.broken_by_kobako
    );
}

#[test]
fn a_tmpfs_answers_as_a_tmpfs_of_linux() {
    holds(Setup::Tmpfs, 40_000, 30);
}

#[test]
fn a_sparse_file_of_a_tmpfs_answers_as_one_of_linux() {
    holds_sparse(Setup::Tmpfs);
}

#[test]
fn a_sparse_file_of_an_overlay_answers_as_one_of_overlayfs() {
    holds_sparse(Setup::Overlay);
}

#[test]
fn an_overlay_answers_as_overlayfs() {
    holds(Setup::Overlay, 8_000, 30);
}

#[test]
fn an_overlay_without_an_upper_answers_as_overlayfs() {
    holds(Setup::OverlayNoUpper, 8_000, 20);
}

#[test]
fn a_bind_answers_as_the_directory_it_binds() {
    holds(Setup::Bind, 15_000, 30);
}

#[test]
fn an_exclusive_bind_answers_as_the_directory_it_binds() {
    holds(Setup::ExclusiveBind, 15_000, 30);
}

#[test]
fn a_read_only_bind_answers_as_a_read_only_mount() {
    holds(Setup::ReadOnlyBind, 6_000, 15);
}

#[test]
fn calls_racing_on_a_tmpfs_answer_as_linux() {
    holds_racing(Setup::Tmpfs, 30_000, 40);
}

#[test]
fn calls_racing_on_an_overlay_answer_as_overlayfs() {
    holds_racing(Setup::Overlay, 30_000, 40);
}

#[test]
fn calls_racing_on_a_bind_answer_as_linux() {
    holds_racing(Setup::Bind, 30_000, 40);
}
