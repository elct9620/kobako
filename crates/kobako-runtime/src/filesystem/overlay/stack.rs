//! The Layers of an Overlay and the rules that make them one view: which
//! Layer shows a name, how a change lands in the upper, and the marks that
//! hide what a lower Layer still holds. The calls on the view are split
//! as overlayfs splits them: finding a name in `namei`, copying up in
//! `copy_up`, listing in `readdir`, and changing a directory in `dir`.
//!
//! Every Layer is asked about a single name in a directory already held, as
//! overlayfs looks a name up in each layer's directory. A Layer's directory
//! merges into the view only beneath a directory it also holds.
//!
//! The upper Tmpfs holds the view's changes in `upper` and builds each one
//! in `work` first, as overlayfs's upperdir and workdir share one mount.
//! A change that replaces an entry is made whole in `work` and exchanged
//! into place, so a change that fails part way leaves the view as it was.

mod copy_up;
mod dir;
mod namei;
mod readdir;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use super::inode::OverlayDirInode;
use super::path::OverlayPath;

use super::super::{Errno, FileOperations, FileType, Filesystem, Kiocb};
use crate::cred::Cred;
use crate::sched::stop_if_fatal;
use crate::vfs::{Dentry, Identity, Whence};

/// The directories of the upper Tmpfs holding the view's changes and the
/// changes being built, as overlayfs's `upperdir` and `workdir`.
const UPPERDIR: &str = "upper";
const WORKDIR: &str = "work";

/// Where the upper stands among the Layers, topmost first, holding nothing where
/// an Overlay has none, as `ovl_inode` keeps `__upperdentry` apart from its lower
/// stack. Every change lands there.
pub(super) const UPPER: usize = 0;

/// Each Layer's directory at one directory of the view, topmost first;
/// `None` where that Layer holds no directory the view merges there.
pub(super) type Level = Vec<Option<OverlayPath>>;

/// One directory of the view: the dentry the runtime holds for it and the
/// state kept there, as overlayfs reaches a directory by its dentry and
/// the `ovl_inode` behind it.
#[derive(Clone)]
pub(super) struct ViewDir {
    dentry: Arc<Dentry>,
    inode: Arc<OverlayDirInode>,
}

impl ViewDir {
    /// Each Layer's directory this one stands for.
    pub(super) fn level(&self) -> Level {
        self.inode.level()
    }
}

/// What a Layer shows at a name, as `ovl_lookup_single` tells a whiteout from an
/// entry.
enum Presence {
    /// Nothing, and a name too long for that Layer to hold is nothing either, as
    /// `ovl_lookup_single` answers ENOENT and ENAMETOOLONG by moving on.
    Nothing,
    /// A whiteout, which hides the Layers below.
    Whiteout,
    /// An entry, a link reported as itself.
    Entry(LayerEntry),
}

/// An entry a Layer holds: its name as the Layer stores it, and its dentry there.
pub(super) struct LayerEntry {
    stored_name: String,
    dentry: Arc<Dentry>,
}

impl LayerEntry {
    /// The name as the Layer stores it.
    pub(super) fn stored_name(&self) -> &str {
        &self.stored_name
    }

    /// What kind of entry it is, as its lookup recorded it.
    fn file_type(&self) -> Result<FileType, Errno> {
        self.dentry.file_type()
    }
}

impl Presence {
    fn is_directory(&self) -> bool {
        matches!(self, Self::Entry(entry) if entry.file_type() == Ok(FileType::Dir))
    }
}

/// What `dir` shows at `name`, read from one lookup, as `ovl_lookup_single` reads
/// `ovl_is_whiteout` and `d_is_dir` from the dentry it found.
fn presence_of(dir: &OverlayPath, name: &str) -> Result<Presence, Errno> {
    match dir.lookup_single(name) {
        Ok(Some((stored_name, _))) if dir.is_whiteout(&stored_name) => Ok(Presence::Whiteout),
        Ok(Some((stored_name, dentry))) => Ok(Presence::Entry(LayerEntry {
            stored_name,
            dentry,
        })),
        Ok(None) | Err(Errno::NotFound | Errno::InvalidFilename) => Ok(Presence::Nothing),
        Err(err) => Err(err),
    }
}

/// Copy the data in the `len` bytes the lower file held when asked, a chunk at a
/// time, as `ovl_copy_up_file` does: a hole is skipped where the lower file, which
/// `dentry` names, says one is, a signal is handled between chunks, a run past its
/// deadline or interrupted stops there with EINTR, and a file that ended sooner
/// stops the copy.
fn copy_data(
    source: &mut dyn FileOperations,
    dentry: &Dentry,
    target: &mut dyn FileOperations,
    len: u64,
) -> Result<(), Errno> {
    let mut buf = vec![0; 64 * 1024];
    let (mut from, mut to) = (Kiocb::new(0), Kiocb::new(0));
    let mut skip_hole = true;
    while from.pos < len {
        stop_if_fatal()?;
        if skip_hole {
            let offset = i64::try_from(from.pos).map_err(|_| Errno::InvalidInput)?;
            match source.llseek(dentry, from.pos, offset, Whence::Data) {
                Ok(data) if data > from.pos => {
                    (from.pos, to.pos) = (data, data);
                    continue;
                }
                Ok(_) => {}
                Err(Errno::NoSuchDeviceOrAddress) => return Ok(()),
                Err(_) => skip_hole = false,
            }
        }
        let left = usize::try_from(len - from.pos).unwrap_or(usize::MAX);
        let chunk = buf.len().min(left);
        let read = source.read_iter(&mut from, &mut buf[..chunk])?;
        if read == 0 {
            return Ok(());
        }
        let mut written = 0;
        while written < read {
            match target.write_iter(&mut to, &buf[written..read])? {
                0 => return Err(Errno::Other("a copy up's write wrote nothing".to_string())),
                wrote => written += wrote,
            }
        }
    }
    Ok(())
}

/// The directory `level` holds for the Layer at `index`, which it holds
/// wherever that Layer shows a name.
fn layer_dir(level: &Level, index: usize) -> Result<&OverlayPath, Errno> {
    level[index].as_ref().ok_or(Errno::NotFound)
}

/// The directory `name` in `root`, made there first if it stands nowhere, as
/// overlayfs's `ovl_workdir_create` makes its upperdir's sibling.
fn ovl_workdir_create(root: &OverlayPath, name: &str) -> Result<OverlayPath, Errno> {
    match root.do_mkdir(name) {
        Ok(()) | Err(Errno::AlreadyExists) => root.open_dir(name),
        Err(err) => Err(err),
    }
}

/// Take `name` out of `dir`, a directory only once it is empty, as
/// overlayfs's `ovl_cleanup` takes away what a change left in its
/// workdir, so whatever another writer made in it meanwhile stays.
fn ovl_cleanup(dir: &OverlayPath, name: &str) -> Result<(), Errno> {
    match dir.getattr_at(name)?.file_type {
        FileType::Dir => dir.do_rmdir(name),
        _ => dir.do_unlink(name),
    }
}

/// Take the whiteouts out of the directory `name` in `dir`, and nothing
/// else, as overlayfs's `ovl_cleanup_whiteouts` does before it removes
/// one; anything else stands there leaves it holding that.
fn ovl_cleanup_whiteouts(dir: &OverlayPath, name: &str) -> Result<(), Errno> {
    if dir.getattr_at(name)?.file_type != FileType::Dir {
        return Ok(());
    }
    let inner = dir.open_dir(name)?;
    for entry in inner.entries()? {
        if inner.is_whiteout(&entry.name) {
            inner.do_unlink(&entry.name)?;
        }
    }
    Ok(())
}

/// Take `name` out of the workdir with all it holds, as overlayfs's
/// `ovl_workdir_cleanup` empties it of what an earlier mount left.
fn ovl_workdir_cleanup(dir: &OverlayPath, name: &str) -> Result<(), Errno> {
    let mut stack = vec![(dir.clone(), name.to_string())];
    while let Some((dir, name)) = stack.last().cloned() {
        if dir.getattr_at(&name)?.file_type != FileType::Dir {
            dir.do_unlink(&name)?;
            stack.pop();
            continue;
        }
        let inner = dir.open_dir(&name)?;
        let entries = inner.entries()?;
        if entries.is_empty() {
            dir.do_rmdir(&name)?;
            stack.pop();
        }
        stack.extend(entries.into_iter().map(|entry| (inner.clone(), entry.name)));
    }
    Ok(())
}

/// Layers stacked into one view, topmost first, the upper among them on
/// top, as overlayfs's `ovl_fs` holds a mount's layers.
#[derive(Clone)]
pub(super) struct OverlayFs {
    /// Each Layer's root, the upper's `upper` at `UPPER` where there is one, and
    /// the lower Layers beneath it, topmost first.
    roots: Level,
    /// Where a change is built before it lands, with an upper only.
    work: Option<OverlayPath>,
    /// The next name a change built in `work` takes.
    temp: Arc<AtomicU64>,
    /// Names in `work` whose cleanup a run's end cut short, taken out before
    /// the next change is built there.
    unfinished: Arc<Mutex<Vec<String>>>,
}

impl OverlayFs {
    /// The view of `lower` under `upper`, its `upper` and `work` made where
    /// they stand nowhere and `work` emptied of what a change left, as
    /// overlayfs's mount does with its workdir.
    pub(super) fn new(
        lower: Vec<Arc<Filesystem>>,
        upper: Option<Arc<Filesystem>>,
    ) -> Result<Self, Errno> {
        let mut roots = vec![None];
        let mut work = None;
        let creator_cred = Cred::new(Vec::new());
        if let Some(upper) = upper {
            let root = OverlayPath::root(upper, &creator_cred);
            roots[UPPER] = Some(ovl_workdir_create(&root, UPPERDIR)?);
            let workdir = ovl_workdir_create(&root, WORKDIR)?;
            for entry in workdir.entries()? {
                ovl_workdir_cleanup(&workdir, &entry.name)?;
            }
            work = Some(workdir);
        }
        roots.extend(
            lower
                .into_iter()
                .map(|layer| Some(OverlayPath::root(layer, &creator_cred))),
        );
        Ok(Self {
            roots,
            work,
            temp: Arc::default(),
            unfinished: Arc::default(),
        })
    }

    /// Whether changes have an upper to land in, as `ovl_upper_mnt` answers.
    pub(super) fn has_upper(&self) -> bool {
        self.work.is_some()
    }

    /// What the topmost Layer's root recorded it stands for.
    pub(super) fn root_identity(&self) -> Option<Identity> {
        let topmost = self.roots.iter().flatten().next()?;
        topmost.dentry().inode()?.identity()
    }

    /// The state of the root, which stands for every Layer's root, as overlayfs's
    /// `ovl_get_root` keeps it on the root's inode as it mounts.
    pub(super) fn root_dir(&self) -> OverlayDirInode {
        OverlayDirInode::new(self.roots.clone())
    }

    /// The directory of the view `dentry` names, its state found on the inode
    /// its lookup, or the mount for the root, recorded.
    pub(super) fn dir(&self, dentry: &Dentry) -> Result<ViewDir, Errno> {
        let inode = dentry.inode().ok_or(Errno::NotFound)?;
        let inode = OverlayDirInode::of(&inode).ok_or(Errno::NotADirectory)?;
        Ok(ViewDir {
            dentry: dentry.get(),
            inode,
        })
    }

    /// The directory holding the entry `dentry` names.
    pub(super) fn parent(&self, dentry: &Dentry) -> Result<ViewDir, Errno> {
        self.dir(&dentry.parent())
    }

    /// The workdir and a name in it no change has taken, as overlayfs's
    /// `ovl_tempname` names one.
    /// What a run's end left there is taken out first, so it never outlives
    /// the next change.
    fn tempname(&self) -> Result<(&OverlayPath, String), Errno> {
        let work = self.work.as_ref().ok_or(Errno::ReadOnlyFilesystem)?;
        let unfinished = std::mem::take(&mut *self.unfinished());
        for temp in unfinished {
            self.cleanup_temp(work, &temp);
        }
        let next = self.temp.fetch_add(1, Ordering::Relaxed);
        Ok((work, format!("#{next:x}")))
    }

    /// Take `temp`, a change built in `work`, out with its whiteouts, as
    /// overlayfs's `ovl_cleanup` does. Its locks wait as every wait does, so a
    /// run that must end leaves it for the next `tempname`; anything else
    /// keeping it, such as another writer's entry, leaves it as overlayfs
    /// leaves a cleanup it cannot finish.
    pub(super) fn cleanup_temp(&self, work: &OverlayPath, temp: &str) {
        let outcome = ovl_cleanup_whiteouts(work, temp).and_then(|()| ovl_cleanup(work, temp));
        if matches!(outcome, Err(Errno::Interrupted | Errno::Restart)) {
            self.unfinished().push(temp.to_string());
        }
    }

    fn unfinished(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.unfinished
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::filesystem::Tmpfs;

    // Another thread holds the workdir's lock as this run's deadline passes,
    // so its cleanup is cut short and only the next change takes it out.
    // @behavior FS-215
    #[test]
    fn a_cleanup_a_runs_end_cut_short_is_finished_by_the_next_change() {
        let upper = Filesystem::new(Tmpfs::new()).expect("the instance must stand");
        let lower = Filesystem::new(Tmpfs::new()).expect("the instance must stand");
        let fs = OverlayFs::new(vec![lower], Some(upper)).expect("the Overlay must stack");
        let (work, temp) = fs.tempname().expect("the workdir must name a change");
        work.do_mkdir(&temp).expect("the change must be built");
        let (lock_tx, lock_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|scope| {
            let owner = scope.spawn(move || {
                let _lock = work
                    .dentry()
                    .inode_lock()
                    .expect("the workdir lock must be taken");
                lock_tx.send(()).expect("the test must wait for the lock");
                release_rx.recv().ok();
            });
            lock_rx.recv().expect("the owner must take the lock");
            crate::sched::testing::run_task(Some(Instant::now()), || fs.cleanup_temp(work, &temp));
            release_tx
                .send(())
                .expect("the owner must wait for its release");
            crate::sched::testing::join_scoped("the lock owner", owner);
        });
        let left = names_in(work);
        fs.tempname()
            .expect("the workdir must name the next change");
        assert_eq!(
            (left, names_in(work)),
            (vec![temp], Vec::<String>::new()),
            "a change in an Overlay's workdir whose cleanup a run's end cut short must stay only \
             until the next change is named there"
        );
    }

    fn names_in(dir: &OverlayPath) -> Vec<String> {
        let entries = dir.entries().expect("the workdir must list");
        entries.into_iter().map(|entry| entry.name).collect()
    }
}
