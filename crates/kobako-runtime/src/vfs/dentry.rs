//! The names of one Filesystem a walk has reached, each kept by the
//! directory above it and its name there while something holds it, as
//! Linux's dentries are: a directory moved through the VFS takes every one
//! beneath it along, and one removed or replaced through it is dead. A name
//! found standing stays for the next walk, as Linux's dcache keeps it, up to a
//! bound; the walk asks `revalidate` before trusting it, so what changed behind
//! the runtime's back is found again.

use crate::sched::TaskId;
use std::any::Any;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use lru::LruCache;

use super::file::FileOperations;
use super::inode::{Identity, Inode, InodeOperations, Lookup};
use super::namei::d_alloc_parallel;
use super::{Errno, FileType, Kstat, OpenHow, SuperBlock};
use crate::hashtable::Hashtable;
use crate::locking::RwSemaphoreGuard;
use crate::locking::seqlock::SeqLock;
use crate::sched;
use crate::wait::{self, WaitQueueHead};

/// What a Filesystem answers about a name rather than an entry, as Linux's
/// `dentry_operations`: a name may stand for nothing, so no inode can answer
/// for it.
pub trait DentryOperations: Send + Sync {
    /// Whether `dentry`, a name the runtime still holds in `dir`, names what
    /// it recorded, as `d_revalidate` answers; `false` has the runtime drop
    /// it and take the name afresh.
    fn revalidate(&self, dir: &dyn InodeOperations, dentry: &Dentry) -> Result<bool, Errno>;

    /// Whether `dentry`, held by a Filesystem standing on this one rather than
    /// found by a walk, still names what it recorded, as `d_weak_revalidate`
    /// answers for a dentry no lookup acquired. It answers as `revalidate`
    /// unless that one refuses a walk a dentry that still holds.
    fn weak_revalidate(&self, dir: &dyn InodeOperations, dentry: &Dentry) -> Result<bool, Errno> {
        self.revalidate(dir, dentry)
    }

    /// Whether `dentry` goes once nothing holds it, rather than stay for the
    /// next walk, as `d_delete` answers. A name whose `revalidate` cannot tell
    /// a change must answer `true`, since it would be trusted when reached again.
    fn delete(&self, _dentry: &Dentry) -> bool {
        false
    }
}

/// The most names a Filesystem keeps that nothing holds.
const MAX_CACHED_DENTRIES: NonZeroUsize = NonZeroUsize::new(1024).expect("the bound is not zero");

/// One name of a Filesystem, and where it stands now. Only the VFS makes
/// one, so a Filesystem reads the name a call is about from it.
pub struct Dentry {
    state: Mutex<State>,
    /// This dentry, for whoever is handed it to keep, as Linux's `dget`
    /// takes a reference to any dentry it is handed.
    this: Weak<Dentry>,
    /// The tables of its Filesystem instance a walk finds it in, as `d_sb`
    /// reaches the instance a dentry belongs to.
    hashtables: Arc<Hashtables>,
    /// What the Filesystem keeps on the name, set once, as Linux's
    /// `d_fsdata` holds a filesystem's own state for a dentry.
    fsdata: OnceLock<Arc<dyn Any + Send + Sync>>,
    /// What answers about this name, as `d_alloc` copies `__s_d_op` from the
    /// super block.
    ops: Option<Arc<dyn DentryOperations>>,
    /// Wakes the walks waiting while another looks this name up, as Linux's
    /// `d_wait_lookup` waits for `DCACHE_PAR_LOOKUP` to clear.
    wait: Arc<WaitQueueHead>,
    /// How many mount namespaces stand a mount on it, as Linux's
    /// `DCACHE_MOUNTED` marks a mount point while any mount stands there.
    mounts: AtomicUsize,
}

/// Where a walk asking for a lookup stands, as `d_alloc_parallel` answers.
enum InLookup {
    /// A lookup already answered for the name.
    Answered,
    /// This walk asks, and ends the lookup once answered.
    Begun,
    /// This walk's own lookup of the name is under way, and asks again within it.
    Within,
}

struct State {
    /// The directory above, `None` where the dentry is a root, which stands as
    /// its own parent, as Linux's `d_parent == self`, held without a cycle.
    parent: Option<Arc<Dentry>>,
    name: String,
    /// What the name stands for once a lookup found it, `None` while the
    /// dentry is negative.
    inode: Option<Arc<Inode>>,
    /// Where the lookup of the name stands, so a negative dentry says nothing
    /// stands there rather than that nobody asked.
    lookup_state: LookupState,
    /// Whether a walk finds it by its name, as Linux's `d_hash` links it into
    /// `dentry_hashtable`; one still in lookup, or let go of, is not.
    hashed: bool,
}

/// Where the lookup of a name stands, as `DCACHE_PAR_LOOKUP` marks a dentry a
/// walk is asking its Filesystem about and `d_add` ends that.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LookupState {
    /// No lookup answered for the name: none asked yet, or the one that did
    /// ended without an answer here, as `d_lookup_done` leaves a dentry.
    Unasked,
    /// In lookup for the walk that made the dentry, which has yet to ask, as
    /// `d_alloc_parallel` marks the dentry it makes.
    Allocated(TaskId),
    /// The walk asking the Filesystem what stands here, while it asks.
    Asking(TaskId),
    /// A lookup answered for the name, or a call made what stands there.
    Answered,
}

impl Dentry {
    fn new(
        parent: Option<Arc<Dentry>>,
        name: &str,
        ops: Option<Arc<dyn DentryOperations>>,
        hashtables: &Arc<Hashtables>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            state: Mutex::new(State {
                parent,
                name: name.to_string(),
                inode: None,
                lookup_state: LookupState::Unasked,
                hashed: false,
            }),
            this: this.clone(),
            hashtables: hashtables.clone(),
            fsdata: OnceLock::new(),
            ops,
            wait: Arc::default(),
            mounts: AtomicUsize::new(0),
        })
    }

    /// A mount stands on it from now on, as Linux's `d_set_mounted`.
    pub(crate) fn d_set_mounted(&self) {
        self.mounts.fetch_add(1, Ordering::SeqCst);
    }

    /// A mount standing on it is gone, as `unpin_mountpoint` lets go of it and
    /// `maybe_free_mountpoint` clears `DCACHE_MOUNTED` once the last one goes.
    pub(crate) fn unpin_mountpoint(&self) {
        self.mounts.fetch_sub(1, Ordering::SeqCst);
    }

    /// Whether a mount stands on it, as Linux's `d_mountpoint`.
    pub(crate) fn d_mountpoint(&self) -> bool {
        self.mounts.load(Ordering::SeqCst) > 0
    }

    /// What answers about this name, the same for every dentry of one
    /// Filesystem.
    pub fn ops(&self) -> Option<&Arc<dyn DentryOperations>> {
        self.ops.as_ref()
    }

    /// The directory above, this dentry itself at a root, as Linux's
    /// `dget_parent` takes it.
    pub(crate) fn parent(&self) -> Arc<Dentry> {
        self.parent_and_name().0
    }

    /// Whether this dentry is a root, standing as its own parent, as Linux's
    /// `IS_ROOT` answers.
    pub(crate) fn is_root(&self) -> bool {
        self.state().parent.is_none()
    }

    /// The directory above and the name there, read together, so a move
    /// landing meanwhile cannot pair one's parent with the other's name, as 9p
    /// holds `rename_sem` to read both.
    pub(crate) fn parent_and_name(&self) -> (Arc<Dentry>, String) {
        let state = self.state();
        let parent = state.parent.clone().unwrap_or_else(|| self.get());
        (parent, state.name.clone())
    }

    /// This dentry, kept for as long as the caller holds it, as Linux's
    /// `dget` does.
    pub(crate) fn get(&self) -> Arc<Dentry> {
        self.this
            .upgrade()
            .expect("a dentry handed out is held by whoever handed it")
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The name in the directory above, empty for the root.
    pub fn name(&self) -> String {
        self.state().name.clone()
    }

    /// Where this name stands now beneath the Filesystem's root, from a
    /// leading `/` that alone names the root, as Linux's `dentry_path_raw`
    /// answers.
    pub fn path_raw(&self) -> String {
        format!("/{}", self.names().join("/"))
    }

    /// Each name from the Filesystem's root down to this directory, as Linux's
    /// `__dentry_path` walks up until `IS_ROOT`.
    fn names(&self) -> Vec<String> {
        self.rename_lock().read(|| {
            let mut names = Vec::new();
            let mut at = self.get();
            while !at.is_root() {
                let (parent, name) = at.parent_and_name();
                names.push(name);
                at = parent;
            }
            names.reverse();
            names
        })
    }

    /// Hold the directory this names shared, as
    /// `inode_lock_shared(d_inode(dentry))`.
    pub(crate) fn inode_lock_shared(&self) -> Result<RwSemaphoreGuard, Errno> {
        self.inode().ok_or(Errno::NotFound)?.lock_shared()
    }

    /// Hold the directory this names exclusive, as
    /// `inode_lock(d_inode(dentry))`.
    pub(crate) fn inode_lock(&self) -> Result<RwSemaphoreGuard, Errno> {
        self.inode().ok_or(Errno::NotFound)?.lock()
    }

    /// Whether the directory this names was removed or replaced, as
    /// `IS_DEADDIR(d_inode(dentry))`.
    pub(crate) fn is_deaddir(&self) -> bool {
        self.inode().is_some_and(|inode| inode.is_deaddir())
    }

    /// Mark the directory this names removed or replaced.
    pub(super) fn mark_dead(&self) {
        if let Some(inode) = self.inode() {
            inode.mark_dead();
        }
    }

    /// What the name stands for, `None` while the dentry is negative, as
    /// Linux's `d_inode` reads it.
    pub fn inode(&self) -> Option<Arc<Inode>> {
        self.state().inode.clone()
    }

    /// What answers for the entry this names, as `d_inode(dentry)->i_op`.
    pub(crate) fn inode_ops(&self) -> Result<Arc<dyn InodeOperations>, Errno> {
        match self.inode() {
            Some(inode) => Ok(inode.ops().clone()),
            None => Err(Errno::NotFound),
        }
    }

    /// Record `inode` as what the name stands for, `None` where nothing
    /// does, as a Filesystem's lookup hands Linux's `d_add` what it found.
    /// A dentry already naming something keeps it, as Linux instantiates a
    /// dentry once, so a later lookup never hides a change `d_revalidate`
    /// must see.
    pub fn add(&self, inode: Option<Arc<Inode>>) {
        match inode {
            Some(inode) => self.hashtables.iget5_locked(inode).add_hashed(self),
            None => self.rehash(),
        }
    }

    /// End the lookup of this name with an answer, and let a walk find it by
    /// its name from now on, waking every walk waiting on it, as Linux's
    /// `__d_add` takes it out of `in_lookup_hashtable` and `__d_rehash`es it.
    pub(super) fn rehash(&self) {
        {
            let mut table = self.hashtables.dentry_hashtable();
            let mut in_lookup = self.hashtables.in_lookup_hashtable();
            let (parent, name) = self.parent_and_name();
            let at = key(&parent, &name);
            let this = self.get();
            if in_lookup
                .get(&at)
                .is_some_and(|dentry| Arc::ptr_eq(&dentry, &this))
            {
                in_lookup.remove(&at);
            }
            let mut state = self.state();
            state.lookup_state = LookupState::Answered;
            if !state.hashed {
                table.insert(at, &this);
                state.hashed = true;
            }
        }
        self.wait.wake_up();
    }

    /// Whether a walk finds this dentry by its name, as Linux's `!d_unhashed`
    /// answers.
    pub(super) fn hashed(&self) -> bool {
        self.state().hashed
    }

    /// Record `inode` on this dentry, which no walk finds by a name, as
    /// `d_instantiate` hangs a root or a pseudo dentry on `i_dentry` under
    /// `i_lock`.
    pub(crate) fn instantiate(&self, inode: Arc<Inode>) {
        let owner = Arc::clone(&inode);
        let mut i_dentry = owner.dentry();
        self.__instantiate(inode, &mut i_dentry);
    }

    /// Record `inode` here unless the dentry already names something, a
    /// directory's `i_dentry` being this one from then on, as
    /// `__d_instantiate` hangs the dentry there. The caller holds the inode's
    /// lock on it.
    pub(super) fn __instantiate(&self, inode: Arc<Inode>, i_dentry: &mut Weak<Dentry>) {
        let mut state = self.state();
        if state.inode.is_none() {
            if inode.file_type() == FileType::Dir {
                *i_dentry = self.this.clone();
            }
            state.inode = Some(inode);
        }
    }

    /// What the Filesystem keeps on the name, set once, as Linux's
    /// `d_fsdata` holds a filesystem's own state for a dentry.
    pub fn fsdata(&self) -> &OnceLock<Arc<dyn Any + Send + Sync>> {
        &self.fsdata
    }

    /// Whether this goes once nothing holds it, as `d_delete` answers; a name
    /// no one answers for stays.
    pub(crate) fn goes_when_unused(&self) -> bool {
        self.ops.as_ref().is_some_and(|ops| ops.delete(self))
    }

    /// Whether both names stand for one entry, as hard links do, which Linux's
    /// `vfs_rename` answers as having nothing to move, comparing `source ==
    /// target`. A Filesystem naming no identity cannot tell.
    pub(crate) fn names_the_entry_of(&self, other: &Dentry) -> bool {
        let identity = |dentry: &Dentry| dentry.inode().and_then(|inode| inode.identity());
        identity(self).is_some() && identity(self) == identity(other)
    }

    /// Whether a walk is still looking the name up, as Linux's `d_in_lookup`
    /// tells a Filesystem's `atomic_open` the dentry it must look up first.
    pub fn in_lookup(&self) -> bool {
        matches!(
            self.state().lookup_state,
            LookupState::Allocated(_) | LookupState::Asking(_)
        )
    }

    /// Ask the directory `dir` of `sb` what stands here where no lookup answered
    /// yet, and record it, as Linux's `lookup_fast` keeps a dentry, a negative
    /// one too, and `__lookup_slow` asks `->lookup` for one just made. The
    /// dentry to use in place of this one is handed back as `d_splice_alias`
    /// hands it, none where this one records the answer.
    pub(crate) fn lookup_inode(
        &self,
        sb: &SuperBlock,
        dir: &Dentry,
    ) -> Result<Option<Arc<Dentry>>, Errno> {
        let alias = self.ask_in_lookup(|| {
            let lookup = dir.inode_ops()?.lookup(self)?;
            self.splice_alias(sb, lookup)
        })?;
        Ok(alias.flatten())
    }

    /// What `ask` answers for this name where no lookup answered yet, none where
    /// one did. The walk `d_alloc_parallel` made the dentry for asks, as it
    /// holds the dentry in lookup, and `d_lookup_done` ends that.
    pub(crate) fn ask_in_lookup<T>(
        &self,
        ask: impl FnOnce() -> Result<T, Errno>,
    ) -> Result<Option<T>, Errno> {
        let _ends = match self.begin_lookup()? {
            InLookup::Answered => return Ok(None),
            InLookup::Begun => Some(InLookupGuard(self)),
            InLookup::Within => None,
        };
        ask().map(Some)
    }

    /// Record what a lookup found at this name of `sb`, as Linux's
    /// `d_splice_alias` does, handing back the dentry to use in place of this
    /// one, none where this one records it. A directory already standing at
    /// another dentry keeps that one, moved here, as a directory has one
    /// dentry: a move that would put it beneath itself answers ELOOP, and one
    /// whose locks another call holds answers ESTALE. An entry stored under
    /// another spelling is recorded on that spelling's dentry, as `d_add_ci`
    /// does.
    pub(crate) fn splice_alias(
        &self,
        sb: &SuperBlock,
        lookup: Lookup,
    ) -> Result<Option<Arc<Dentry>>, Errno> {
        let inode = match lookup {
            Lookup::Found(inode) => self.hashtables.iget5_locked(inode),
            Lookup::Absent => {
                self.add(None);
                return Ok(None);
            }
            Lookup::Spelled { name, inode } => return self.add_ci(sb, &name, inode).map(Some),
        };
        match inode.find_alias_or_add(self) {
            None => Ok(None),
            Some(alias) => {
                self.get().unalias(sb, &alias)?;
                Ok(Some(alias))
            }
        }
    }

    /// The dentry of `name`, the spelling the directory above stores the
    /// entry under, with `inode` spliced on it, as Linux's `d_add_ci` finds
    /// that spelling's dentry, or makes one, rather than asking the
    /// Filesystem again. One already held there is asked `d_revalidate`, which
    /// Linux leaves out, since a host may change what stands there.
    pub(crate) fn add_ci(
        &self,
        sb: &SuperBlock,
        name: &str,
        inode: Arc<Inode>,
    ) -> Result<Arc<Dentry>, Errno> {
        let dentry = d_alloc_parallel(sb, &self.parent(), name)?;
        let alias = dentry.ask_in_lookup(|| dentry.splice_alias(sb, Lookup::Found(inode)))?;
        Ok(alias.flatten().unwrap_or(dentry))
    }

    /// `alias`, where a directory of `sb` stands, moved to this dentry's name,
    /// taking its place, as Linux's `__d_unalias` moves it under `rename_lock`.
    /// One that would stand beneath itself answers ELOOP, as `d_ancestor`
    /// refuses it; so does a root, which only a Filesystem handing one inode
    /// to two instances reaches. A move out of another directory takes that
    /// directory's lock and the instance's `rename_mutex` without waiting,
    /// since the caller holds the lock of the one it looks the name up in,
    /// and answers ESTALE where another call holds either.
    fn unalias(self: &Arc<Self>, sb: &SuperBlock, alias: &Arc<Dentry>) -> Result<(), Errno> {
        let (parent, name) = self.parent_and_name();
        let mut table = self.hashtables.dentry_hashtable();
        self.rename_lock().write(|| {
            if d_ancestor(alias, self) || alias.is_root() {
                return Err(Errno::FilesystemLoop);
            }
            let (old_parent, old_name) = alias.parent_and_name();
            let _guards = if Arc::ptr_eq(&old_parent, &parent) {
                None
            } else {
                let stale = || Errno::StaleNetworkFileHandle;
                let rename = sb.rename_mutex().down_write_trylock().ok_or_else(stale)?;
                let dir = old_parent
                    .inode()
                    .expect("a directory holding a dentry names its inode")
                    .trylock_shared();
                Some((rename, dir.ok_or_else(stale)?))
            };
            let mut state = alias.state();
            if state.hashed {
                table.remove(&key(&old_parent, &old_name));
            }
            table.insert(key(&parent, &name), alias);
            state.hashed = true;
            state.parent = Some(parent.clone());
            state.name = name.clone();
            Ok(())
        })
    }

    /// Begin the lookup the calling walk holds the dentry in lookup for, or one
    /// nobody asked yet, once no other walk holds it. A Filesystem asking the
    /// runtime about the name its own lookup is answering asks it again within
    /// that lookup, as it would otherwise wait on itself.
    fn begin_lookup(&self) -> Result<InLookup, Errno> {
        self.wait_lookup()?;
        let mut state = self.state();
        Ok(match state.lookup_state {
            LookupState::Asking(_) => InLookup::Within,
            LookupState::Answered => InLookup::Answered,
            LookupState::Allocated(_) | LookupState::Unasked => {
                state.lookup_state = LookupState::Asking(sched::current());
                InLookup::Begun
            }
        })
    }

    /// Wait while another walk holds this name in lookup, until the walk's run
    /// is to stop, as Linux's `d_wait_lookup` does, answering whether the
    /// calling walk holds it in lookup itself.
    fn wait_lookup(&self) -> Result<bool, Errno> {
        let current = sched::current();
        loop {
            #[cfg(test)]
            sched::testing::woken_by_signal();
            let state = self.state();
            match state.lookup_state {
                LookupState::Allocated(walk) | LookupState::Asking(walk) if walk == current => {
                    return Ok(true);
                }
                LookupState::Allocated(_) | LookupState::Asking(_) => {
                    drop(state);
                    wait::wait_event(&self.wait, sched::Resource::Lock, || {
                        !matches!(
                            self.state().lookup_state,
                            LookupState::Allocated(_) | LookupState::Asking(_)
                        )
                    })?;
                }
                LookupState::Unasked | LookupState::Answered => return Ok(false),
            }
        }
    }

    /// End this walk's lookup where no answer did, taking the dentry out of
    /// `in_lookup_hashtable` and waking every walk waiting on it, as
    /// `d_lookup_done` does; each of them looks the name up again.
    fn lookup_done(&self) {
        {
            let mut in_lookup = self.hashtables.in_lookup_hashtable();
            let (parent, name) = self.parent_and_name();
            let at = key(&parent, &name);
            let mut state = self.state();
            if matches!(
                state.lookup_state,
                LookupState::Allocated(_) | LookupState::Asking(_)
            ) {
                if in_lookup
                    .get(&at)
                    .is_some_and(|dentry| std::ptr::eq(dentry.as_ref(), self))
                {
                    in_lookup.remove(&at);
                }
                state.lookup_state = LookupState::Unasked;
            }
        }
        self.wait.wake_up();
    }

    /// What kind of entry this records, `NotFound` where it records none, as
    /// Linux's `d_is_*` read a dentry without asking its filesystem.
    pub(crate) fn file_type(&self) -> Result<FileType, Errno> {
        self.inode()
            .map(|inode| inode.file_type())
            .ok_or(Errno::NotFound)
    }

    /// What the entry this records reports of itself, `NotFound` where it
    /// records none, as `vfs_getattr` asks the inode a dentry holds.
    pub(crate) fn getattr(&self) -> Result<Kstat, Errno> {
        match self.inode() {
            Some(inode) => inode.ops().getattr(self),
            None => Err(Errno::NotFound),
        }
    }

    /// Open the file this records as `how` asks, as `vfs_open` finds
    /// `f_op->open` on the inode a dentry holds.
    pub(crate) fn open(&self, how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
        match self.inode() {
            Some(inode) => inode.ops().open(self, how),
            None => Err(Errno::NotFound),
        }
    }

    /// Where the link this records points, as `vfs_readlink` asks the inode a
    /// dentry holds; anything else refuses as `readlinkat` does.
    pub(crate) fn get_link(&self) -> Result<String, Errno> {
        match self.inode() {
            Some(inode) => inode.ops().get_link(self),
            None => Err(Errno::NotFound),
        }
    }

    /// Whether this dentry is `ancestor` or stands beneath it, as Linux's
    /// `is_subdir` answers.
    pub(crate) fn is_subdir(self: &Arc<Self>, ancestor: &Arc<Dentry>) -> bool {
        Arc::ptr_eq(self, ancestor) || self.rename_lock().read(|| d_ancestor(ancestor, self))
    }

    /// What every move of a dentry of this Filesystem writes, so a walk up
    /// its parents answers where the dentry stood at one instant, and a walk
    /// learns of a move landing meanwhile.
    pub(super) fn rename_lock(&self) -> &SeqLock {
        &self.hashtables.rename_lock
    }
}

/// Whether `ancestor` stands above `dentry`, as Linux's `d_ancestor` answers.
/// The caller holds the rename lock, so no move lands during the walk up.
fn d_ancestor(ancestor: &Arc<Dentry>, dentry: &Arc<Dentry>) -> bool {
    let mut at = dentry.clone();
    while !at.is_root() {
        at = at.parent();
        if Arc::ptr_eq(&at, ancestor) {
            return true;
        }
    }
    false
}

/// Ends the lookup its walk began on a dentry once it goes, as Linux's
/// `d_lookup_done` follows every return from `->lookup`. A panic unwinding
/// past it ends the lookup too, an exit the kernel has no counterpart for, so
/// the walks waiting on the name go on.
struct InLookupGuard<'a>(&'a Dentry);

impl Drop for InLookupGuard<'_> {
    fn drop(&mut self) {
        self.0.lookup_done();
    }
}

/// A dentry holds the one above it, and moves can stack them as deep as a
/// Filesystem holds directories, so the last reference lets go of each in a
/// loop, as Linux's `dput` walks up in one.
impl Drop for Dentry {
    fn drop(&mut self) {
        let parent = |dentry: &mut Dentry| {
            dentry
                .state
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner)
                .parent
                .take()
        };
        let mut above = parent(self);
        while let Some(mut dentry) = above.and_then(Arc::into_inner) {
            above = parent(&mut dentry);
        }
    }
}

/// The directory above a name, by its address, and the name there.
type Key = (usize, String);

fn key(parent: &Arc<Dentry>, name: &str) -> Key {
    (Arc::as_ptr(parent) as usize, name.to_string())
}

/// The dentries of one Filesystem a walk finds by the directory above and the
/// name there, and the lock every move among them writes.
struct Hashtables {
    /// Written by every move of a dentry, as Linux's `rename_lock`. It is the
    /// instance's rather than the process's, since a move never crosses
    /// Filesystems: a walk learns only of the moves that could carry its
    /// directories, and a Sandbox learns nothing of another's moves.
    rename_lock: SeqLock,
    /// Those a lookup answered, as Linux's `dentry_hashtable`.
    dentry_hashtable: Mutex<Hashtable<Key, Dentry>>,
    /// Those a walk is still looking up, as Linux's `in_lookup_hashtable`, so
    /// any other walk reaching the name waits for that answer.
    in_lookup_hashtable: Mutex<Hashtable<Key, Dentry>>,
    /// The directories in use, by the identity each reports, as Linux's
    /// `inode_hashtable`, so a directory a Filesystem answers anew is the
    /// inode it already was and keeps its one dentry.
    inode_hashtable: Mutex<Hashtable<Identity, Inode>>,
}

impl Hashtables {
    /// The inode in use for the directory `inode` reports, or `inode` itself,
    /// kept for the next lookup, as `iget5_locked` finds a live inode by its
    /// number before it hands a new one. A directory removed is found no more,
    /// and an entry naming no identity is never kept.
    fn iget5_locked(&self, inode: Arc<Inode>) -> Arc<Inode> {
        let Some(identity) = inode
            .identity()
            .filter(|_| inode.file_type() == FileType::Dir)
        else {
            return inode;
        };
        // Declared before the lock, so an inode passed over is let go of once
        // the lock is free, as `iput` runs outside `inode_hash_lock`: the last
        // reference to one runs the Filesystem's own code.
        let old;
        let mut table = self.inode_hashtable();
        old = table.get(&identity);
        #[cfg(test)]
        testing::found_in_use();
        match &old {
            Some(live) if live.file_type() == FileType::Dir && !live.is_deaddir() => live.clone(),
            _ => {
                table.insert(identity, &inode);
                inode
            }
        }
    }

    fn inode_hashtable(&self) -> MutexGuard<'_, Hashtable<Identity, Inode>> {
        self.inode_hashtable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn dentry_hashtable(&self) -> MutexGuard<'_, Hashtable<Key, Dentry>> {
        self.dentry_hashtable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Taken after `dentry_hashtable` where a call holds both.
    fn in_lookup_hashtable(&self) -> MutexGuard<'_, Hashtable<Key, Dentry>> {
        self.in_lookup_hashtable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Every name of one Filesystem something still holds, by the directory
/// above it and its name there.
pub(crate) struct Dentries {
    ops: Option<Arc<dyn DentryOperations>>,
    hashtables: Arc<Hashtables>,
    /// The names kept for the next walk, most recently found last, as Linux's
    /// `d_lru`, each by its address.
    lru: Mutex<LruCache<usize, Arc<Dentry>>>,
}

impl Dentries {
    pub(crate) fn new(ops: Option<Arc<dyn DentryOperations>>) -> Self {
        let hashtables = Arc::new(Hashtables {
            rename_lock: SeqLock::new(),
            dentry_hashtable: Mutex::default(),
            in_lookup_hashtable: Mutex::default(),
            inode_hashtable: Mutex::default(),
        });
        Self {
            ops,
            hashtables,
            lru: Mutex::new(LruCache::new(MAX_CACHED_DENTRIES)),
        }
    }

    /// What every dentry of this table answers through.
    pub(super) fn ops(&self) -> Option<&Arc<dyn DentryOperations>> {
        self.ops.as_ref()
    }

    fn lru(&self) -> MutexGuard<'_, LruCache<usize, Arc<Dentry>>> {
        self.lru.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep `dentry`, which a lookup answered for, standing or not, for the next
    /// walk, unless no walk finds it by its name any more or its Filesystem lets
    /// it go, as `retain_dentry` adds a hashed dentry `d_delete` allows to the
    /// LRU. What this pushes out goes once the table is let go of, as its
    /// release may reach another Filesystem.
    /// The check and the keeping run under the dentry's lock, which `unhash`
    /// takes too, as both hold `d_lock`.
    pub(crate) fn retain(&self, dentry: &Arc<Dentry>) {
        if dentry.goes_when_unused() {
            return;
        }
        let state = dentry.state();
        if !state.hashed {
            return;
        }
        let pushed_out = self
            .lru()
            .push(Arc::as_ptr(dentry) as usize, dentry.clone());
        drop(state);
        drop(pushed_out);
    }

    /// Have every dentry made from now on answer through `ops`, as
    /// `set_default_d_op` sets `__s_d_op` for each `d_alloc` after it.
    pub(super) fn set_ops(&mut self, ops: Arc<dyn DentryOperations>) {
        self.ops = Some(ops);
    }

    /// A root dentry recording `inode`, as `d_make_root` allocates one under no
    /// name and instantiates it.
    pub(super) fn make_root(&self, inode: Arc<Inode>) -> Arc<Dentry> {
        let root = Dentry::new(None, "", self.ops.clone(), &self.hashtables);
        root.instantiate(inode);
        root
    }

    /// A dentry no walk reaches, a root of its own under no name, as
    /// `d_alloc_pseudo` makes one for what is only ever open.
    pub(crate) fn alloc_pseudo(&self) -> Arc<Dentry> {
        Dentry::new(None, "", self.ops.clone(), &self.hashtables)
    }

    /// The dentry a lookup answered for `name` in `parent`, or a new one in
    /// lookup for the calling walk, as Linux's `d_alloc_parallel` finds or
    /// makes one. A walk finding the name in lookup by another waits for that
    /// walk's answer, until its run is to stop, and takes the dentry where the
    /// answer left it at the name, or looks again, as `d_alloc_parallel`
    /// retries on a mismatch.
    pub(crate) fn alloc_parallel(
        &self,
        parent: &Arc<Dentry>,
        name: &str,
    ) -> Result<Arc<Dentry>, Errno> {
        let at = key(parent, name);
        loop {
            let dentry = {
                let table = self.hashtables.dentry_hashtable();
                if let Some(dentry) = table.get(&at) {
                    return Ok(dentry);
                }
                let mut in_lookup = self.hashtables.in_lookup_hashtable();
                match in_lookup.get(&at) {
                    Some(dentry) => dentry,
                    None => {
                        let dentry = Dentry::new(
                            Some(parent.clone()),
                            name,
                            self.ops.clone(),
                            &self.hashtables,
                        );
                        dentry.state().lookup_state = LookupState::Allocated(sched::current());
                        in_lookup.insert(at, &dentry);
                        return Ok(dentry);
                    }
                }
            };
            if dentry.wait_lookup()? {
                return Ok(dentry);
            }
            let (above, d_name) = dentry.parent_and_name();
            if dentry.hashed() && Arc::ptr_eq(&above, parent) && d_name == name {
                return Ok(dentry);
            }
        }
    }

    /// The dentry a lookup answered for `name` in `parent`, as `d_lookup` finds
    /// one.
    pub(crate) fn lookup(&self, parent: &Arc<Dentry>, name: &str) -> Option<Arc<Dentry>> {
        self.hashtables.dentry_hashtable().get(&key(parent, name))
    }

    /// Whether `dentry` was let go of from its name, as Linux's `d_unlinked`
    /// answers; a root never is.
    pub(crate) fn unlinked(&self, dentry: &Arc<Dentry>) -> bool {
        !dentry.is_root() && !dentry.hashed()
    }

    /// Let go of `dentry`, which no longer names what stood at its name when
    /// its rename lock read `seq`, and of the names kept beneath it, as Linux's
    /// `d_invalidate` drops it and shrinks what is below a positive one. One a
    /// move carried elsewhere since stays where it went: every move takes this
    /// table before it writes, so none lands between the check and the drop.
    pub(crate) fn invalidate(&self, dentry: &Arc<Dentry>, seq: usize) {
        {
            let mut table = self.hashtables.dentry_hashtable();
            if self.hashtables.rename_lock.read_seqretry(seq) || !dentry.hashed() {
                return;
            }
            drop_hashed(&mut table, dentry);
        }
        let entry = self.lru().pop(&(Arc::as_ptr(dentry) as usize));
        drop(entry);
        if dentry.inode().is_some() {
            self.shrink_dcache_parent(dentry);
        }
    }

    /// Let go of the names kept for the next walk beneath `parent`, as Linux's
    /// `shrink_dcache_parent` frees the unused dentries below one; one something
    /// still holds stays with its holder. They are found through the LRU, the
    /// only place keeping a dentry nothing else holds, rather than a list of
    /// children.
    pub(crate) fn shrink_dcache_parent(&self, parent: &Arc<Dentry>) {
        let dentries: Vec<Arc<Dentry>> = self
            .lru()
            .iter()
            .map(|(_, dentry)| dentry.clone())
            .collect();
        // Decided before the LRU's lock is taken, as `retain` holds a name's lock
        // while it takes the LRU's.
        let beneath: Vec<usize> = dentries
            .iter()
            .filter(|dentry| !Arc::ptr_eq(dentry, parent) && dentry.is_subdir(parent))
            .map(|dentry| Arc::as_ptr(dentry) as usize)
            .collect();
        let let_go: Vec<_> = {
            let mut lru = self.lru();
            beneath.iter().filter_map(|at| lru.pop(at)).collect()
        };
        drop(let_go);
        drop(dentries);
    }

    /// Let go of `dentry` from its name, so the next lookup of the name makes
    /// another and whoever holds this one keeps it, as Linux's `d_drop` unhashes
    /// one for `d_invalidate` and for a `d_delete` of one still in use.
    pub(crate) fn unhash(&self, dentry: &Arc<Dentry>) {
        drop_hashed(&mut self.hashtables.dentry_hashtable(), dentry);
        let entry = self.lru().pop(&(Arc::as_ptr(dentry) as usize));
        drop(entry);
    }

    /// `dentry` moved to the name `target` stands at, taking every one beneath
    /// it along, and `target` let go of, as Linux's `d_move` follows a rename.
    /// A walk finding `dentry` by a name reaches it throughout, so it is never
    /// taken for unlinked.
    pub(crate) fn move_dentry(&self, dentry: &Arc<Dentry>, target: &Arc<Dentry>) {
        self.unhash(target);
        let mut table = self.hashtables.dentry_hashtable();
        let (parent, name) = target.parent_and_name();
        let (from, from_name) = dentry.parent_and_name();
        self.hashtables.rename_lock.write(|| {
            let mut state = dentry.state();
            if state.hashed {
                table.remove(&key(&from, &from_name));
            }
            #[cfg(test)]
            testing::left_its_name();
            table.insert(key(&parent, &name), dentry);
            state.hashed = true;
            state.parent = Some(parent.clone());
            state.name = name.clone();
        });
    }

    /// `first` and `second` trade the names they stand at, as Linux's
    /// `d_exchange` follows an exchange, so whoever holds either reaches
    /// it where it went.
    pub(crate) fn exchange(&self, first: &Arc<Dentry>, second: &Arc<Dentry>) {
        let mut table = self.hashtables.dentry_hashtable();
        let (first_at, second_at) = (first.parent_and_name(), second.parent_and_name());
        self.hashtables.rename_lock.write(|| {
            let (mut one, mut other) = (first.state(), second.state());
            for (state, (parent, name)) in [(&one, &first_at), (&other, &second_at)] {
                if state.hashed {
                    table.remove(&key(parent, name));
                }
            }
            table.insert(key(&second_at.0, &second_at.1), first);
            table.insert(key(&first_at.0, &first_at.1), second);
            std::mem::swap(&mut one.parent, &mut other.parent);
            std::mem::swap(&mut one.name, &mut other.name);
            (one.hashed, other.hashed) = (true, true);
        });
    }
}

/// Take `dentry` out of `table` where it is hashed, as Linux's `___d_drop`.
fn drop_hashed(table: &mut Hashtable<Key, Dentry>, dentry: &Arc<Dentry>) {
    let (parent, name) = dentry.parent_and_name();
    let mut state = dentry.state();
    if state.hashed {
        table.remove(&key(&parent, &name));
        state.hashed = false;
    }
}

#[cfg(test)]
mod testing {
    use crate::sched::testing::PausePoint;

    thread_local! {
        static ON_MOVE: PausePoint = const { PausePoint::new() };
        static ON_FOUND: PausePoint = const { PausePoint::new() };
    }

    /// Runs `stop` the next time a move of this thread has taken a dentry from
    /// the name it leaves, so a test holds the move there.
    pub(super) fn on_move(stop: impl FnOnce() + 'static) {
        ON_MOVE.with(|point| point.once(stop));
    }

    /// Where a move of this thread has taken a dentry from the name it leaves
    /// and has yet to stand it at the next.
    pub(super) fn left_its_name() {
        ON_MOVE.with(PausePoint::reach);
    }

    /// Runs `stop` the next time a lookup of this thread has asked for the
    /// inode in use, so a test lets go of it there.
    pub(super) fn on_found(stop: impl FnOnce() + 'static) {
        ON_FOUND.with(|point| point.once(stop));
    }

    /// Where a lookup of this thread holds the inode in use, if any, and has
    /// yet to choose between it and the new one.
    pub(super) fn found_in_use() {
        ON_FOUND.with(PausePoint::reach);
    }
}

#[cfg(test)]
mod tests {
    use std::any::Any;
    use std::sync::{Arc, TryLockError, mpsc};
    use std::thread;

    use super::{Dentries, Dentry};
    use crate::Errno;
    use crate::filesystem::{
        FileOperations, FileType, Filesystem, InodeOperations, Kstat, Lookup, Tmpfs,
    };
    use crate::mount::{Access, Mount};
    use crate::sched::testing::{MAX_WAIT, join, wait_until};
    use crate::vfs::kern_path::{KernPath, dir_at, kern_path};
    use crate::vfs::{self, File, Finish, Identity, Inode, OpenHow, Path};

    /// A root of `dentries` standing for a directory, as `d_make_root` makes one.
    fn make_dir_root(dentries: &Dentries) -> Arc<Dentry> {
        let ops: Arc<dyn InodeOperations> = Arc::new(Tmpfs::new());
        dentries.make_root(Inode::new(&Kstat::new(FileType::Dir, 0), ops))
    }

    /// The dentry of `name` in `parent`, a lookup having answered that nothing
    /// stands there, so a walk finds it by its name.
    fn negative(dentries: &Dentries, parent: &Arc<Dentry>, name: &str) -> Arc<Dentry> {
        let dentry = dentries
            .alloc_parallel(parent, name)
            .expect("no other walk holds the name");
        dentry.add(None);
        dentry
    }

    /// The dentry a rename onto `name` in `dir` replaces.
    fn target(dentries: &Dentries, dir: &Arc<Dentry>, name: &str) -> Arc<Dentry> {
        dentries
            .alloc_parallel(dir, name)
            .expect("no other walk holds the name")
    }

    /// Whether another thread holds the lock of `dentry` now.
    fn locked_elsewhere(dentry: &Dentry) -> bool {
        matches!(dentry.state.try_lock(), Err(TryLockError::WouldBlock))
    }

    /// A Filesystem answering each call by the path its dentry stands at,
    /// as one written in Ruby does, so a removed directory it opened
    /// reaches whatever stands at that path later and keeps no death of
    /// its own.
    struct AnswersByPath {
        root: KernPath,
    }

    /// The path `dentry` stands at beneath an `AnswersByPath`'s root, as a path-based
    /// Filesystem builds its own from `dentry_path_raw`.
    fn at(dentry: &Dentry) -> String {
        dentry.path_raw()[1..].to_owned()
    }

    /// A name it recorded nothing for is looked up again, as a Ruby Filesystem's
    /// `revalidate` answers, so one it made is found where the make left it.
    impl super::DentryOperations for AnswersByPath {
        fn revalidate(&self, _dir: &dyn InodeOperations, dentry: &Dentry) -> Result<bool, Errno> {
            Ok(dentry.inode().is_some())
        }
    }

    impl crate::vfs::FileSystemType for AnswersByPath {
        fn fill_super(self: Arc<Self>, sb: &mut Filesystem) -> Result<(), Errno> {
            sb.set_default_d_op(self.clone());
            sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
            Ok(())
        }
    }

    impl InodeOperations for AnswersByPath {
        fn getattr(&self, dentry: &Dentry) -> Result<Kstat, Errno> {
            self.root.vfs_lstat(&at(dentry))
        }

        fn lookup(&self, dentry: &Dentry) -> Result<Lookup, Errno> {
            match self.root.vfs_lstat(&at(dentry)) {
                Ok(stat) => Ok(Lookup::Found(Inode::new(
                    &stat,
                    Arc::new(Self {
                        root: self.root.clone(),
                    }),
                ))),
                Err(Errno::NotFound) => Ok(Lookup::Absent),
                Err(err) => Err(err),
            }
        }

        fn open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Box<dyn FileOperations>, Errno> {
            if dentry.file_type() == Ok(FileType::Dir) {
                return Ok(Box::new(ListsByPath(self.root.clone())));
            }
            self.root.open(&at(dentry), how)
        }

        fn atomic_open(&self, dentry: &Dentry, how: &OpenHow) -> Result<Finish, Errno> {
            if dentry.in_lookup() {
                let lookup = self.lookup(dentry)?;
                if !how.create || !matches!(lookup, Lookup::Absent) {
                    return Ok(Finish::Lookup(lookup));
                }
            }
            if !how.create {
                return Ok(Finish::NoOpen { created: false });
            }
            let file = self.root.create(&at(dentry), how)?;
            Ok(Finish::Open {
                file,
                created: true,
            })
        }

        fn mkdir(&self, dentry: &Dentry) -> Result<(), Errno> {
            self.root.vfs_mkdir(&at(dentry))
        }

        fn rmdir(&self, dentry: &Dentry) -> Result<(), Errno> {
            self.root.vfs_rmdir(&at(dentry))
        }

        fn unlink(&self, dentry: &Dentry) -> Result<(), Errno> {
            self.root.vfs_unlink(&at(dentry))
        }

        fn rename(
            &self,
            old: &Dentry,
            new_dir: &dyn InodeOperations,
            new: &Dentry,
            _flags: Option<crate::vfs::RenameFlag>,
        ) -> Result<(), Errno> {
            (new_dir as &dyn Any)
                .downcast_ref::<Self>()
                .ok_or(Errno::CrossesDevices)?;
            self.root.rename(&at(old), &self.root, &at(new))
        }
    }

    /// A directory of an `AnswersByPath`, open.
    struct ListsByPath(KernPath);

    impl FileOperations for ListsByPath {
        fn has_iterate_shared(&self) -> bool {
            true
        }

        fn iterate_shared(
            &mut self,
            dentry: &Dentry,
            ctx: &mut vfs::DirContext<'_>,
        ) -> Result<(), Errno> {
            let entries = match at(dentry).as_str() {
                "" => self.0.iterate_dir(),
                at => self.0.open_dir(at)?.iterate_dir(),
            }?;
            crate::filesystem::Rdir::default().iterate_shared(dentry, ctx, || Ok(entries))
        }
    }

    fn by_path(tmpfs: &Arc<Tmpfs>) -> Arc<Filesystem> {
        Filesystem::new(AnswersByPath {
            root: kern_path(tmpfs.clone()),
        })
        .expect("the instance must stand")
    }

    fn root_of(filesystem: &Arc<Filesystem>) -> Path {
        let mount = Mount::new("/data", filesystem.clone(), Access::ReadWrite)
            .expect("/data is a guest path");
        Path::root(mount.mnt())
    }

    // Linux's `path_init` reads `rename_lock` with `__read_seqcount_begin`,
    // which spins past a write under way, so a walk begun during a move is
    // never answered EAGAIN for that move.
    // @behavior RT-265
    #[test]
    fn a_walk_begun_during_a_move_begins_once_it_lands() {
        use crate::locking::seqlock::SeqLock;
        use crate::sched::testing::MAX_WAIT;
        use std::sync::mpsc;
        use std::thread;

        let lock = Arc::new(SeqLock::new());
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let writer = {
            let lock = lock.clone();
            thread::spawn(move || {
                lock.write(|| {
                    entered_tx.send(()).ok();
                    release_rx.recv_timeout(MAX_WAIT).ok();
                })
            })
        };
        entered_rx
            .recv_timeout(MAX_WAIT)
            .expect("the write must begin");
        let reader = {
            let lock = lock.clone();
            thread::spawn(move || lock.read_seqbegin())
        };
        crate::sched::testing::wait_until("the walk waiting for the move or answering", || {
            lock.waiter_count() == 1 || reader.is_finished()
        });
        let waited = !reader.is_finished();
        release_tx.send(()).ok();
        crate::sched::testing::join("the move", writer);
        let begun = crate::sched::testing::join("the walk", reader);
        assert_eq!(
            (waited, begun, lock.read_seqretry(begun)),
            (true, 2, false),
            "a walk begun while a move is under way must wait for the move to land and begin \
             where the moves stand after it, which no later walk finds changed"
        );
    }

    // @behavior RT-407
    #[test]
    fn a_walk_begun_after_a_move_panicked_begins_at_once() {
        use crate::locking::seqlock::SeqLock;
        use std::thread;

        let lock = Arc::new(SeqLock::new());
        let panicked = {
            let lock = lock.clone();
            thread::spawn(move || lock.write(|| panic!("the write panics")))
                .join()
                .is_err()
        };
        let reader = thread::spawn(move || lock.read_seqbegin());
        let begun = crate::sched::testing::join("the read", reader);
        assert_eq!(
            (panicked, begun),
            (true, 2),
            "a walk beginning after a move that panicked must go on at once, the move \
             counted as ended"
        );
    }

    // `d_revalidate` compares what the dentry recorded first, so a later
    // lookup replacing it would hide the change it is there to see.
    #[test]
    fn a_dentry_keeps_what_a_lookup_first_found_there() {
        let ops: Arc<dyn InodeOperations> = Arc::new(Tmpfs::new());
        let (first, second) = (
            Kstat::new(FileType::Dir, 0).with_identity(1, 2),
            Kstat::new(FileType::Dir, 0).with_identity(1, 3),
        );
        let dentries = Dentries::new(None);
        let dentry = negative(&dentries, &make_dir_root(&dentries), "dir");
        dentry.add(Some(Inode::new(&first, ops.clone())));
        dentry.add(Some(Inode::new(&second, ops)));
        assert_eq!(
            dentry.inode().and_then(|inode| inode.identity()),
            Identity::of(&first),
            "Dentry::add after a negative lookup and then a positive one must keep the first \
             inode recorded"
        );
    }

    // The Filesystem answers by path, so only the dentry the removal marked
    // keeps the make from landing in the directory made in its place.
    // @behavior RT-159
    #[test]
    fn a_directory_removed_through_the_vfs_makes_nothing_more_whatever_its_filesystem() {
        let tmpfs: Arc<Tmpfs> = Arc::new([("dir/keep", "x")].into_iter().collect());
        let root = root_of(&by_path(&tmpfs));
        let dir = dir_at(&root, "dir");
        vfs::filename_unlinkat(&Arc::default(), &root, "dir/keep").expect("the file must go");
        vfs::filename_rmdir(&Arc::default(), &root, "dir").expect("the directory must go");
        vfs::filename_mkdirat(&Arc::default(), &root, "dir")
            .expect("another directory must be made");
        vfs::filename_mkdirat(&Arc::default(), &root, "dir/other")
            .expect("an entry must be made in it");
        assert_eq!(
            (
                vfs::filename_mkdirat(&Arc::default(), &dir, "made"),
                File::dentry_open(
                    dir.clone(),
                    &OpenHow {
                        read: true,
                        ..OpenHow::default()
                    },
                    &Arc::default()
                )
                .expect("the directory must open")
                .iterate_dir(&mut vfs::DirContext::new(0, &mut |_| true)),
                kern_path(tmpfs).vfs_lstat("dir/made").err()
            ),
            (
                Err(Errno::NotFound),
                Err(Errno::NotFound),
                Some(Errno::NotFound)
            ),
            "vfs::filename_mkdirat and File::iterate_dir through a directory vfs::filename_rmdir removed, over \
             a Filesystem answering by path, must each answer NotFound, as Linux asks \
             IS_DEADDIR, and make nothing in the directory made in its place"
        );
    }

    // @behavior RT-160
    #[test]
    fn a_directory_removed_beneath_one_mount_is_removed_beneath_another_of_its_instance() {
        let tmpfs: Arc<Tmpfs> = Arc::new([("dir/keep", "x")].into_iter().collect());
        let instance = by_path(&tmpfs);
        let (first, second) = (root_of(&instance), root_of(&instance));
        let dir = dir_at(&first, "dir");
        vfs::filename_unlinkat(&Arc::default(), &second, "dir/keep").expect("the file must go");
        vfs::filename_rmdir(&Arc::default(), &second, "dir").expect("the directory must go");
        vfs::filename_mkdirat(&Arc::default(), &second, "dir")
            .expect("another directory must be made");
        assert_eq!(
            vfs::filename_mkdirat(&Arc::default(), &dir, "made"),
            Err(Errno::NotFound),
            "vfs::filename_mkdirat through a directory opened beneath one Mount, once vfs::filename_rmdir \
             removed it beneath another Mount of the same Filesystem, must answer NotFound"
        );
    }

    // Built directly, as a path cannot reach this deep. A depth a recursive
    // release cannot survive on this stack is what tells it from a loop.
    // @behavior RT-199
    #[test]
    fn a_dentry_goes_however_deep_it_stands() {
        let dentries = Dentries::new(None);
        let mut leaf = make_dir_root(&dentries);
        for _ in 0..200_000 {
            leaf = dentries
                .alloc_parallel(&leaf, "a")
                .expect("no other walk holds the name");
        }
        let released = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || drop(leaf))
            .expect("the thread must start")
            .join();
        assert!(
            released.is_ok(),
            "a dentry 200000 directories deep, dropped on a 64 KiB stack, must go without \
             overflowing it"
        );
    }

    // Only a name kept beneath the invalidated directory is let go of: a name
    // beside it stays for the next walk.
    #[test]
    fn a_directory_let_go_of_takes_the_names_kept_beneath_it() {
        let dentries = Dentries::new(None);
        let root = make_dir_root(&dentries);
        let ops: Arc<dyn InodeOperations> = Arc::new(Tmpfs::new());
        let dir = dentries
            .alloc_parallel(&root, "dir")
            .expect("no other walk holds the name");
        dir.add(Some(Inode::new(&Kstat::new(FileType::Dir, 0), ops)));
        let retain = |dentry: Arc<Dentry>| {
            dentries.retain(&dentry);
            Arc::downgrade(&dentry)
        };
        let beneath = retain(negative(
            &dentries,
            &negative(&dentries, &dir, "sub"),
            "leaf",
        ));
        let beside = retain(negative(&dentries, &root, "other"));
        dentries.invalidate(&dir, dir.rename_lock().read_seqbegin());
        assert_eq!(
            (beneath.upgrade().is_some(), beside.upgrade().is_some()),
            (false, true),
            "Dentries::invalidate of a directory must let go of the names kept beneath it and \
             keep the others, as d_invalidate calls shrink_dcache_parent"
        );
    }

    // A walk let go of the dentry while another still held it, so only
    // refusing the unhashed one keeps that walk's retain from keeping a dentry
    // no walk can find, whose Filesystem state may be stale.
    #[test]
    fn a_dentry_let_go_of_is_not_kept_for_the_next_walk() {
        let dentries = Dentries::new(None);
        let dentry = negative(&dentries, &make_dir_root(&dentries), "gone");
        dentries.unhash(&dentry);
        dentries.retain(&dentry);
        let weak = Arc::downgrade(&dentry);
        drop(dentry);
        assert!(
            weak.upgrade().is_none(),
            "Dentries::retain of a dentry Dentries::unhash let go of must not keep it, as \
             retain_dentry refuses an unhashed one"
        );
    }

    #[test]
    fn the_root_stands_at_a_lone_slash() {
        let dentries = super::Dentries::new(None);
        assert_eq!(
            make_dir_root(&dentries).path_raw(),
            "/",
            "Dentry::path_raw of the root must answer a lone /, as dentry_path_raw answers"
        );
    }

    #[test]
    fn an_exchange_swaps_two_dentries() {
        let dentries = super::Dentries::new(None);
        let root = make_dir_root(&dentries);
        let a = negative(&dentries, &root, "a");
        let b = negative(&dentries, &negative(&dentries, &root, "d"), "b");
        dentries.exchange(&a, &b);
        assert_eq!(
            (
                a.path_raw(),
                b.path_raw(),
                dentries
                    .lookup(&root, "a")
                    .is_some_and(|dentry| Arc::ptr_eq(&dentry, &b))
            ),
            ("/d/b".to_string(), "/a".to_string(), true),
            "Dentries::exchange must hand each dentry the other's name, and find each by its new \
             name"
        );
    }

    // The read is held between `b` and `mid`, having taken `b`'s parent, while
    // `b` moves beneath `y` and then `x` is named `z`. `x` is named `z` only
    // once `b` left it, so `/z/mid/b/leaf` is a path `leaf` never stood at:
    // only a read pairing what it took before the moves with what it takes
    // after them answers it.
    // @behavior RT-172
    #[test]
    fn a_path_asked_while_directories_above_it_move_names_one_that_stood() {
        let dentries = Dentries::new(None);
        let root = make_dir_root(&dentries);
        let (x, y) = (
            negative(&dentries, &root, "x"),
            negative(&dentries, &root, "y"),
        );
        let mid = negative(&dentries, &x, "mid");
        let b = negative(&dentries, &mid, "b");
        let leaf = negative(&dentries, &b, "leaf");
        let before = Arc::strong_count(&mid);
        let reading = mid.state();
        let asking = thread::spawn(move || leaf.path_raw());
        wait_until("the path's read reaching the directory above b", || {
            Arc::strong_count(&mid) > before
        });
        dentries.move_dentry(&b, &target(&dentries, &y, "b"));
        dentries.move_dentry(&x, &target(&dentries, &root, "z"));
        drop(reading);
        let path = join("the path asked", asking);
        assert!(
            ["/x/mid/b/leaf", "/y/b/leaf"].contains(&path.as_str()),
            "Dentry::path_raw while Dentries::move_dentry moves the directories above it must \
             answer only a path the dentry stood at, got {path}"
        );
    }

    // `retain` holds the name's lock before the LRU's, so only deciding what
    // stands beneath the directory before taking the LRU's keeps the two
    // from each holding what the other waits on. The shrink is held at `gate`
    // on its way up from `leaf`, with `parent` still to ask, until the
    // keeping of `parent` holds that name's lock.
    // @behavior RT-331
    #[test]
    fn a_name_kept_while_the_names_beneath_its_directory_go_waits_on_neither() {
        let dentries = Arc::new(Dentries::new(None));
        let dir = negative(&dentries, &make_dir_root(&dentries), "dir");
        let parent = negative(&dentries, &dir, "parent");
        let gate = negative(&dentries, &parent, "gate");
        dentries.retain(&negative(&dentries, &gate, "leaf"));
        let before = Arc::strong_count(&gate);
        let asking = gate.state();
        let shrinking = {
            let dentries = dentries.clone();
            thread::spawn(move || dentries.shrink_dcache_parent(&dir))
        };
        wait_until("the shrink asking what stands above the leaf", || {
            Arc::strong_count(&gate) > before
        });
        let keeping = {
            let parent = parent.clone();
            thread::spawn(move || dentries.retain(&parent))
        };
        wait_until("the name kept, or held to be kept", || {
            keeping.is_finished() || locked_elsewhere(&parent)
        });
        drop(asking);
        join(
            "Dentries::retain racing Dentries::shrink_dcache_parent",
            keeping,
        );
        join(
            "Dentries::shrink_dcache_parent racing Dentries::retain",
            shrinking,
        );
    }

    // The move is held once the dentry left its old name and has yet to stand
    // at the next, where only its lock, held through the move, keeps a read
    // from finding it at neither.
    // @behavior RT-228
    #[test]
    fn a_directory_moving_through_the_vfs_is_never_taken_for_unlinked() {
        let dentries = Arc::new(Dentries::new(None));
        let root = make_dir_root(&dentries);
        let (x, y) = (
            negative(&dentries, &root, "x"),
            negative(&dentries, &root, "y"),
        );
        let dentry = negative(&dentries, &x, "a");
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let moving = {
            let (dentries, dentry) = (dentries.clone(), dentry.clone());
            thread::spawn(move || {
                super::testing::on_move(move || {
                    entered_tx.send(()).ok();
                    release_rx.recv_timeout(MAX_WAIT).ok();
                });
                dentries.move_dentry(&dentry, &target(&dentries, &y, "b"));
            })
        };
        entered_rx
            .recv_timeout(MAX_WAIT)
            .expect("the move must leave the old name");
        let midway = !locked_elsewhere(&dentry) && dentries.unlinked(&dentry);
        release_tx.send(()).ok();
        join("the move", moving);
        assert_eq!(
            (midway, dentries.unlinked(&dentry)),
            (false, false),
            "Dentries::unlinked while Dentries::move_dentry moves the dentry must wait for the \
             move or answer that it still stands, and answer so once it landed"
        );
    }

    /// A directory telling, as the last reference to it goes, whether a lookup
    /// could find an inode then.
    struct TellsAsItGoes {
        hashtables: Arc<super::Hashtables>,
        tx: mpsc::Sender<bool>,
    }

    impl InodeOperations for TellsAsItGoes {
        fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, Errno> {
            Err(Errno::NotFound)
        }
    }

    impl Drop for TellsAsItGoes {
        fn drop(&mut self) {
            let free = self.hashtables.inode_hashtable.try_lock().is_ok();
            self.tx.send(free).ok();
        }
    }

    // The removed directory's last holder lets go of it once the lookup found
    // it, so the lookup's own reference is the last.
    #[test]
    fn a_removed_directory_passed_over_is_let_go_with_no_lookup_held_off() {
        let dentries = Dentries::new(None);
        let stat = Kstat::new(FileType::Dir, 0).with_identity(1, 2);
        let (tx, rx) = mpsc::channel();
        let old = dentries.hashtables.iget5_locked(Inode::new(
            &stat,
            Arc::new(TellsAsItGoes {
                hashtables: dentries.hashtables.clone(),
                tx,
            }),
        ));
        old.mark_dead();
        super::testing::on_found(move || drop(old));
        let inode = Inode::new(&stat, Arc::new(Tmpfs::new()));
        let result = dentries.hashtables.iget5_locked(inode.clone());
        assert_eq!(
            (Arc::ptr_eq(&result, &inode), rx.try_recv()),
            (true, Ok(true)),
            "a lookup reaching a directory made where one was removed must answer the new one, \
             and let go of the removed one only once other lookups may go on, as a Filesystem's \
             own code runs then"
        );
    }
}
