use std::sync::Arc;

use kobako_runtime::limits::Limits;
use kobako_runtime::net::{HostInet, Resolver, Stack};
use kobako_runtime::profile::Profile;

/// Per-Sandbox caps and profile, the counterpart of the Ruby
/// `SandboxOptions` value object.
///
/// It holds the runtime's own types, as the wasmtime driver's `Config` does,
/// and names no engine's: an engine a host can take out leaves the SDK
/// buildable.
#[derive(Clone)]
#[non_exhaustive]
pub struct Options {
    /// The caps every invocation runs under; `None` on any of them means no
    /// cap.
    pub limits: Limits,
    /// Requested isolation floor; the driver declares its profile and
    /// construction fails below the floor.
    pub profile: Profile,
    /// The network stack the guest's sockets dial through, beneath every
    /// rule its entries make: the host's own unless a test hands a `Mock`.
    pub stack: Arc<dyn Stack>,
    /// What the guest's lookups ask upstream, beneath every rule its
    /// entries make: the host's own unless a test hands a `Mock`.
    pub resolver: Arc<dyn Resolver>,
    /// The share of runs, from 0 to 1, recorded whole; each recorded run's
    /// `Execution` carries its events.
    pub sample_rate: f64,
    /// Whether a recorded run keeps what it carries beside its shape: each
    /// call's and yield's arguments and result, the run's source or argv,
    /// its result, and its output. Off by default, since content holds
    /// whatever the host app handed the guest.
    pub trace_content: bool,
}

impl Default for Options {
    /// Secure by default: the runtime's default caps, the hermetic floor,
    /// and the host's own network. Every run is recorded, its content left
    /// out.
    fn default() -> Self {
        Options {
            limits: Limits::default(),
            profile: Profile::default(),
            stack: Arc::new(HostInet),
            resolver: Arc::new(HostInet),
            sample_rate: 1.0,
            trace_content: false,
        }
    }
}
