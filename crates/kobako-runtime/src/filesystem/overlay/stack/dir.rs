//! Opening, making, removing, and moving a name in the view, as overlayfs's
//! `dir.c` lands each change in the upper layer and whites out what a
//! lower layer still shows. Each change that replaces an entry is built
//! in the workdir and exchanged into place, so it lands whole or not at
//! all.

use super::super::super::{Errno, FileOperations, FileType, OpenHow};
use super::super::file::ovl_file;
use super::super::inode::{OverlayDirInode, OverlayFileInode};
use super::super::path::OverlayPath;
use super::namei::ovl_lower_positive;
use super::{Level, OverlayFs, UPPER, ViewDir, layer_dir, ovl_cleanup, presence_of};
use crate::vfs::{Dentry, RenameFlag};

/// Make `temp` in the workdir `work`, a directory marked opaque, so none lands
/// in the view without its mark.
fn mkdir_opaque(work: &OverlayPath, temp: &str) -> Result<(), Errno> {
    work.do_mkdir(temp)?;
    work.open_dir(temp)?.set_opaque()
}

/// Whether a lower Layer holds the directory `level`, as `ovl_dentry_lower`
/// answers.
fn holds_lower(level: &Level) -> bool {
    level.iter().skip(UPPER + 1).any(Option::is_some)
}

impl OverlayFs {
    /// Hide `name` in `dir` with a whiteout made in the workdir first, then
    /// moved over what the upper holds there as this call finds it, so a copy up
    /// landing meanwhile is hidden too, as overlayfs's `ovl_cleanup_and_whiteout`
    /// does: only a directory, which no rename replaces while it holds anything,
    /// is exchanged out to be cleaned up.
    fn cleanup_and_whiteout(&self, dir: &OverlayPath, name: &str) -> Result<(), Errno> {
        let (work, temp) = self.tempname()?;
        work.do_whiteout(&temp)?;
        let is_dir = presence_of(dir, name)
            .and_then(|presence| {
                let is_dir = presence.is_directory();
                let flag = is_dir.then_some(RenameFlag::Exchange);
                work.do_rename(&temp, dir, name, flag)?;
                Ok(is_dir)
            })
            .inspect_err(|_| self.cleanup_temp(work, &temp))?;
        if is_dir {
            self.cleanup_temp(work, &temp);
        }
        Ok(())
    }

    /// What `make` builds at a name in the workdir, exchanged with what
    /// stands at `name` in `dir`, as overlayfs's `ovl_create_over_whiteout`
    /// and `ovl_clear_empty` exchange theirs. What came out goes with its
    /// whiteouts, and stays in the workdir if another writer put anything
    /// else in it, as overlayfs leaves a cleanup it cannot finish.
    fn exchange_in<T>(
        &self,
        dir: &OverlayPath,
        name: &str,
        make: impl FnOnce(&OverlayPath, &str) -> Result<T, Errno>,
    ) -> Result<T, Errno> {
        let (work, temp) = self.tempname()?;
        let value = make(work, &temp)
            .and_then(|value| {
                work.do_rename(&temp, dir, name, Some(RenameFlag::Exchange))?;
                Ok(value)
            })
            .inspect_err(|_| self.cleanup_temp(work, &temp))?;
        self.cleanup_temp(work, &temp);
        Ok(value)
    }

    /// An empty directory marked opaque, exchanged in for what stands at `name` in
    /// `dir`, as overlayfs's `ovl_clear_empty` does, so the view shows it empty
    /// throughout. A dentry naming a directory there no longer matches, so the next
    /// walk finds the one exchanged in, should what follows fail.
    pub(in super::super) fn clear_empty(&self, dir: &OverlayPath, name: &str) -> Result<(), Errno> {
        self.exchange_in(dir, name, mkdir_opaque)
    }

    /// Whether the upper holds what `dentry` names, read from what its entry
    /// keeps, as `ovl_dentry_upper` answers.
    fn upper_holds(&self, dentry: &Dentry) -> bool {
        let Some(inode) = dentry.inode() else {
            return false;
        };
        match OverlayFileInode::of(&inode) {
            Some(oi) => self.is_in_upper(&oi.real()),
            None => OverlayDirInode::of(&inode).is_some_and(|oi| oi.level()[UPPER].is_some()),
        }
    }

    /// Take `name` out of the view: a whiteout over any Layer that keeps
    /// it, which also takes the upper's own entry away, or else only the
    /// upper's entry, as overlayfs's `ovl_do_remove` chooses. A directory
    /// whose upper holds whiteouts, as `upper_whiteouts` says, is first
    /// replaced by an empty one, as overlayfs's `ovl_clear_empty` does, so it
    /// removes as an empty directory.
    fn do_remove(
        &self,
        dir: &ViewDir,
        dentry: &Dentry,
        upper_whiteouts: bool,
    ) -> Result<(), Errno> {
        let name = &dentry.name();
        let level = dir.level();
        let shown_below = ovl_lower_positive(&level, name);
        let upper_holds = self.upper_holds(dentry);
        if upper_whiteouts {
            self.clear_empty(layer_dir(&level, UPPER)?, name)?;
        }
        match (shown_below, upper_holds) {
            (true, _) => self.cleanup_and_whiteout(&self.upper_dir(dir)?, name),
            (false, true) => ovl_cleanup(layer_dir(&level, UPPER)?, name),
            (false, false) => Err(Errno::NotFound),
        }
    }

    /// Open the file `child` names in `dir` on the Layer's dentry its inode
    /// keeps, copied up first for a change, as `ovl_open` does. A lower Layer's
    /// file opened to read reads the upper's once a copy up makes one.
    pub(in super::super) fn open(
        &self,
        dir: &ViewDir,
        child: &Dentry,
        how: &OpenHow,
    ) -> Result<Box<dyn FileOperations>, Errno> {
        let inode = child.inode().ok_or(Errno::NotFound)?;
        let oi = OverlayFileInode::of(&inode).ok_or(Errno::IsADirectory)?;
        let real = oi.path_real();
        if self.is_in_upper(real.dentry()) {
            return real.open_realfile(how);
        }
        if !(how.write || how.truncate) {
            let file = real.open_realfile(how)?;
            return Ok(ovl_file(file, real.dentry().clone(), oi));
        }
        self.copy_up_file(dir, child, how.truncate)?;
        oi.path_real().open_realfile(how)
    }

    /// Make the file `name`, where the view shows nothing, in the upper.
    pub(in super::super) fn create(&self, dir: &ViewDir, name: &str) -> Result<(), Errno> {
        let upper_dir = self.upper_dir(dir)?;
        if upper_dir.is_whiteout(name) {
            self.exchange_in(&upper_dir, name, |work, temp| work.do_create(temp))
        } else {
            upper_dir.do_create(name)
        }
    }

    /// A directory made where a lower Layer holds the parent is marked opaque,
    /// as `ovl_create_upper` marks one beneath a merged parent, so what that
    /// Layer keeps there, under this spelling or another a whiteout hides,
    /// never shows in it. It is marked in the workdir first, so none is seen
    /// without its mark.
    pub(in super::super) fn mkdir(&self, dir: &ViewDir, name: &str) -> Result<(), Errno> {
        let upper_dir = self.upper_dir(dir)?;
        if upper_dir.is_whiteout(name) {
            return self.clear_empty(&upper_dir, name);
        }
        if !holds_lower(&dir.level()) {
            return upper_dir.do_mkdir(name);
        }
        let (work, temp) = self.tempname()?;
        mkdir_opaque(work, &temp)
            .and_then(|()| work.do_rename(&temp, &upper_dir, name, Some(RenameFlag::NoReplace)))
            .inspect_err(|_| self.cleanup_temp(work, &temp))
    }

    pub(in super::super) fn rmdir(&self, dir: &ViewDir, dentry: &Dentry) -> Result<(), Errno> {
        let upper_whiteouts = self
            .check_empty_dir(dentry)?
            .ok_or(Errno::DirectoryNotEmpty)?;
        self.do_remove(dir, dentry, upper_whiteouts)
    }

    /// A link is removed as itself, wherever it points.
    pub(in super::super) fn unlink(&self, dir: &ViewDir, dentry: &Dentry) -> Result<(), Errno> {
        self.do_remove(dir, dentry, false)
    }

    /// Whether what `source` names, of kind `kind`, can move at all, as
    /// `ovl_can_move` reads the dentry's entry: a directory only when the upper
    /// alone holds it, a file always, once copied up, and anything else only from
    /// the upper.
    fn can_move(&self, source: &Dentry, kind: FileType) -> Result<bool, Errno> {
        if kind == FileType::Dir {
            let level = self.dir(source)?.level();
            return Ok(level[UPPER].is_some() && !holds_lower(&level));
        }
        Ok(kind == FileType::RegFile || self.upper_holds(source))
    }

    /// A directory moves only when the upper alone holds it; moving one
    /// out of a lower Layer would mean copying up everything beneath it,
    /// so it is refused as crossing devices, as overlayfs refuses it
    /// without `redirect_dir`; so is a link or another kind a lower Layer
    /// holds, which no copy up can make. What the view holds at `new` is
    /// checked as rename(2) checks it. A directory moved into one a lower
    /// Layer also shows is marked opaque before it moves, and the source leaves
    /// a whiteout as it moves when a lower Layer still shows it, as
    /// overlayfs's `ovl_rename` does.
    pub(in super::super) fn rename(
        &self,
        old_dir: &ViewDir,
        old: &Dentry,
        new_dir: &ViewDir,
        new: &Dentry,
    ) -> Result<(), Errno> {
        let (old_name, new_name) = (&old.name(), &new.name());
        let old_level = old_dir.level();
        let kind = old.file_type()?;
        let new_level = new_dir.level();
        let is_dir = kind == FileType::Dir;
        // What cannot move answers first, as `ovl_rename_start` asks
        // `ovl_can_move` before it looks at what would be replaced.
        if !self.can_move(old, kind)? {
            return Err(Errno::CrossesDevices);
        }
        // Only an empty directory is replaced.
        let upper_whiteouts = if new.file_type() == Ok(FileType::Dir) {
            self.check_empty_dir(new)?.ok_or(Errno::DirectoryNotEmpty)?
        } else {
            false
        };
        let shown_below = ovl_lower_positive(&old_level, old_name);
        if kind == FileType::RegFile {
            self.copy_up_file(old_dir, old, false)?;
        }
        let new_upperdir = self.upper_dir(new_dir)?;
        // A directory holding only whiteouts is replaced by an empty one first,
        // as `ovl_rename_upper` calls `ovl_clear_empty` for a list not empty.
        if upper_whiteouts {
            self.clear_empty(&new_upperdir, new_name)?;
        }
        let old_upperdir = old_dir.level()[UPPER].clone().ok_or(Errno::NotFound)?;
        // Nothing below shows a directory the upper alone holds, so a mark left
        // on one by a move that then fails changes nothing, as `ovl_rename`
        // leaves it.
        if is_dir && holds_lower(&new_level) {
            old_upperdir.open_dir(old_name)?.set_opaque()?;
        }
        let onto_whiteout = new_upperdir.is_whiteout(new_name);
        let flags = match (shown_below, onto_whiteout) {
            (true, true) => Some(RenameFlag::Exchange),
            (true, false) => Some(RenameFlag::Whiteout),
            (false, true) if is_dir => Some(RenameFlag::Exchange),
            _ => None,
        };
        old_upperdir.do_rename(old_name, &new_upperdir, new_name, flags)?;
        #[cfg(test)]
        super::super::testing::landed_in_upper();
        // The move landed, and a whiteout over nothing changes no answer, so one
        // that cannot go stays, as `ovl_rename` takes no answer from the
        // `ovl_cleanup` that ends it.
        if flags == Some(RenameFlag::Exchange) && !shown_below {
            let _ = old_upperdir.do_unlink(old_name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filesystem::{Filesystem, Tmpfs};

    // The directory is held where the whiteout stands built and what it would
    // hide is still to be asked, as another call holds it at a run's deadline.
    // @behavior FS-250
    #[test]
    fn a_removal_cut_short_leaves_no_whiteout_in_the_workdir() {
        let instance = || Filesystem::new(Tmpfs::new()).expect("the instance must stand");
        let fs =
            OverlayFs::new(vec![instance()], Some(instance())).expect("the Overlay must stack");
        let (work, _) = fs.tempname().expect("the workdir must name a change");
        work.do_mkdir("dir").expect("the directory must be made");
        let dir = work.open_dir("dir").expect("the directory must open");
        let guard = dir.dentry().inode_lock().expect("the lock must be taken");
        let result = fs.cleanup_and_whiteout(&dir, "name");
        drop(guard);
        let left = work.entries().expect("the workdir must list");
        let left: Vec<_> = left.into_iter().map(|entry| entry.name).collect();
        assert_eq!(
            (result.is_err(), left),
            (true, vec!["dir".to_string()]),
            "a removal through an Overlay whose directory cannot be asked must fail and leave \
             nothing it built in the upper"
        );
    }
}
