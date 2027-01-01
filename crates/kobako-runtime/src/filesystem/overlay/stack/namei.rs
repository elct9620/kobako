//! Finding what the view shows at a name, as overlayfs's `namei.c` looks
//! a name up in each layer and merges the directories it finds.

use std::sync::Arc;

use super::super::super::{Errno, FileType, InodeOperations, Kstat};
use super::super::inode::{OverlayDirInode, OverlayFileInode, ovl_inode_init};
use super::super::path::OverlayPath;
use super::{LayerEntry, Level, OverlayFs, Presence, UPPER, layer_dir, presence_of};
use crate::vfs::{Dentry, Inode};

/// The entry or whiteout the topmost of `layers` to hold one shows at `name`,
/// and that Layer's place, each Layer asked once.
fn topmost_presence(
    layers: &[Option<OverlayPath>],
    name: &str,
) -> Result<Option<(usize, Presence)>, Errno> {
    for (index, dir) in layers.iter().enumerate() {
        let Some(dir) = dir else {
            continue;
        };
        match presence_of(dir, name)? {
            Presence::Nothing => {}
            presence => return Ok(Some((index, presence))),
        }
    }
    Ok(None)
}

/// Whether a Layer below the upper shows `name` in `level`, as
/// `ovl_lower_positive` finds out whether a removal must leave a whiteout. A Layer
/// that cannot answer is taken to hold something, so nothing below shows through.
pub(super) fn ovl_lower_positive(level: &Level, name: &str) -> bool {
    matches!(
        topmost_presence(&level[UPPER + 1..], name),
        Ok(Some((_, Presence::Entry(_)))) | Err(_)
    )
}

impl OverlayFs {
    /// The topmost Layer holding an entry at `name` in the directory `level`, and
    /// that entry, as `ovl_lookup_layers` walks them. A Layer storing it under
    /// another spelling has the Layers above asked for that one, where a change
    /// to it stands; overlayfs refuses such a mix of Layers instead.
    pub(in super::super) fn lookup_layer(
        &self,
        level: &Level,
        name: &str,
    ) -> Result<Option<(usize, LayerEntry)>, Errno> {
        let mut result = None;
        let mut name = name.to_string();
        let mut layers = level.as_slice();
        while let Some((index, presence)) = topmost_presence(layers, &name)? {
            let Presence::Entry(entry) = presence else {
                return Ok(None);
            };
            let stored_name = entry.stored_name().to_string();
            result = Some((index, entry));
            if stored_name == name {
                break;
            }
            name = stored_name;
            layers = &layers[..index];
        }
        Ok(result)
    }

    /// The directory `name` in `level`, from the directory `top` a Layer at `at`
    /// showed: each Layer's own directory there, merged downward until a Layer
    /// holds something else there, hides it, or marks its directory opaque, as
    /// overlayfs merges only directories. One a Layer stores under another
    /// spelling is a directory of its own, which the view shows by that name.
    fn lookup_layers(
        &self,
        level: &Level,
        name: &str,
        (at, top): (usize, LayerEntry),
    ) -> Result<Level, Errno> {
        let mut dir_level = vec![None; level.len()];
        let top = layer_dir(level, at)?.beneath(top.dentry);
        let opaque = top.is_opaque();
        dir_level[at] = Some(top);
        if opaque {
            return Ok(dir_level);
        }
        for (index, dir) in level.iter().enumerate().skip(at + 1) {
            let Some(dir) = dir else {
                continue;
            };
            match presence_of(dir, name)? {
                Presence::Entry(entry) if entry.stored_name() != name => {}
                Presence::Entry(entry) if entry.file_type() == Ok(FileType::Dir) => {
                    let inner = dir.beneath(entry.dentry);
                    let opaque = inner.is_opaque();
                    dir_level[index] = Some(inner);
                    if opaque {
                        break;
                    }
                }
                Presence::Entry(_) | Presence::Whiteout => break,
                Presence::Nothing => {}
            }
        }
        Ok(dir_level)
    }

    /// What the view reports for the directory `level`, as `ovl_getattr`
    /// reports a merged one: what its topmost Layer reports, under the identity
    /// of the topmost lower Layer showing it, as `ovl_path_lower` finds it, so
    /// copying it up leaves the identity as it was, and one name.
    pub(in super::super) fn dir_getattr(&self, level: &Level) -> Result<Kstat, Errno> {
        let mut layers = level.iter().flatten();
        let topmost = layers.next().ok_or(Errno::NotFound)?.getattr()?;
        Ok(match layers.next() {
            Some(lower) => {
                let lower = lower.getattr()?;
                topmost.with_identity(lower.dev, lower.ino).with_nlink(1)
            }
            None => topmost,
        })
    }

    /// The inode of `entry`, what the Layer at `index` shows at `name`, answered
    /// for by `ops_of` of its kind, keeping what the lookup found, as `ovl_lookup`
    /// fills `ovl_inode_params` for `ovl_get_inode` under the directory's lock. A
    /// directory one Layer shows stays unmerged, so it keeps what that Layer's
    /// lookup recorded and nothing more is asked of the Layer.
    pub(in super::super) fn lookup(
        &self,
        level: &Level,
        name: &str,
        (index, entry): (usize, LayerEntry),
        ops_of: impl Fn(FileType) -> Arc<dyn InodeOperations>,
    ) -> Result<Arc<Inode>, Errno> {
        let kind = entry.file_type()?;
        let ops = ops_of(kind);
        if kind != FileType::Dir {
            let inode = self.file_inode(index, &entry.dentry, ops)?;
            let real = layer_dir(level, index)?.beneath(entry.dentry);
            ovl_inode_init(&inode, OverlayFileInode::new(real));
            return Ok(inode);
        }
        let dir_level = self.lookup_layers(level, name, (index, entry))?;
        let inode = match dir_level.iter().flatten().count() {
            1 => {
                let real = layer_dir(&dir_level, index)?.dentry();
                let inode = real.inode().ok_or(Errno::NotFound)?;
                inode.with_ops(ops)
            }
            _ => Inode::new(&self.dir_getattr(&dir_level)?, ops),
        };
        ovl_inode_init(&inode, OverlayDirInode::new(dir_level));
        Ok(inode)
    }

    /// The inode of the entry `real` in the Layer at `index`, answered for by
    /// `ops`. A hard link in a lower Layer keeps no identity beneath an upper,
    /// as `ovl_hash_bylower` shares no inode for one a copy up would break, so
    /// its names stay two entries of the view. With no upper nothing copies up.
    fn file_inode(
        &self,
        index: usize,
        real: &Dentry,
        ops: Arc<dyn InodeOperations>,
    ) -> Result<Arc<Inode>, Errno> {
        let inode = real.inode().ok_or(Errno::NotFound)?;
        let breaks = self.has_upper() && index != UPPER && real.getattr()?.nlink > 1;
        Ok(if breaks {
            Inode::new(&Kstat::new(inode.file_type(), 0), ops)
        } else {
            inode.with_ops(ops)
        })
    }
}
