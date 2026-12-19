//! What the runtime refuses before a Filesystem is asked: the Mount's root,
//! an empty or NUL path, and a link leading out of an opened directory.

use super::*;
