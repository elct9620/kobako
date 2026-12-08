//! The backends a network namespace reaches the host through, which a Host
//! App may replace, as gVisor picks one network stack for each sandbox.

use std::sync::Arc;

use super::lookup::Resolver;
use super::stack::{HostInet, Stack};

/// The network stack that dials and the resolver that answers names, one
/// pair for every entry of an Invocation's network. Both stand beneath the
/// socket layer's rules, so each is handed only what those rules admitted:
/// a stack dials a real address the filter let through, and every address
/// a resolver answers is judged again at connect. The L7 proxy's sender is
/// not among them, since the rules hold only while it dials through the
/// connector kobako hands it.
#[derive(Clone)]
pub struct Backends {
    stack: Arc<dyn Stack>,
    resolver: Arc<dyn Resolver>,
}

impl Backends {
    /// Dial through `stack` and look names up through `resolver`.
    pub fn new(stack: Arc<dyn Stack>, resolver: Arc<dyn Resolver>) -> Self {
        Self { stack, resolver }
    }

    pub(crate) fn stack(&self) -> &Arc<dyn Stack> {
        &self.stack
    }

    pub(crate) fn resolver(&self) -> &Arc<dyn Resolver> {
        &self.resolver
    }
}

impl Default for Backends {
    /// The host's own sockets and resolver.
    fn default() -> Self {
        let host = Arc::new(HostInet);
        Self::new(host.clone(), host)
    }
}
