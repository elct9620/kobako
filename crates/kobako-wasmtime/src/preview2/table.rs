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

/// One descriptor held against the open files, taken before its file opens, as
/// Linux's `get_unused_fd_flags` counts it before the walk. Dropped, whether
/// unused or with the handle that held it, it gives the count back.
pub(crate) struct HeldFd(OpenFiles);

impl Drop for HeldFd {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// The handles one Invocation holds and the descriptor each file among them
/// takes, as a Linux process's `files_struct` keeps its files beside
/// `open_fds`; the resources themselves know nothing of it, as a `struct file`
/// knows nothing of its descriptor.
pub(crate) struct Table {
    resources: ResourceTable,
    /// The descriptor each handle holding a file takes, by the handle's
    /// number; every handle keeping one file open shares it.
    fds: BTreeMap<u32, Arc<HeldFd>>,
    open_files: OpenFiles,
}

impl Table {
    /// A table holding nothing, counting its files against `open_files`.
    pub(crate) fn new(open_files: OpenFiles) -> Self {
        Self {
            resources: ResourceTable::new(),
            fds: BTreeMap::new(),
            open_files,
        }
    }

    /// The descriptor a host-side producer takes, as a socket, a lookup, or
    /// an exchange does: none past the open file limit, which each WIT
    /// answers with its own code, as Linux's `socket()` answers EMFILE.
    pub(crate) fn reserve_producer(&self) -> Option<HeldFd> {
        self.reserve_file().ok()
    }

    /// The descriptor a file takes, refused as EMFILE past the open file limit or
    /// a full table, before the file opens.
    pub(crate) fn reserve_file(&self) -> Result<HeldFd, Errno> {
        if self.resources.len() >= self.resources.max_capacity() {
            return Err(Errno::TooManyOpenFiles);
        }
        self.open_files.open()?;
        Ok(HeldFd(self.open_files.clone()))
    }

    /// Hand out a handle for `resource`, a file opened into `fd`, or one
    /// going on in the descriptor `take` gave, as `fd_install` does.
    pub(crate) fn install<T: Any + Send>(
        &mut self,
        fd: impl Into<Arc<HeldFd>>,
        resource: T,
    ) -> Resource<T> {
        let handle = self
            .resources
            .push(resource)
            .expect("the descriptor was taken while the table had space");
        self.fds.insert(handle.rep(), fd.into());
        handle
    }

    /// Hand out a handle for `resource`, which keeps open what `holder` does
    /// and may outlive it. The two share one descriptor, given back with the
    /// last of them.
    pub(crate) fn share<T: Any + Send, H: 'static>(
        &mut self,
        resource: T,
        holder: &Resource<H>,
    ) -> wasmtime::Result<Resource<T>> {
        let handle = self.push(resource)?;
        if let Some(fd) = self.fds.get(&holder.rep()).cloned() {
            self.fds.insert(handle.rep(), fd);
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
            .is_ok_and(|mut children| children.any(|child| child.entry().is::<T>()))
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
    /// Linux's `close` frees a descriptor and its file together. A handle of
    /// another kind or one whose children still live traps and stays, as
    /// the Canonical ABI traps on a handle of the wrong type, and the WIT on
    /// a parent dropped first.
    pub(crate) fn delete<T: Any>(&mut self, handle: Resource<T>) -> wasmtime::Result<T> {
        self.take(handle).map(|(resource, _)| resource)
    }

    /// Take `handle` out of the table as `delete` does, with the
    /// descriptor it held, for the resource that goes on holding it.
    pub(crate) fn take<T: Any>(
        &mut self,
        handle: Resource<T>,
    ) -> wasmtime::Result<(T, Option<Arc<HeldFd>>)> {
        self.get(&handle)?;
        let index = handle.rep();
        let resource = self.resources.delete(handle)?;
        Ok((resource, self.fds.remove(&index)))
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
pub(crate) fn own<T: 'static>(handle: &Resource<T>) -> Resource<T> {
    Resource::new_own(handle.rep())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Kind;
    struct Other;

    #[test]
    fn a_delete_as_another_kind_keeps_the_handle_and_its_file() {
        let mut table = Table::new(OpenFiles::new(Some(1)));
        let fd = table.reserve_file().expect("one file is left");
        let handle = table.install(fd, Kind);
        let wrong = table
            .delete(Resource::<Other>::new_own(handle.rep()))
            .is_err();
        let kept = table.get(&handle).is_ok();
        let still_full = table.reserve_file().is_err();
        let deleted = table.delete(handle).is_ok();
        let freed = table.reserve_file().is_ok();
        assert!(
            wrong && kept && still_full && deleted && freed,
            "a delete of a handle as another kind must fail and keep the handle and its file, \
             and a delete as its own kind must give the file back"
        );
    }
}
