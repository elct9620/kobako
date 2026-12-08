//! The Ruby face of the network a Sandbox is built on: `Kobako::Network`
//! holds the Mock a Host App's test hands in place of the host's own stack
//! and resolver.

mod mock;

use magnus::{prelude::*, Error as MagnusError, RModule};

pub(super) use mock::MockNet;

/// Defines `Kobako::Network` and the Mock beneath it.
pub(super) fn register(kobako: RModule) -> Result<(), MagnusError> {
    let network = kobako.define_module("Network")?;
    mock::register(network)
}
