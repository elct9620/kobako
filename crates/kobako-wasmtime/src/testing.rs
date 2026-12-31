//! Host directories the crate's tests stage, and the links they stage
//! beneath a bind mount.

use std::ops::Deref;
use std::path::{Path, PathBuf};

/// A fresh host directory of the test's own, `kobako-{name}-{pid}` beneath
/// the host's temporary directory, removed when it drops. `name` is unique
/// among the crate's tests, so tests running at once never share one.
pub(crate) struct HostDir(pub(crate) PathBuf);

impl HostDir {
    pub(crate) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("kobako-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("the host directory must be created");
        Self(path)
    }
}

impl Deref for HostDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for HostDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for HostDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Make a host link at `at` leading to `target`, spelled as a unix path.
/// Windows makes a link to a directory apart from one to a file, so there
/// the kind follows what `target` names now, a file where nothing stands,
/// and `target` takes the host's separator.
pub(crate) fn symlink(target: impl AsRef<Path>, at: impl AsRef<Path>) {
    let (target, at) = (target.as_ref(), at.as_ref());
    #[cfg(unix)]
    let result = std::os::unix::fs::symlink(target, at);
    #[cfg(windows)]
    let result = {
        let target = std::path::PathBuf::from(target.to_string_lossy().replace('/', "\\"));
        let beside = at.parent().unwrap_or(Path::new(""));
        if beside.join(&target).is_dir() {
            std::os::windows::fs::symlink_dir(&target, at)
        } else {
            std::os::windows::fs::symlink_file(&target, at)
        }
    };
    result.unwrap_or_else(|err| {
        panic!(
            "the host must make a link at {} to {}: {err}; a Windows host makes one only \
             in Developer Mode or with the privilege to create symbolic links",
            at.display(),
            target.display()
        )
    });
}
