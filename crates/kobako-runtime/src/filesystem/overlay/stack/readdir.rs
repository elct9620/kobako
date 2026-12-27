//! Listing a directory of the view, as overlayfs's `readdir.c` merges each
//! layer's entries and checks a directory is empty before it goes.

use std::collections::HashSet;

use super::super::super::{DirEntry, Errno, FileType};
use super::{Level, OverlayFs, UPPER};
use crate::vfs::Dentry;

/// What a directory of the view lists, and whether its upper holds a
/// whiteout, which overlayfs's `ovl_dir_read_merged` keeps on its list.
struct MergedEntries {
    entries: Vec<DirEntry>,
    upper_whiteouts: bool,
}

impl OverlayFs {
    /// Each Layer's entries topmost first, a name a Layer above shows or whites
    /// out taken once. A name differing only in case from one taken is looked up,
    /// since a Layer above that folds case answers for it.
    fn read_merged(&self, level: &Level) -> Result<MergedEntries, Errno> {
        let mut merged = MergedEntries {
            entries: Vec::new(),
            upper_whiteouts: false,
        };
        let mut taken: HashSet<String> = HashSet::new();
        let mut folded: HashSet<String> = HashSet::new();
        for (index, dir) in level.iter().enumerate() {
            let Some(dir) = dir else { continue };
            for entry in dir.entries()? {
                // A whiteout lists as a device, as overlayfs's `ovl_fill_merge`
                // reads `DT_CHR` before asking.
                let whiteout = entry.file_type == FileType::Chrdev && dir.is_whiteout(&entry.name);
                merged.upper_whiteouts |= whiteout && index == UPPER;
                let taken = !taken.insert(entry.name.clone());
                let in_another_case = !folded.insert(entry.name.to_lowercase()) && !taken;
                if taken || whiteout {
                    continue;
                }
                if !in_another_case || self.shows(level, index, &entry.name)? {
                    merged.entries.push(entry);
                }
            }
        }
        Ok(merged)
    }

    /// Whether the view shows at `name` what the Layer at `index` stores there.
    fn shows(&self, level: &Level, index: usize, name: &str) -> Result<bool, Errno> {
        let found = self.lookup_layer(level, name)?;
        Ok(found.is_some_and(|(at, entry)| at == index && entry.stored_name() == name))
    }

    /// Each Layer's entries topmost first, a name a Layer above shows or
    /// whites out taken once. A lookup left out what an opaque directory hides.
    pub(in super::super) fn dir_read_merged(&self, level: &Level) -> Result<Vec<DirEntry>, Errno> {
        Ok(self.read_merged(level)?.entries)
    }

    /// Whether the directory `dentry` names shows no entry, `None` where it
    /// shows one, and otherwise whether its upper holds whiteouts to clear
    /// first, as `ovl_check_empty_dir` hands `ovl_clear_empty` its list.
    pub(super) fn check_empty_dir(&self, dentry: &Dentry) -> Result<Option<bool>, Errno> {
        let merged = self.read_merged(&self.dir(dentry)?.level())?;
        Ok(merged.entries.is_empty().then_some(merged.upper_whiteouts))
    }
}
