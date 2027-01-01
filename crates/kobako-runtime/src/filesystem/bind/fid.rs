//! The host directories Binds keep open, each a descriptor of the host's own.
//! A dentry holds the one above it, so keeping one for every dentry would
//! spend a descriptor per level of depth, which no table of a guest's counts.
//! A directory the guest holds open keeps its own; the rest are kept up to a
//! bound the process's Binds share, the oldest let go and walked to again
//! when asked, as 9p walks to a dentry it holds no fid for.
//!
//! What is kept is only the room no one else took: a host out of descriptors
//! makes every kept directory give way before an open is tried once more, as
//! Linux's `dcache` shrinks under a full `files_stat`. Each is let go one at
//! a time and closed past the lock, so no call waits on room and none holds
//! the lock across the host.

use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use cap_std::fs::Dir;
use lru::LruCache;

use crate::Errno;
use crate::fork::ProcessLocal;
use crate::vfs::Dentry;

/// The most directories the process's Binds keep open for walks.
const MAX_CACHED_FIDS: NonZeroUsize = NonZeroUsize::new(64).expect("the bound is not zero");

/// A directory, the Bind it was walked to through, and the dentry naming it.
struct CachedFid {
    owner: usize,
    _dentry: Weak<Dentry>,
    dir: Arc<Dir>,
}

/// What the process keeps, by the address of the dentry naming each; each
/// entry holds that dentry's allocation, so no other can take its address.
/// While a call gives way, nothing more is kept.
struct CachedFids {
    lru: LruCache<usize, CachedFid>,
    yield_count: usize,
}

impl Default for CachedFids {
    fn default() -> Self {
        Self {
            lru: LruCache::unbounded(),
            yield_count: 0,
        }
    }
}

/// The directories one process keeps for walks. A forked child keeps none of
/// its parent's: it starts from its own, and never takes the parent's lock.
pub(super) struct FidCache(ProcessLocal<CachedFids>);

/// The one every Bind keeps its directories in.
pub(super) static FIDS: FidCache = FidCache::new();

fn key(dentry: &Dentry) -> usize {
    std::ptr::from_ref(dentry) as usize
}

impl FidCache {
    pub(super) const fn new() -> Self {
        Self(ProcessLocal::new())
    }

    fn with<R>(&self, f: impl FnOnce(&mut CachedFids) -> R) -> R {
        self.0
            .with(|fids| f(fids.get_or_insert_with(CachedFids::default)))
    }

    /// The directory kept for `dentry`, now the most recently asked.
    pub(super) fn get(&self, dentry: &Dentry) -> Option<Arc<Dir>> {
        self.with(|fids| fids.lru.get(&key(dentry)).map(|fid| fid.dir.clone()))
    }

    /// Keep `dir` for `dentry`, walked to through `owner`, unless the bound is
    /// reached or a call gives way; what is not kept closes at its last
    /// reference, past the lock.
    pub(super) fn put(&self, owner: &FidOwner, dentry: &Dentry, dir: &Arc<Dir>) {
        let fid = CachedFid {
            owner: owner.id(),
            _dentry: Arc::downgrade(&dentry.get()),
            dir: dir.clone(),
        };
        let spare = self.with(|fids| {
            if fids.yield_count == 0 && fids.lru.len() < MAX_CACHED_FIDS.get() {
                fids.lru.put(key(dentry), fid)
            } else {
                Some(fid)
            }
        });
        drop(spare);
    }

    /// Keep the directory for `dentry` no longer, handing it over to close
    /// past the lock.
    pub(super) fn take(&self, dentry: &Dentry) -> Option<Arc<Dir>> {
        self.with(|fids| fids.lru.pop(&key(dentry)).map(|fid| fid.dir))
    }

    /// Make room for one more, letting the oldest go when the bound is
    /// reached, so a walk's own keep never closes another's.
    pub(super) fn make_room(&self) {
        let oldest = self.with(|fids| {
            if fids.lru.len() < MAX_CACHED_FIDS.get() {
                None
            } else {
                fids.lru.pop_lru()
            }
        });
        drop(oldest);
    }

    /// Open through `open`, and when the host is out of descriptors, let
    /// every kept directory go and try once more. One still in use stays open
    /// with whoever holds it, so only the room no one uses is given back.
    pub(super) fn open<T>(&self, open: impl FnMut() -> Result<T, Errno>) -> Result<T, Errno> {
        self.open_or_give_way(open, |err| {
            matches!(
                err,
                Errno::TooManyOpenFiles | Errno::TooManyOpenFilesInSystem
            )
        })
    }

    /// As `open` does, for an open answering an error of its own that `full`
    /// tells to be the host out of descriptors.
    pub(super) fn open_or_give_way<T, E>(
        &self,
        mut open: impl FnMut() -> Result<T, E>,
        full: impl Fn(&E) -> bool,
    ) -> Result<T, E> {
        match open() {
            Err(err) if full(&err) => {
                let _guard = YieldingGuard::start(self);
                self.drop_all();
                open()
            }
            answer => answer,
        }
    }

    /// Let every kept directory go, one at a time and each closed past the
    /// lock, so a fork about to happen hands the child none of them.
    pub(super) fn drop_all(&self) {
        while let Some(fid) = self.with(|fids| fids.lru.pop_lru()) {
            drop(fid);
        }
    }

    /// Let every directory kept through `owner` go, one at a time.
    fn release(&self, owner: usize) {
        let next = || {
            self.with(|fids| {
                let entry = fids.lru.iter().find(|(_, fid)| fid.owner == owner);
                let key = entry.map(|(key, _)| *key)?;
                fids.lru.pop(&key)
            })
        };
        while let Some(fid) = next() {
            drop(fid);
        }
    }

    /// How many directories are kept.
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.with(|fids| fids.lru.len())
    }

    /// How many directories are kept through the owner `id` names, which
    /// may since have been let go.
    #[cfg(test)]
    pub(super) fn count_of(&self, id: usize) -> usize {
        self.with(|fids| fids.lru.iter().filter(|(_, fid)| fid.owner == id).count())
    }

    /// Stand in for a fork: what is kept now was kept by another process.
    #[cfg(test)]
    pub(super) fn inherit(&self) {
        self.0.inherit();
    }
}

/// A call giving way, from its first letting go until its open was tried once
/// more, however that try ends.
struct YieldingGuard<'a>(&'a FidCache);

impl<'a> YieldingGuard<'a> {
    fn start(cache: &'a FidCache) -> Self {
        cache.with(|fids| fids.yield_count += 1);
        Self(cache)
    }
}

impl Drop for YieldingGuard<'_> {
    fn drop(&mut self) {
        self.0.with(|fids| fids.yield_count -= 1);
    }
}

/// What one Bind's walks keep, let go with the last of its clones, named by
/// the address of the allocation the Bind shares it through. The Bind drops
/// its root before this, as the root is its maker's, not the cache's.
#[derive(Default)]
pub(super) struct FidOwner;

impl FidOwner {
    pub(super) fn id(&self) -> usize {
        std::ptr::from_ref(self) as usize
    }
}

impl Drop for FidOwner {
    fn drop(&mut self) {
        FIDS.release(self.id());
    }
}

/// The host directory a guest holds open on a dentry, kept on it for as long
/// as the guest holds it, as 9p keeps a fid in `d_fsdata`.
#[derive(Default)]
pub(super) struct OpenDirFid(Mutex<Weak<Dir>>);

impl OpenDirFid {
    /// The directory on `dentry`, while a guest holds it open.
    pub(super) fn get(dentry: &Dentry) -> Option<Arc<Dir>> {
        let fid = dentry.fsdata().get()?.clone().downcast::<Self>().ok()?;
        let dir = fid.0.lock().unwrap_or_else(PoisonError::into_inner);
        dir.upgrade()
    }

    /// The directory held open on `dentry` from now on: the one a guest
    /// already holds there, else `dir`. Every open of a dentry then holds
    /// one directory, so it answers for as long as any of them is held.
    pub(super) fn hold(dentry: &Dentry, dir: Arc<Dir>) -> Arc<Dir> {
        let data = dentry
            .fsdata()
            .get_or_init(|| Arc::new(Self::default()))
            .clone();
        let Ok(fid) = data.downcast::<Self>() else {
            return dir;
        };
        let mut slot = fid.0.lock().unwrap_or_else(PoisonError::into_inner);
        match slot.upgrade() {
            Some(open_dir) => open_dir,
            None => {
                *slot = Arc::downgrade(&dir);
                dir
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use cap_std::ambient_authority;

    use super::*;
    use crate::filesystem::Tmpfs;
    use crate::vfs::SuperBlock;

    /// A host directory, open as each kept one is.
    fn host_dir() -> Arc<Dir> {
        Arc::new(
            Dir::open_ambient_dir(std::env::temp_dir(), ambient_authority())
                .expect("the temporary directory must open"),
        )
    }

    /// A cache of its own holding one directory, so no other test's walks
    /// reach what this one counts.
    fn keep_one_directory(owner: &FidOwner, sb: &SuperBlock) -> (FidCache, Arc<Dentry>) {
        let cache = FidCache::new();
        let dentry = sb.dentries().alloc_pseudo();
        cache.put(owner, &dentry, &host_dir());
        (cache, dentry)
    }

    // Two opens racing each walk to a host directory of their own; whichever
    // is held second takes the first's, so closing either leaves the other
    // answering from the dentry.
    // @behavior FS-244
    #[test]
    fn every_open_of_a_directory_holds_one_host_directory() {
        let sb = SuperBlock::new(Tmpfs::new()).expect("the instance must stand");
        let dentry = sb.dentries().alloc_pseudo();
        let first = OpenDirFid::hold(&dentry, host_dir());
        let second = OpenDirFid::hold(&dentry, host_dir());
        let is_same = Arc::ptr_eq(&first, &second);
        drop(second);
        let after_one_closed = OpenDirFid::get(&dentry).is_some();
        drop(first);
        assert_eq!(
            (
                is_same,
                after_one_closed,
                OpenDirFid::get(&dentry).is_some()
            ),
            (true, true, false),
            "a Bind's directory opened twice must hold one host directory, answer while either \
             open is held, and be held no longer once both closed"
        );
    }

    // @behavior FS-217
    #[test]
    fn a_host_out_of_descriptors_makes_the_kept_directories_give_way() {
        let sb = SuperBlock::new(Tmpfs::new()).expect("the instance must stand");
        let owner = FidOwner;
        let (cache, _dentry) = keep_one_directory(&owner, &sb);
        let tries = Cell::new(0);
        let answer = cache.open(|| {
            tries.set(tries.get() + 1);
            match tries.get() {
                1 => Err(Errno::TooManyOpenFiles),
                _ => Ok(cache.len()),
            }
        });
        assert_eq!(
            (answer, tries.get()),
            (Ok(0), 2),
            "an open refused as EMFILE must let every kept directory go and try once more"
        );
    }

    // The guest's open directory holds its own host directory, as a `Bind`'s
    // open of one does, so giving way lets go of the cache's alone.
    // @behavior FS-220
    #[test]
    fn a_directory_held_open_answers_after_the_kept_ones_give_way() {
        let sb = SuperBlock::new(Tmpfs::new()).expect("the instance must stand");
        let owner = FidOwner;
        let (cache, _dentry) = keep_one_directory(&owner, &sb);
        let dentry = sb.dentries().alloc_pseudo();
        let host_dir = host_dir();
        cache.put(&owner, &dentry, &host_dir);
        let _fid = OpenDirFid::hold(&dentry, host_dir);
        let mut refused = true;
        let answer = cache.open(|| {
            if std::mem::take(&mut refused) {
                Err(Errno::TooManyOpenFiles)
            } else {
                Ok(())
            }
        });
        let lists = OpenDirFid::get(&dentry).map(|dir| dir.entries().is_ok());
        assert_eq!(
            (answer, cache.len(), lists),
            (Ok(()), 0, Some(true)),
            "a directory a guest holds open must still list once an open refused as EMFILE \
             made every kept directory give way"
        );
    }

    // @behavior FS-218
    #[test]
    fn an_open_refused_again_after_giving_way_answers_the_refusal() {
        let tries = Cell::new(0);
        let answer = FidCache::new().open(|| {
            tries.set(tries.get() + 1);
            Err::<(), _>(Errno::TooManyOpenFilesInSystem)
        });
        assert_eq!(
            (answer, tries.get()),
            (Err(Errno::TooManyOpenFilesInSystem), 2),
            "an open refused as ENFILE twice must answer ENFILE after its one more try"
        );
    }

    // @behavior FS-219
    #[test]
    fn nothing_is_kept_while_a_call_gives_way() {
        let sb = SuperBlock::new(Tmpfs::new()).expect("the instance must stand");
        let owner = FidOwner;
        let (cache, dentry) = keep_one_directory(&owner, &sb);
        let mut first = true;
        let answer = cache.open(|| {
            if std::mem::take(&mut first) {
                Err(Errno::TooManyOpenFiles)
            } else {
                cache.put(&owner, &dentry, &host_dir());
                Ok(())
            }
        });
        assert_eq!(
            (answer, cache.len()),
            (Ok(()), 0),
            "a directory kept while an open refused as EMFILE gives way must not stay kept"
        );
    }

    // @behavior FS-222
    #[test]
    fn a_forked_child_keeps_none_of_its_parents_directories() {
        let sb = SuperBlock::new(Tmpfs::new()).expect("the instance must stand");
        let owner = FidOwner;
        let (cache, dentry) = keep_one_directory(&owner, &sb);
        cache.inherit();
        assert_eq!(
            (cache.len(), cache.get(&dentry).is_none()),
            (0, true),
            "a forked child must keep none of the directories its parent kept"
        );
    }
}
