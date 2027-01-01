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

/// The names the Layers already listed hold, to tell which name below one of
/// them may answer for under another spelling.
#[derive(Default)]
struct ListedNames {
    names: HashSet<String>,
    beyond_ascii: bool,
}

impl ListedNames {
    fn insert(&mut self, name: &str) {
        self.beyond_ascii |= !name.is_ascii();
        self.names.insert(name.to_lowercase());
    }

    /// Whether a Layer folding names may take `name` for one listed. Between
    /// ASCII names only case can differ. Beyond them each filesystem has its own
    /// rules, as two Unicode forms of one letter, so any two may be one.
    fn may_answer_for(&self, name: &str) -> bool {
        let beyond_ascii = self.beyond_ascii || !name.is_ascii();
        !self.names.is_empty() && (beyond_ascii || self.names.contains(&name.to_lowercase()))
    }
}

impl OverlayFs {
    /// Each Layer's entries topmost first, a name a Layer above shows or whites
    /// out taken once. A name a lower Layer above may answer for under another
    /// spelling is looked up; the upper is a Tmpfs, which answers for none.
    fn read_merged(&self, level: &Level) -> Result<MergedEntries, Errno> {
        let mut merged = MergedEntries {
            entries: Vec::new(),
            upper_whiteouts: false,
        };
        let mut name_set: HashSet<String> = HashSet::new();
        let mut above = ListedNames::default();
        for (index, dir) in level.iter().enumerate() {
            let Some(dir) = dir else { continue };
            let entries = dir.entries()?;
            let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
            for entry in entries {
                // A whiteout lists as a device, as overlayfs's `ovl_fill_merge`
                // reads `DT_CHR` before asking.
                let whiteout = entry.file_type == FileType::Chrdev && dir.is_whiteout(&entry.name);
                merged.upper_whiteouts |= whiteout && index == UPPER;
                if !name_set.insert(entry.name.clone()) || whiteout {
                    continue;
                }
                if !above.may_answer_for(&entry.name) || self.shows(level, index, &entry.name)? {
                    merged.entries.push(entry);
                }
            }
            if index != UPPER {
                names.iter().for_each(|name| above.insert(name));
            }
        }
        Ok(merged)
    }

    /// Whether the view shows at `name` what the Layer at `index` stores there.
    fn shows(&self, level: &Level, index: usize, name: &str) -> Result<bool, Errno> {
        Ok(self
            .lookup_layer(level, name)?
            .is_some_and(|(at, entry)| at == index && entry.stored_name() == name))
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
