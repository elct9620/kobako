//! How many files one Invocation holds open across every table it has, as a
//! Linux process's `RLIMIT_NOFILE` counts each descriptor it holds. A socket
//! is a file too, so every table a Wasm Driver keeps shares one count.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::Errno;

/// The files an Invocation holds, against its limit; each table holding one
/// shares the count.
#[derive(Clone, Debug, Default)]
pub struct OpenFiles {
    count: Arc<AtomicUsize>,
    limit: Option<usize>,
}

impl OpenFiles {
    /// No file held yet, at most `limit` at once; `None` lifts the limit.
    pub fn new(limit: Option<usize>) -> Self {
        Self {
            count: Arc::default(),
            limit,
        }
    }

    /// Whether one more would pass the limit.
    pub fn is_full(&self) -> bool {
        self.limit
            .is_some_and(|limit| self.count.load(Ordering::SeqCst) >= limit)
    }

    /// Hold one more, refused as EMFILE at the limit, as `get_unused_fd_flags`
    /// refuses one past `RLIMIT_NOFILE`.
    pub fn open(&self) -> Result<(), Errno> {
        if self.is_full() {
            Err(Errno::TooManyOpenFiles)
        } else {
            self.count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    /// Give one back, as closing a descriptor does.
    pub fn close(&self) {
        self.count.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_tables_sharing_the_count_meet_one_limit() {
        let one = OpenFiles::new(Some(2));
        let other = one.clone();
        let answers = (one.open(), other.open(), one.open());
        other.close();
        assert_eq!(
            (answers, one.open()),
            ((Ok(()), Ok(()), Err(Errno::TooManyOpenFiles)), Ok(())),
            "OpenFiles cloned for two tables must refuse the third file as EMFILE against a \
             limit of two, and take one again once either closes"
        );
    }
}
