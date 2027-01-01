//! The dispatch position: a Receiver that speaks the value tree.

use std::any::Any;
use std::sync::Arc;

use kobako_codec::msgpack::{Encode, Encoder};
use kobako_runtime::dispatch::unwritable_answer;

use super::{Arguments, Value};

use crate::handles::Handles;
use crate::receiver::{Fault, FaultKind, OkMessage, Receiver};
use crate::yielder::Yielder;

/// A Receiver that speaks a value tree: positional and keyword arguments
/// as wire `Value`s, answering with one.
///
/// The value tree is this schema's, not a neutral one — four of its
/// variants come straight from MessagePack's type mapping. A schema shaped
/// the same way can reuse it; one that is not (JSON has no byte string and
/// no ext) does not belong here, and its host implements `Receiver`
/// directly and owns its own bytes.
///
/// `into_receiver` is how one reaches the byte-level seam every binding
/// site takes.
pub trait ValueReceiver: Any + Send + Sync {
    fn call(
        &self,
        method: &str,
        args: &[Value],
        kwargs: &[(String, Value)],
        block: Option<&mut Yielder<'_>>,
        handles: &Handles<'_>,
    ) -> Result<Value, Fault>;

    /// Same narrowing contract as `Receiver::responds_to_guest`, forwarded
    /// unchanged across the seam.
    fn responds_to_guest(&self, method: &str) -> bool {
        let _ = method;
        true
    }

    /// Present this at the byte-level seam — what `Sandbox::bind`,
    /// `Context::bind`, and `Handles::alloc` all take.
    ///
    /// A type implementing two schemas' receiver traits has two of these
    /// in scope, and the call is ambiguous until one is named
    /// (`ValueReceiver::into_receiver(kv)`). That is the right question to
    /// be asked: binding an object is choosing the schema the guest will
    /// reach it through.
    fn into_receiver(self) -> Arc<IntoReceiver<Self>>
    where
        Self: Sized,
    {
        Arc::new(IntoReceiver(Arc::new(self)))
    }
}

/// A `ValueReceiver` standing at the byte-level seam: it decodes each
/// payload into a value tree and encodes the answer back, with the codec
/// this build resolves to.
///
/// A malformed payload surfaces as an `internal` fault and an unencodable
/// answer as a `runtime` one, matching how the Ruby frontend folds the
/// same two failures.
///
/// The wrapped receiver is held behind its own `Arc`, so `resolve_as`
/// hands back an `Arc<V>` — the same shape the byte-level path's
/// `downcast` produces, rather than one wrapped in this type.
pub struct IntoReceiver<V>(Arc<V>);

impl<V> IntoReceiver<V> {
    pub(crate) fn as_arc(&self) -> &Arc<V> {
        &self.0
    }
}

impl<V: ValueReceiver> Receiver for IntoReceiver<V> {
    fn call(
        &self,
        method: &str,
        payload: &[u8],
        block: Option<&mut Yielder<'_>>,
        handles: &Handles<'_>,
    ) -> Result<OkMessage, Fault> {
        let arguments = super::from_payload::<Arguments>(payload).map_err(|err| {
            Fault::new(
                FaultKind::Internal,
                format!("Sandbox could not read the request: {err}"),
            )
        })?;
        let value = self
            .0
            .call(method, &arguments.args, &arguments.kwargs, block, handles)?;
        OkMessage::write(|message| {
            let mut encoder = Encoder::from(message);
            value.encode(&mut encoder).map(|()| encoder.into_bytes())
        })
        .map_err(unwritable_answer)
    }

    fn responds_to_guest(&self, method: &str) -> bool {
        self.0.responds_to_guest(method)
    }
}

#[cfg(test)]
mod tests {
    use kobako_codec::msgpack::{MAX_NESTING_DEPTH, MAX_PAYLOAD_VALUES, to_vec};

    use super::*;
    use crate::handles::DetachedHandles;

    /// Answers `echo` with its first positional argument, and narrows
    /// every other name away.
    struct EchoesArgument;

    impl ValueReceiver for EchoesArgument {
        fn call(
            &self,
            _method: &str,
            args: &[Value],
            _kwargs: &[(String, Value)],
            _block: Option<&mut Yielder<'_>>,
            _handles: &Handles<'_>,
        ) -> Result<Value, Fault> {
            Ok(args.first().cloned().unwrap_or(Value::Nil))
        }

        fn responds_to_guest(&self, method: &str) -> bool {
            method == "echo"
        }
    }

    // @behavior T-171
    #[test]
    fn the_seam_decodes_the_payload_and_encodes_the_answer() {
        let payload = to_vec(&Arguments::new(vec![Value::Int(42)], Vec::new())).unwrap();
        let table = DetachedHandles::new();

        let answer = EchoesArgument
            .into_receiver()
            .call("echo", &payload, None, &table.as_handles())
            .unwrap();

        assert_eq!(
            answer,
            OkMessage::from(&to_vec(&Value::Int(42)).unwrap()[..]),
            "an encodable payload through into_receiver must reach the receiver as values \
             and come back as this schema's bytes"
        );
    }

    // @behavior T-163
    #[test]
    fn a_payload_this_schema_cannot_read_folds_into_an_internal_fault() {
        let table = DetachedHandles::new();

        // A truncated msgpack str header — framed as a payload, unreadable
        // as one.
        let refusal =
            EchoesArgument
                .into_receiver()
                .call("echo", &[0xd9], None, &table.as_handles());

        assert!(
            matches!(refusal, Err(fault) if fault.kind == FaultKind::Internal),
            "a payload this schema cannot read must refuse as an internal fault — the \
             receiver never ran, so nothing about it failed"
        );
    }

    // [[nil × 262143], {}] is 262146 values against the budget of 262144.
    // @behavior T-288
    #[test]
    fn a_call_past_the_value_budget_folds_into_an_internal_fault() {
        let table = DetachedHandles::new();
        let nils = MAX_PAYLOAD_VALUES - 1;
        let mut wide = vec![0x92, 0xdd];
        wide.extend_from_slice(
            &u32::try_from(nils)
                .expect("an array32 length")
                .to_be_bytes(),
        );
        wide.resize(wide.len() + nils, 0xc0);
        wide.push(0x80);

        let refusal = EchoesArgument
            .into_receiver()
            .call("echo", &wide, None, &table.as_handles());

        assert_eq!(
            refusal,
            Err(Fault::new(
                FaultKind::Internal,
                "Sandbox could not read the request: malformed msgpack structure: payload \
                 holds more values than its budget"
            )),
            "a Call whose arguments hold more values than the budget through into_receiver \
             must refuse as an internal fault naming the budget"
        );
    }

    /// Answers every name with an array nested one level past the deepest
    /// the schema writes.
    struct AnswersTooDeep;

    impl ValueReceiver for AnswersTooDeep {
        fn call(
            &self,
            _method: &str,
            _args: &[Value],
            _kwargs: &[(String, Value)],
            _block: Option<&mut Yielder<'_>>,
            _handles: &Handles<'_>,
        ) -> Result<Value, Fault> {
            Ok((0..=MAX_NESTING_DEPTH).fold(Value::Nil, |inner, _| Value::Array(vec![inner])))
        }
    }

    #[test]
    fn an_answer_this_schema_cannot_write_is_the_services_failure() {
        let payload = to_vec(&Arguments::new(Vec::new(), Vec::new())).unwrap();
        let table = DetachedHandles::new();

        let refusal =
            AnswersTooDeep
                .into_receiver()
                .call("answer", &payload, None, &table.as_handles());

        assert!(
            matches!(&refusal, Err(fault) if fault.kind == FaultKind::Runtime
                && fault.message.contains("could not write the Service's answer")),
            "an answer nested past the schema's bound through into_receiver must refuse as \
             the Service's runtime failure, worded as the Ruby frontend words it, got {refusal:?}"
        );
    }

    // @behavior T-126
    #[test]
    fn the_seam_forwards_the_wrapped_receivers_narrowing() {
        let receiver = EchoesArgument.into_receiver();

        assert!(
            receiver.responds_to_guest("echo") && !receiver.responds_to_guest("label"),
            "a narrowed ValueReceiver at the seam must keep its own answer, since the \
             predicate is forwarded unchanged"
        );
    }
}
