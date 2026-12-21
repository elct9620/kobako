//! A host frontend of its own may answer a guest's Call as unsupported;
//! the bundled guest must then hand its script a refusal it can rescue,
//! rather than a broken exchange. The default frontends serve every Call,
//! so only a handler written here reaches that answer.

use crate::support;

use std::sync::Arc;

use kobako_runtime::{
    Answer, Completion, DispatchHandler, Entry, Exception, Runtime, SealedPreamble, Yielder,
};
use kobako_transport::envelope::{Bindings, Call, CallReply, Outcome, Preamble, Unsupported};

struct ServesNoCall;

impl DispatchHandler for ServesNoCall {
    fn dispatch(
        &self,
        _call: Call<'_>,
        _yielder: &mut dyn Yielder,
    ) -> Result<Answer, Option<Exception>> {
        Ok(Answer::new(CallReply::Unsupported(Unsupported::new(
            "no calls here",
        ))))
    }
}

// @behavior T-279
#[test]
fn a_call_the_host_does_not_serve_raises_unsupported_error_in_the_guest() {
    let Some(driver) = support::bundled_driver() else {
        return;
    };
    let mut preamble = Preamble::default();
    preamble.bindings = Bindings {
        paths: vec!["Svc".into()],
    };
    let source = b"begin; Svc.go; rescue Kobako::UnsupportedError => e; e.message; end";

    let snapshot = driver
        .invoke(
            Entry::eval(|message| message.extend_from_slice(source)),
            &SealedPreamble::new(&preamble),
            Some(Arc::new(ServesNoCall)),
            &[],
            None,
        )
        .expect("the invocation must start");

    let Completion::Outcome(outcome) = snapshot.completion else {
        panic!("the invocation must answer rather than trap");
    };
    assert_eq!(
        outcome,
        Outcome::Ok(b"\xadno calls here".to_vec().into()),
        "a Service call answered as unsupported through Driver#invoke must raise \
         Kobako::UnsupportedError carrying the host's message"
    );
}
