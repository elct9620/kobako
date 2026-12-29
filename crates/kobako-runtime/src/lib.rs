//! kobako-runtime — engine-neutral host runtime contract.
//!
//! The surface where a wasm engine implementation and a host frontend
//! meet: the `Runtime` trait, the isolation `Profile` a runtime
//! declares, the Grants it presents to the guest and the Filesystem a
//! Mount places, the socket layer an egress Grant opens with the nameserver
//! and the L7 proxy above it, the neutral per-invocation value types, and the
//! dispatch / yield re-entry traits a frontend supplies. The messages these carry
//! are `kobako-transport`'s, which this crate takes as given.
//! Nothing here depends on an engine or a frontend type — each engine
//! hides its own machinery behind `Runtime`, and each frontend maps
//! these shapes onto its own host-language surface at its boundary, so
//! the engine stays swappable.

mod certs;
pub mod cred;
pub mod dispatch;
pub mod egress;
pub mod endpoint;
mod errno;
pub mod error;
pub mod filesystem;
pub mod fork;
pub mod grant;
mod hashtable;
mod header;
pub mod limits;
mod locking;
pub mod memcg;
pub mod mount;
pub mod net;
pub mod policy;
pub mod profile;
pub(crate) mod reactor;
pub mod runtime;
pub mod sched;
pub mod security;
pub mod snapshot;
pub mod trace;
pub mod vfs;
pub mod wait;
pub mod yielder;

// Every name an engine implementation writes into its own signatures, at
// the crate root: the module path repeats the crate name and adds nothing
// a reader of `kobako_runtime::Runtime` was missing.
pub use dispatch::{Answer, DispatchHandler, Exception};
pub use endpoint::{Calls, GuestInstance};
pub use errno::Errno;
pub use error::{InvokeError, SetupError, Trap};
pub use filesystem::{Bind, DirEntry, FileType, Kstat, Overlay, SeedError, Tmpfs};
pub use grant::{Grant, GrantKind};
pub use mount::{Access, Mount, MountPathError, MountRequest};
pub use policy::Policy;
pub use profile::Profile;
pub use runtime::{ChildPipes, Entry, PROGRAM_NAME, Runtime, SealedPreamble};
pub use sched::{Parker, ThreadParker};
pub use snapshot::{Capture, Completion, Delay, Delays, Snapshot, Usage};
pub use trace::{Recorder, TraceBuffer};
pub use yielder::Yielder;
