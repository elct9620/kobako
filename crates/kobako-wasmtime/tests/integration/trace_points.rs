//! The two spans every Driver writes for a run it is handed a Recorder for:
//! its instantiation, from entering `invoke` to calling the export, and its guest,
//! while the export runs.

use std::sync::Arc;

use crate::support;

use kobako_runtime::trace::{Phase, Recorder, TraceBuffer};
use kobako_runtime::{Entry, Runtime, SealedPreamble};
use kobako_transport::envelope::Preamble;

// @behavior OB-003
#[test]
fn the_instantiation_closes_before_the_guest_starts() {
    let Some(driver) = support::bundled_driver() else {
        return;
    };
    let buffer = Arc::new(TraceBuffer::new());
    driver
        .invoke(
            Entry::eval(|message| message.extend_from_slice(b"1 + 1")),
            &SealedPreamble::new(&Preamble::default()),
            None,
            &[],
            Some(buffer.clone() as Arc<dyn Recorder>),
        )
        .expect("the invocation must start");
    let points: Vec<_> = buffer
        .finish()
        .events
        .iter()
        .map(|event| (event.name, event.phase))
        .collect();
    assert_eq!(
        points,
        [
            ("sandbox:instantiate", Phase::Entry),
            ("sandbox:instantiate", Phase::Exit),
            ("sandbox:guest", Phase::Entry),
            ("sandbox:guest", Phase::Exit),
        ],
        "a Driver handed a Recorder must close sandbox:instantiate before it opens sandbox:guest"
    );
}
