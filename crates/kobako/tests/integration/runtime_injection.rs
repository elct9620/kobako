//! Integration coverage for the engine seam: a Sandbox driven by a
//! runtime the caller supplied rather than the bundled wasmtime one.
//!
//! `kobako-runtime` is where the contract lives, and the point of these
//! tests is that satisfying it is enough — nothing above the contract
//! names an engine type, so a host that brings its own engine keeps the
//! whole SDK (Catalog, Handles, snippet replay) unchanged.

use std::sync::{Arc, Mutex};

use kobako_runtime::dispatch::DispatchHandler;
use kobako_runtime::grant::Grant;
use kobako_runtime::runtime::{Entry, Runtime, SealedPreamble};
use kobako_runtime::snapshot::{Capture, Completion, Snapshot, Usage};
use kobako_transport::envelope::{Outcome, Preamble};

use kobako::{Error, Options, Profile, RunPayload, Sandbox};

/// A runtime that runs no wasm: it answers every invocation with one
/// canned outcome and records the bound paths it was driven with.
struct AnswersOneOutcome {
    payload: Vec<u8>,
    profile: Profile,
    bound: Arc<Mutex<Vec<Vec<String>>>>,
}

impl AnswersOneOutcome {
    fn new(payload: Vec<u8>, profile: Profile) -> Self {
        AnswersOneOutcome {
            payload,
            profile,
            bound: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl Runtime for AnswersOneOutcome {
    fn invoke(
        &self,
        _entry: Entry<'_>,
        preamble: &SealedPreamble,
        _handler: Option<Arc<dyn DispatchHandler>>,
        _grants: &[Grant],
        _recorder: Option<Arc<dyn kobako_runtime::Recorder>>,
    ) -> Result<Snapshot, kobako_runtime::error::InvokeError> {
        let preamble = Preamble::decode(&preamble.bytes()?).expect("a Preamble the SDK sealed");
        self.bound.lock().unwrap().push(preamble.bindings.paths);
        Ok(Snapshot::new(
            Completion::Outcome(Outcome::Ok(self.payload.clone().into())),
            Capture::default(),
            Capture::default(),
            Usage::default(),
        ))
    }

    fn profile(&self) -> Profile {
        self.profile
    }
}

// @behavior RT-052
#[test]
fn an_injected_runtime_drives_an_invocation_the_sandbox_set_up() {
    let engine = AnswersOneOutcome::new(vec![0x2a], Profile::Hermetic);
    let bound = engine.bound.clone();
    let mut sandbox = Sandbox::with_runtime(engine, Profile::Hermetic)
        .expect("a hermetic engine meets the floor");
    sandbox.bind_fillable("MyService::KV").unwrap();

    let execution = sandbox
        .run("App", RunPayload::from_bytes(vec![0x01]))
        .unwrap();

    assert_eq!(
        (execution.payload().unwrap(), bound.lock().unwrap().len()),
        (&[0x2a][..], 1),
        "a Sandbox over a caller's engine must drive that engine once per invocation \
         and hand back the outcome it produced"
    );
}

// @behavior RT-053
#[test]
fn an_injected_runtime_carries_the_registrations_the_sandbox_sealed() {
    let engine = AnswersOneOutcome::new(Vec::new(), Profile::Hermetic);
    let bound = engine.bound.clone();
    let mut sandbox = Sandbox::with_runtime(engine, Profile::Hermetic).unwrap();
    sandbox.bind_fillable("MyService::KV").unwrap();

    sandbox.eval("1").unwrap();

    assert_eq!(
        bound.lock().unwrap()[0],
        vec!["MyService::KV".to_string()],
        "an engine behind the contract must be handed the sealed catalog's bindings, \
         since registration is the Sandbox's and never the engine's"
    );
}

// @behavior RT-012
#[test]
fn a_runtime_declaring_less_than_the_requested_floor_is_refused() {
    let engine = AnswersOneOutcome::new(Vec::new(), Profile::Permissive);

    let refusal = Sandbox::with_runtime(engine, Profile::Hermetic);

    assert!(
        matches!(refusal, Err(Error::Setup(_))),
        "an engine declaring a profile below the requested floor must fail construction, \
         so a host never runs untrusted code under less isolation than it asked for"
    );
}

// @behavior RT-014
#[test]
fn a_runtime_declaring_more_than_the_requested_floor_is_accepted() {
    let engine = AnswersOneOutcome::new(Vec::new(), Profile::Hermetic);

    assert!(
        Sandbox::with_runtime(engine, Profile::Permissive).is_ok(),
        "the request is a floor, not an equality, so an engine stricter than asked for \
         must still construct"
    );
}

// @behavior RT-009
#[test]
fn the_default_options_floor_reaches_the_bundled_driver_unchanged() {
    assert_eq!(
        Options::default().profile,
        Profile::Hermetic,
        "a Sandbox built without stating a profile must ask for the hermetic floor, \
         so the strongest profile is the one a caller gets by saying nothing"
    );
}
