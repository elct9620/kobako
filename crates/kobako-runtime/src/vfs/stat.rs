//! Looking at what stands at a path, as Linux's `fstatat` and
//! `readlinkat` do.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use super::Errno;
use super::inode::Identity;
use super::namei::{filename_lookup, retry_estale};
use super::path::Start;
use crate::cred::Cred;
use crate::profile::Profile;

/// What a path names, as Linux's file types `FT_*` name each kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileType {
    RegFile,
    Dir,
    /// A link, as only a stat that does not follow it and a listing report one.
    Symlink,
    /// A FIFO a host holds, or a pipe of the runtime's own.
    Fifo,
    Sock,
    Blkdev,
    /// A character device a host holds, or a whiteout, as Linux makes one.
    Chrdev,
    /// What a platform names no kind for.
    Unknown,
}

/// Whether `kind` is a device, a FIFO, or a socket, as Linux's `special_file`
/// names what an open for writing takes no write access to its mount for.
pub(crate) fn special_file(kind: FileType) -> bool {
    matches!(
        kind,
        FileType::Chrdev | FileType::Blkdev | FileType::Fifo | FileType::Sock
    )
}

/// What a Filesystem reports of an entry, as Linux's `struct kstat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Kstat {
    /// What the entry is, as the `S_IFMT` bits of `mode` say; the runtime
    /// keeps no permission bits, so the kind stands alone.
    pub file_type: FileType,
    /// The length in bytes, of a directory what its Filesystem reports.
    pub size: u64,
    /// The device and inode numbers naming what the path holds, as
    /// `st_dev` and `st_ino` do. An `ino` of zero reports none, so such a
    /// directory cannot be told from one made in its place.
    pub dev: u64,
    pub ino: u64,
    /// How many names the entry has, as `st_nlink` counts; one where the
    /// Filesystem keeps no count, as Linux starts every inode.
    pub nlink: u64,
    /// When the entry was last read, written, or changed, as `st_atime`,
    /// `st_mtime`, and `st_ctime` record; `None` where the Filesystem keeps
    /// no such time.
    pub atime: Option<SystemTime>,
    pub mtime: Option<SystemTime>,
    pub ctime: Option<SystemTime>,
}

impl Kstat {
    /// What an entry is and its size, reporting no identity or time.
    pub fn new(file_type: FileType, size: u64) -> Self {
        Self {
            file_type,
            size,
            dev: 0,
            ino: 0,
            nlink: 1,
            atime: None,
            mtime: None,
            ctime: None,
        }
    }

    /// The same, naming `dev` and `ino` as what the path holds.
    pub fn with_identity(self, dev: u64, ino: u64) -> Self {
        Self { dev, ino, ..self }
    }

    /// The same, counting `nlink` names.
    pub fn with_nlink(self, nlink: u64) -> Self {
        Self { nlink, ..self }
    }

    /// The same, recording when the entry was last read, written, and changed.
    pub fn with_times(
        self,
        atime: Option<SystemTime>,
        mtime: Option<SystemTime>,
        ctime: Option<SystemTime>,
    ) -> Self {
        Self {
            atime,
            mtime,
            ctime,
            ..self
        }
    }
}

/// Take a device number for a Filesystem with none of its own, as each
/// tmpfs mount takes one through Linux's `get_anon_bdev`: no earlier call
/// returned it, and its top bit, which no host's `st_dev` sets, keeps it
/// apart from a host's.
pub fn get_anon_bdev() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    (1 << 63) | NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The inode number a file id stands for. One an inode number holds is that
/// number. A wider one, as ReFS and a `File::Stat` on Windows name a file by
/// 128 bits, is hashed into one that is never zero, as Linux's
/// `cifs_uniqueid_to_ino_t` hashes a server's id into a narrower `ino_t`, so
/// such a file keeps an identity.
pub fn fileid_to_ino(fileid: u128) -> u64 {
    /// Linux's `GOLDEN_RATIO_64`, which `hash_64` multiplies by.
    const GOLDEN_RATIO_64: u64 = 0x61C8_8646_80B5_83EB;
    let (high, low) = (
        (fileid >> 64) as u64,
        (fileid & 0xffff_ffff_ffff_ffff) as u64,
    );
    if high == 0 {
        return low;
    }
    match high.wrapping_mul(GOLDEN_RATIO_64) ^ low {
        0 => 1,
        ino => ino,
    }
}

/// What `path` beneath `start` names, as Linux's `vfs_fstatat` answers: a
/// link at its end followed where `follow` asks, and otherwise reported as
/// itself unless a trailing `/` asks for the directory it leads to, as
/// `AT_SYMLINK_NOFOLLOW` leaves one.
pub fn vfs_fstatat(
    cred: &Arc<Cred>,
    start: &impl Start,
    path: &str,
    follow: bool,
) -> Result<Kstat, Errno> {
    retry_estale(
        || filename_lookup(cred, start, path, follow),
        |nd| nd.getattr(),
    )
}

/// Where the link at `path` beneath `start` points, as Linux's `do_readlinkat`
/// asks the security hook only of a link, and answers anything else invalid.
/// It takes the name with `LOOKUP_EMPTY`, so an empty one names `start`
/// itself, and anything but a link there is not found. The caller's buffer is
/// the ABI's to judge, as only its syscall has one.
pub fn do_readlinkat(cred: &Arc<Cred>, start: &impl Start, path: &str) -> Result<String, Errno> {
    let walk = || {
        if path.is_empty() {
            Ok((start.path_init()?.dentry().clone(), Errno::NotFound))
        } else {
            Ok((
                filename_lookup(cred, start, path, false)?.path()?,
                Errno::InvalidInput,
            ))
        }
    };
    retry_estale(walk, |(target, refusal)| {
        if target.file_type()? != FileType::Symlink {
            return Err(refusal);
        }
        cred.security_inode_readlink(&target)?;
        target.get_link()
    })
}

/// `stat` as the caller `cred` is made for sees it, whichever ABI a Wasm
/// Driver encodes it into, as Linux's `cp_new_stat` reports an owner in the
/// caller's user namespace. A Filesystem records the host's real time whatever
/// the invocation writing to it runs under, so one shared across invocations
/// keeps one record; a hermetic caller sees every time at the Unix epoch,
/// where its wall clock stands, so a time a write left behind is no clock it
/// can read. A link reports no size, so nothing of where it points reaches the
/// caller, and an entry is told apart only by what `ino_of` answers, EOVERFLOW
/// where it has no number left to give.
pub fn cp_new_stat(cred: &Cred, stat: Kstat) -> Result<Kstat, Errno> {
    let ino = ino_of(cred, Identity::of(&stat))?;
    let stat = match cred.profile() {
        Profile::Permissive => stat,
        Profile::Hermetic => {
            let epoch = |time: Option<SystemTime>| time.map(|_| UNIX_EPOCH);
            stat.with_times(epoch(stat.atime), epoch(stat.mtime), epoch(stat.ctime))
        }
    };
    Ok(Kstat {
        size: match stat.file_type {
            FileType::Symlink => 0,
            _ => stat.size,
        },
        ..stat.with_identity(0, ino)
    })
}

/// The inode number the caller `cred` is made for sees for `identity`, in a
/// stat or a listing, 0 for an entry naming none. A hermetic caller sees the
/// number its `InoNamespace` hands the entry, which nothing of the process or
/// the host decides. Any other sees a hash of it under a key the process draws
/// once, so it can tell entries apart and cannot work back to a host's inode
/// number.
pub fn ino_of(cred: &Cred, identity: Option<Identity>) -> Result<u64, Errno> {
    static KEY: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    match (cred.profile(), identity) {
        (_, None) => Ok(0),
        (Profile::Hermetic, Some(identity)) => cred.ino_ns().number_of(identity),
        (Profile::Permissive, Some(identity)) => Ok(KEY.hash_one(identity)),
    }
}

/// The most inode numbers one `InoNamespace` hands out, as Linux's
/// `PID_MAX_DEFAULT` bounds the numbers a PID namespace hands its tasks.
const MAX_INOS: usize = 32_768;

/// The inode numbers one Invocation's entries are known by, each the next in the
/// order the Invocation first met it, as a PID namespace numbers its own tasks.
/// A Filesystem's device number depends on how many were made before it in the
/// process, and a host's inode number on the host, so neither reaches the
/// numbering: two runs meeting entries in one order read one numbering.
#[derive(Default)]
pub(crate) struct InoNamespace {
    numbers: Mutex<HashMap<Identity, u64>>,
}

impl InoNamespace {
    /// The number `identity` was handed, or the next one, EOVERFLOW once
    /// `MAX_INOS` are handed, as `cp_new_stat` answers an inode number the
    /// caller cannot hold.
    fn number_of(&self, identity: Identity) -> Result<u64, Errno> {
        let mut numbers = self.numbers.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(number) = numbers.get(&identity) {
            return Ok(*number);
        }
        if numbers.len() >= MAX_INOS {
            return Err(Errno::ValueTooLarge);
        }
        let number = numbers.len() as u64 + 1;
        numbers.insert(identity, number);
        Ok(number)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{FileType, Kstat, MAX_INOS, cp_new_stat, fileid_to_ino, ino_of};
    use crate::Errno;
    use crate::cred::Cred;
    use crate::profile::Profile;
    use crate::vfs::Identity;

    fn seen_by(profile: Profile, stat: Kstat) -> Kstat {
        cp_new_stat(&Cred::default().with_profile(profile), stat)
            .expect("a fresh `Cred` has every inode number left to give")
    }

    fn identity(ino: u64) -> Option<Identity> {
        Identity::from_numbers(7, ino)
    }

    // The Wasm Driver only encodes this, so another one shows the same, and a
    // guest reads a link's size and a time here or nowhere.
    // @behavior RT-173 RT-183
    #[test]
    fn a_guest_sees_no_size_for_a_link_and_only_what_its_profile_allows() {
        let reported = Kstat::new(FileType::Symlink, 42)
            .with_identity(7, 9)
            .with_times(Some(SystemTime::now()), None, None);
        let (hermetic, permissive) = (
            seen_by(Profile::Hermetic, reported),
            seen_by(Profile::Permissive, reported),
        );
        assert_eq!(
            (hermetic.size, permissive.size, hermetic.ino, hermetic.atime),
            (0, 0, 1, Some(UNIX_EPOCH)),
            "a link's stat through cp_new_stat must report no size on any profile, and on the \
             hermetic profile the first number its invocation hands out and every time at the \
             Unix epoch"
        );
        assert!(
            permissive.ino != 0 && permissive.ino != 9 && permissive.atime == reported.atime,
            "a stat through cp_new_stat on the permissive profile must hash the inode number and \
             keep the time"
        );
    }

    // A device number depends on how many Filesystems the process made before,
    // so the inode number a guest reads folds it in and the device stays out.
    // @behavior RT-283
    #[test]
    fn a_guest_sees_one_device_for_every_entry() {
        let reported = Kstat::new(FileType::RegFile, 1).with_identity(7, 9);
        assert_eq!(
            [Profile::Hermetic, Profile::Permissive].map(|profile| seen_by(profile, reported).dev),
            [0, 0],
            "the stat through cp_new_stat of an entry a Filesystem reports on device 7 must \
             report device 0 on either profile"
        );
    }

    // An unkeyed hash answers what anyone can compute from a host's numbers,
    // so the hash a guest reads must differ from it.
    // @behavior RT-194
    #[test]
    fn a_guest_cannot_compute_the_inode_number_it_reads() {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let reported = Kstat::new(FileType::RegFile, 0).with_identity(7, 9);
        let identity = Identity::of(&reported);
        let mut unkeyed = DefaultHasher::new();
        identity
            .expect("an inode number names an identity")
            .hash(&mut unkeyed);
        let permissive = Cred::default().with_profile(Profile::Permissive);
        let ino = ino_of(&permissive, identity);
        assert_eq!(
            ino,
            ino_of(&permissive, identity),
            "ino_of one identity must answer one number within a process"
        );
        let ino = ino.expect("a permissive `Cred` hashes every identity");
        assert_ne!(
            ino,
            unkeyed.finish(),
            "ino_of on the permissive profile must not answer a hash anyone can compute from the \
             device and inode numbers"
        );
    }

    // An invocation's numbering is the `Cred` it starts from, so every `Cred`
    // restricted from it numbers one entry alike, and another invocation's
    // starts again from 1.
    // @behavior RT-428
    #[test]
    fn a_hermetic_invocation_numbers_entries_in_the_order_it_meets_them() {
        let hermetic = Cred::default();
        let restricted = hermetic.with_modules(Vec::new());
        let numbers = [9, 3, 9, 5].map(|ino| ino_of(&hermetic, identity(ino)));
        assert_eq!(
            numbers,
            [Ok(1), Ok(2), Ok(1), Ok(3)],
            "a stat on the hermetic profile must give each entry the next inode number the \
             first time the invocation meets it, and that number again after"
        );
        assert_eq!(
            (
                ino_of(&restricted, identity(5)),
                ino_of(&Cred::default(), identity(5))
            ),
            (Ok(3), Ok(1)),
            "a `Cred` restricted from a hermetic one must share its numbering, and a fresh \
             invocation's must start from 1"
        );
    }

    // @behavior RT-430
    #[test]
    fn a_hermetic_invocation_past_its_last_number_answers_eoverflow_for_a_new_entry() {
        let hermetic = Cred::default();
        for ino in 1..=MAX_INOS as u64 {
            ino_of(&hermetic, identity(ino)).expect("every number up to MAX_INOS is handed out");
        }
        assert_eq!(
            (
                ino_of(&hermetic, identity(MAX_INOS as u64 + 1)),
                ino_of(&hermetic, identity(1)),
                ino_of(&hermetic, None),
            ),
            (Err(Errno::ValueTooLarge), Ok(1), Ok(0)),
            "a stat on the hermetic profile after 32,768 inode numbers were given must answer \
             EOVERFLOW for a new entry, the number of an entry already met, and 0 for none"
        );
    }

    // An id whose low half is its whole hash would answer zero, the number
    // naming no identity.
    // @behavior RT-434
    #[test]
    fn a_file_id_wider_than_an_inode_number_keeps_an_identity() {
        let wide = |high: u64, low: u64| fileid_to_ino((u128::from(high) << 64) | u128::from(low));
        let hashed_to_zero = 3_u64.wrapping_mul(0x61C8_8646_80B5_83EB);
        assert_eq!(
            (
                fileid_to_ino(0),
                fileid_to_ino(u128::from(u64::MAX)),
                wide(1, 7) == wide(1, 7),
                wide(1, 7) == wide(2, 7),
                wide(1, 7) == wide(1, 8),
                wide(1, 7) == 7,
                wide(3, hashed_to_zero),
            ),
            (0, u64::MAX, true, false, false, false, 1),
            "fileid_to_ino must answer an id 64 bits hold as itself, and a wider one as one \
             number that differs from another id's and from its own low half, and is never zero"
        );
    }

    // A guest reads the count on any ABI, so the count starts in the runtime
    // rather than in what a Wasm Driver encodes.
    // @behavior RT-193
    #[test]
    fn an_entry_whose_filesystem_keeps_no_count_is_named_once() {
        let reported = Kstat::new(FileType::RegFile, 0);
        assert_eq!(
            (
                seen_by(Profile::Hermetic, reported).nlink,
                seen_by(Profile::Permissive, reported).nlink,
                seen_by(Profile::Permissive, reported.with_nlink(3)).nlink,
            ),
            (1, 1, 3),
            "the stat through cp_new_stat of an entry reporting no count must show one name on \
             each profile, and of one reporting three must show three"
        );
    }
}
