//! The resource table preview2 hands the guest its handles from: wasmtime's
//! `ResourceTable`, with each file its handles keep open counted against the
//! open files until the last of them is gone, as Linux's `RLIMIT_NOFILE`
//! counts a descriptor until its `close`.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use kobako_runtime::Errno;
use kobako_runtime::vfs::OpenFiles;
use wasmtime::component::{Resource, ResourceTable};

use crate::invocation::Invocation;

/// The room one file takes against the open files, taken before the file
/// opens, as Linux's `get_unused_fd_flags` counts it before the walk. Dropped,
/// whether unused or with the handle that held it, it gives the count back.
pub(crate) struct FileRoom(OpenFiles);

impl Drop for FileRoom {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// The handles one Invocation holds and the room each file among them takes,
/// as a Linux process's `files_struct` keeps its descriptors beside
/// `open_fds`; the resources themselves know nothing of their room, as a
/// `struct file` knows nothing of its descriptor.
pub(crate) struct Table {
    resources: ResourceTable,
    /// The room each handle holding a file takes, by the handle's number;
    /// every handle keeping one file open shares its room.
    files: BTreeMap<u32, Arc<FileRoom>>,
    open_files: OpenFiles,
}

impl Table {
    /// A table holding nothing, counting its files against `open_files`.
    pub(crate) fn new(open_files: OpenFiles) -> Self {
        Self {
            resources: ResourceTable::new(),
            files: BTreeMap::new(),
            open_files,
        }
    }

    /// The room a host-side producer's file takes, as a socket's, a
    /// lookup's, or an exchange's does: none past the open file limit, which
    /// each WIT answers with its own code, as Linux's `socket()` answers
    /// EMFILE.
    pub(crate) fn reserve_producer(&self) -> Option<FileRoom> {
        self.reserve_file().ok()
    }

    /// The room a file takes, refused as EMFILE past the open file limit or
    /// a full table, before the file opens.
    pub(crate) fn reserve_file(&self) -> Result<FileRoom, Errno> {
        if self.resources.len() >= self.resources.max_capacity() {
            return Err(Errno::TooManyOpenFiles);
        }
        self.open_files.open()?;
        Ok(FileRoom(self.open_files.clone()))
    }

    /// Hand out a handle for `resource`, a file opened into `room`, or one
    /// going on in the room `take` gave.
    pub(crate) fn install<T: Any + Send>(
        &mut self,
        room: impl Into<Arc<FileRoom>>,
        resource: T,
    ) -> Resource<T> {
        let handle = self
            .resources
            .push(resource)
            .expect("the room was taken while the table had space");
        self.files.insert(handle.rep(), room.into());
        handle
    }

    /// Hand out a handle for `resource`, which keeps open what `holder` does
    /// and may outlive it. The two share one room, given back with the last
    /// of them, as a descriptor `dup` copied keeps one `struct file` open.
    pub(crate) fn share<T: Any + Send, H: 'static>(
        &mut self,
        resource: T,
        holder: &Resource<H>,
    ) -> wasmtime::Result<Resource<T>> {
        let handle = self.push(resource)?;
        if let Some(room) = self.files.get(&holder.rep()).cloned() {
            self.files.insert(handle.rep(), room);
        }
        Ok(handle)
    }

    /// Hand out a handle for `resource`, a view that holds no file of its
    /// own; past the table's capacity it traps, since no WIT constructor has
    /// an error for it.
    pub(crate) fn push<T: Any + Send>(&mut self, resource: T) -> wasmtime::Result<Resource<T>> {
        Ok(self.resources.push(resource)?)
    }

    /// Hand out a handle for `resource` as a child of `parent`, which cannot
    /// be dropped while it lives, as the WIT has a parent's drop trap.
    pub(crate) fn push_child<T: Any + Send, P: 'static>(
        &mut self,
        resource: T,
        parent: &Resource<P>,
    ) -> wasmtime::Result<Resource<T>> {
        Ok(self.resources.push_child(resource, parent)?)
    }

    /// Whether `parent` still has a child of kind `T`.
    pub(crate) fn has_child<T: Any, P: 'static>(&self, parent: &Resource<P>) -> bool {
        self.resources
            .iter_children(parent)
            .is_ok_and(|mut children| children.any(|child| child.is::<T>()))
    }

    /// The resource `handle` stands for. A handle of another kind traps, as
    /// the Canonical ABI traps on a handle of the wrong type.
    pub(crate) fn get<T: Any>(&self, handle: &Resource<T>) -> wasmtime::Result<&T> {
        Ok(self.resources.get(handle)?)
    }

    pub(crate) fn get_mut<T: Any>(&mut self, handle: &Resource<T>) -> wasmtime::Result<&mut T> {
        Ok(self.resources.get_mut(handle)?)
    }

    /// Take `handle` out of the table with the file it held, both at once, as
    /// Linux's `close` frees a descriptor and its room together. A handle of
    /// another kind or one whose children still live traps and stays, as
    /// the Canonical ABI traps on a handle of the wrong type, and the WIT on
    /// a parent dropped first.
    pub(crate) fn delete<T: Any>(&mut self, handle: Resource<T>) -> wasmtime::Result<T> {
        self.take(handle).map(|(resource, _)| resource)
    }

    /// Take `handle` out of the table as `delete` does, with the room of the
    /// file it held, for the resource that goes on holding it.
    pub(crate) fn take<T: Any>(
        &mut self,
        handle: Resource<T>,
    ) -> wasmtime::Result<(T, Option<Arc<FileRoom>>)> {
        self.get(&handle)?;
        let index = handle.rep();
        let resource = self.resources.delete(handle)?;
        Ok((resource, self.files.remove(&index)))
    }
}

impl Invocation {
    pub(super) fn table_mut(&mut self) -> &mut Table {
        self.wasi_mut().table_mut()
    }
}

/// `handle` named once more, as a guest names one handle in each call it
/// makes on it.
#[cfg(test)]
pub(crate) fn again<T: 'static>(handle: &Resource<T>) -> Resource<T> {
    Resource::new_borrow(handle.rep())
}

/// `handle` given up, as a guest hands it to a call taking it as its own.
#[cfg(test)]
pub(crate) fn owned<T: 'static>(handle: &Resource<T>) -> Resource<T> {
    Resource::new_own(handle.rep())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Held;
    struct Other;

    #[test]
    fn a_delete_as_another_kind_keeps_the_handle_and_its_file() {
        let mut table = Table::new(OpenFiles::new(Some(1)));
        let room = table.reserve_file().expect("one file is left");
        let held = table.install(room, Held);
        let wrong = table
            .delete(Resource::<Other>::new_own(held.rep()))
            .is_err();
        let kept = table.get(&held).is_ok();
        let still_full = table.reserve_file().is_err();
        let deleted = table.delete(held).is_ok();
        let freed = table.reserve_file().is_ok();
        assert!(
            wrong && kept && still_full && deleted && freed,
            "a delete of a handle as another kind must fail and keep the handle and its file, \
             and a delete as its own kind must give the file back"
        );
    }
}
