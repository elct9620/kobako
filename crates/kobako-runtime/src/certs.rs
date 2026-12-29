//! The certificates the host trusts, loaded once per process apart from the
//! network that verifies by them, as Linux's `certs/` loads its own.

use std::sync::{Arc, LazyLock};

use rustls::crypto::CryptoProvider;
use rustls_platform_verifier::Verifier;

static PLATFORM: LazyLock<Option<(Arc<CryptoProvider>, Arc<Verifier>)>> = LazyLock::new(|| {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = Verifier::new(provider.clone()).ok()?;
    Some((provider, Arc::new(verifier)))
});

/// The OS's store and the provider verifying against it, built once per
/// process, `None` where the platform offers no store. Its first build reads
/// the environment, `SSL_CERT_FILE` on Linux among it, so it is built as the
/// first egress entry is made, on the Host App's thread, rather than within a
/// handshake beside another reading it; a later change to that environment is
/// not seen.
pub(crate) fn load_platform_verifier() -> Option<&'static (Arc<CryptoProvider>, Arc<Verifier>)> {
    PLATFORM.as_ref()
}
