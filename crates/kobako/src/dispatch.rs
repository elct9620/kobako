//! The SDK's guest→host dispatch handler.
//!
//! The twin of the Ruby gem's `Transport::Dispatcher` contract: it
//! **never fails** — every refusal, decode fault, and unencodable
//! answer folds into the Reply's fault arm, which the guest re-raises
//! as a rescuable exception, so a Service misuse can never become a
//! wasm trap.

use std::sync::{Arc, Mutex};

use kobako_runtime::dispatch::{Answer as DispatchAnswer, DispatchHandler, Exception};
use kobako_runtime::yielder::Yielder as RawYielder;
use kobako_transport::envelope::{
    Call, CallReply, NO_SERVICE_ERROR, SERVICE_ARGUMENT_ERROR, SERVICE_ERROR, TRANSPORT_ERROR,
    Target,
};

use crate::catalog::Catalog;
use crate::error::exception_of_trap;
use crate::handles::{HandleTable, Handles};
use crate::receiver::{Fault, FaultKind, Receiver};
use crate::yielder::Yielder;

/// Per-invocation path→object resolutions the handler answers ahead of the
/// sealed Catalog: the `ctx.bind` overrides followed by each
/// `PerInvocation` provider's fresh object.
pub(crate) type Resolutions = Vec<(String, Arc<dyn Receiver>)>;

/// `DispatchHandler` over a sealed Catalog and the invocation's Handle
/// table: resolve each Call's target to its Receiver and fold every
/// failure into a fault envelope.
pub(crate) struct CatalogHandler {
    catalog: Arc<Catalog>,
    handles: Arc<Mutex<HandleTable>>,
    /// Answered first, so an override or a fresh backend serves its path
    /// while the bound paths stay fixed.
    resolutions: Resolutions,
}

impl CatalogHandler {
    pub(crate) fn new(
        catalog: Arc<Catalog>,
        handles: Arc<Mutex<HandleTable>>,
        resolutions: Resolutions,
    ) -> Self {
        CatalogHandler {
            catalog,
            handles,
            resolutions,
        }
    }

    /// Routes a Call to its Receiver and hands the payload through
    /// untouched: what the bytes mean is the Receiver's own schema, so
    /// this layer never decodes them.
    fn answer(&self, call: &Call<'_>, yielder: &mut dyn RawYielder) -> DispatchAnswer {
        let object = match self.resolve_target(&call.target) {
            Ok(object) => object,
            Err(fault) => return fault_answer(fault),
        };
        // The target's own narrowing predicate answers before any
        // method runs; the rejection shares the `undefined` fault kind
        // of an unresolved target and the Ruby frontend's wording.
        if !object.responds_to_guest(call.method) {
            return fault_answer(Fault::new(
                FaultKind::Undefined,
                format!("method :{} is not exposed to the guest", call.method),
            ));
        }
        let handles = Handles::new(&self.handles);
        let mut block = call.block_given.then(|| Yielder::new(yielder));
        let result = object.call(call.method, call.payload, block.as_mut(), &handles);
        // A block exit unwinds the receiver transparently: the guest kept
        // the exit and continues it no matter what the receiver returned.
        if block.as_ref().is_some_and(Yielder::broken) {
            return DispatchAnswer::new(CallReply::Break);
        }
        // A service that lets a failed yield escape fails as the trap the
        // yield failed with, as a Ruby service raises it; one that goes on
        // answers as it returned, and one that fails on its own fails as
        // that.
        match result {
            Ok(message) => DispatchAnswer::new(CallReply::Ok(message)),
            Err(fault) => match block.as_ref().and_then(|block| block.trap_of(&fault)) {
                Some(trap) => {
                    DispatchAnswer::with_exception(CallReply::Fault(fault), exception_of_trap(trap))
                }
                None => fault_answer(fault),
            },
        }
    }

    /// Resolve the Call target: a path against the sealed Catalog,
    /// a Handle id against the invocation's table. Either miss is the
    /// `undefined` fault the guest re-raises.
    fn resolve_target(&self, target: &Target) -> Result<Arc<dyn Receiver>, Fault> {
        match target {
            Target::Path(path) => self
                .resolutions
                .iter()
                .find(|(other, _)| other == path)
                .map(|(_, object)| object.clone())
                .or_else(|| self.catalog.lookup(path))
                .ok_or_else(|| {
                    Fault::new(FaultKind::Undefined, format!("unknown constant {path}"))
                }),
            Target::Handle(id) => self
                .handles
                .lock()
                .expect("the Handle table mutex is never poisoned")
                .get(*id)
                .ok_or_else(|| {
                    Fault::new(FaultKind::Undefined, format!("unknown Handle id: {id}"))
                }),
        }
    }
}

impl DispatchHandler for CatalogHandler {
    /// An error is reserved for "the handler itself failed"; this
    /// handler reifies every failure as an envelope instead. A Rust
    /// service fails with a `Fault` rather than an exception, so the run
    /// records it by the class of its kind.
    fn dispatch(
        &self,
        call: Call<'_>,
        yielder: &mut dyn RawYielder,
    ) -> Result<DispatchAnswer, Option<Exception>> {
        Ok(self.answer(&call, yielder))
    }
}

/// A service's failure: the `Fault` the guest reads, which the run records by
/// the class of its kind. The `Fault` is an envelope shape, so it goes on as
/// itself rather than encoded, leaving every other position to the host's
/// schema.
fn fault_answer(fault: Fault) -> DispatchAnswer {
    let exception = Exception::new(class_of(fault.kind), fault.message.as_str());
    DispatchAnswer::with_exception(CallReply::Fault(fault), exception)
}

/// The class a run records a fault of `kind` under: the one the guest reads
/// it as, but for a block's, which the guest continues as its own exception
/// and the Ruby frontend records as this one.
fn class_of(kind: FaultKind) -> &'static str {
    match kind {
        FaultKind::Undefined => NO_SERVICE_ERROR,
        FaultKind::Argument => SERVICE_ARGUMENT_ERROR,
        FaultKind::Internal => TRANSPORT_ERROR,
        FaultKind::Block => "Kobako::BlockError",
        _ => SERVICE_ERROR,
    }
}

// The handler routes bytes, but a test needs a Service with behaviour to
// route to, and writing one against a value tree is how a reader follows
// what each case asserts. That is the overlay's spelling, so these cases
// stand with it; the byte-level path they share is tested end-to-end
// against the real guest in `tests/byte_surface.rs`.
#[cfg(all(test, feature = "msgpack"))]
mod tests {
    use crate::msgpack::{Arguments, Value};
    use kobako_codec::msgpack::{MAX_NESTING_DEPTH, from_slice, to_vec};
    use kobako_transport::envelope::{
        DowncallMessage, ErrorRecord, OkMessage, OkValue, YieldReply,
    };

    use crate::msgpack::ValueReceiver;
    use crate::yielder::{RepliesFromScript, YieldError};

    use super::*;

    /// A yielder for tests: the handler under test never yields.
    struct PanicsOnYield;

    impl RawYielder for PanicsOnYield {
        fn frame(&self) -> u32 {
            0
        }

        fn yield_to_block(
            &mut self,
            _request: DowncallMessage,
        ) -> Result<kobako_runtime::yielder::YieldAnswer, kobako_runtime::error::Trap> {
            panic!("dispatch under test must not yield");
        }
    }

    /// A value-carrying Yield Reply arm over a codec-encoded payload.
    fn arm(make: fn(OkValue) -> YieldReply, value: &Value) -> YieldReply {
        make(to_vec(value).unwrap().into())
    }

    /// A Handle-table entry for the chaining tests: answers `label`
    /// with its tag.
    struct AnswersLabel(&'static str);

    impl ValueReceiver for AnswersLabel {
        fn call(
            &self,
            method: &str,
            _args: &[Value],
            _kwargs: &[(String, Value)],
            _block: Option<&mut Yielder<'_>>,
            _handles: &Handles<'_>,
        ) -> Result<Value, Fault> {
            match method {
                "label" => Ok(Value::Str(self.0.into())),
                _ => Err(Fault::new(FaultKind::Undefined, "no such method")),
            }
        }
    }

    struct AnswersByMethod;

    impl ValueReceiver for AnswersByMethod {
        fn call(
            &self,
            method: &str,
            args: &[Value],
            kwargs: &[(String, Value)],
            block: Option<&mut Yielder<'_>>,
            handles: &Handles<'_>,
        ) -> Result<Value, Fault> {
            match method {
                "echo" => Ok(args.first().cloned().unwrap_or(Value::Nil)),
                "first_kwarg" => Ok(kwargs
                    .first()
                    .map(|(_, value)| value.clone())
                    .unwrap_or(Value::Nil)),
                "explode" => Err(Fault::new(FaultKind::Runtime, "boom")),
                "yield_each" => {
                    let block = block.expect("scenario always supplies a block here");
                    let mut out = Vec::with_capacity(args.len());
                    for arg in args {
                        out.push(block.call_values(std::slice::from_ref(arg))?);
                    }
                    Ok(Value::Array(out))
                }
                "ignores_block" => Ok(Value::Sym("ok".into())),
                "yield_too_deep" => {
                    let block = block.expect("scenario always supplies a block here");
                    block.call_values(&[too_deep()])?;
                    Ok(Value::Nil)
                }
                "yield_too_deep_recovering" => {
                    let block = block.expect("scenario always supplies a block here");
                    match block.call_values(&[too_deep()]) {
                        Err(YieldError::Refused(_)) => Ok(Value::Sym("recovered".into())),
                        other => other.map_err(Fault::from),
                    }
                }
                "swallow_break" => {
                    let block = block.expect("scenario always supplies a block here");
                    let _ = block.call_values(&[Value::Int(0)]);
                    Ok(Value::Sym("swallowed".into()))
                }
                "yield_after_break" => {
                    let block = block.expect("scenario always supplies a block here");
                    let _ = block.call_values(&[Value::Int(0)]);
                    block.call_values(&[Value::Int(1)]).map_err(Fault::from)
                }
                "make" => Ok(Value::Handle(
                    handles.alloc(AnswersLabel("bob").into_receiver())?,
                )),
                "read_label" => {
                    // A Handle is an id wherever it travels; this schema
                    // spells one as `Value::Handle`, so reading it out is
                    // a destructure and the table takes it from there.
                    let object = match args.first() {
                        Some(Value::Handle(id)) => handles.resolve(*id),
                        _ => None,
                    }
                    .ok_or_else(|| Fault::new(FaultKind::Runtime, "not a live Handle"))?;
                    // Reaching another Receiver means speaking its schema:
                    // this one stands at the value seam, so encode the empty
                    // argument payload and decode what it answers with.
                    let payload = to_vec(&Arguments::default())
                        .map_err(|err| Fault::new(FaultKind::Runtime, err.to_string()))?;
                    let body = object.call("label", &payload, None, handles)?;
                    from_slice::<Value>(&body)
                        .map_err(|err| Fault::new(FaultKind::Runtime, err.to_string()))
                }
                _ => Err(Fault::new(FaultKind::Undefined, "no such method")),
            }
        }
    }

    /// A value at the wire's depth on its own, one level past it once the
    /// yield carries it inside the argument list.
    fn too_deep() -> Value {
        (0..MAX_NESTING_DEPTH).fold(Value::Nil, |inner, _| Value::Array(vec![inner]))
    }

    fn handler() -> CatalogHandler {
        let mut catalog = Catalog::default();
        catalog
            .bind("MyService::KV", AnswersByMethod.into_receiver())
            .expect("a constant path binds");
        CatalogHandler::new(Arc::new(catalog), Arc::default(), Vec::new())
    }

    /// One call in the owned form a `Call` envelope borrows from. The
    /// wire carries an opaque payload; these tests stay written in the
    /// `Value` vocabulary a Receiver actually sees.
    struct Sent {
        target: Target<'static>,
        method: String,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        block_given: bool,
    }

    impl Sent {
        fn payload(&self) -> Vec<u8> {
            to_vec(&Arguments::new(self.args.clone(), self.kwargs.clone())).unwrap()
        }

        fn call<'a>(&'a self, payload: &'a [u8]) -> Call<'a> {
            Call {
                target: self.target,
                method: &self.method,
                block_given: self.block_given,
                payload,
            }
        }
    }

    /// A Reply read back in the same vocabulary: the arm the envelope
    /// tagged, plus the body the codec decoded.
    #[derive(Debug, PartialEq)]
    enum Answer {
        Ok(Value),
        Fault(Fault),
        Break,
    }

    fn answer(answered: DispatchAnswer) -> Answer {
        match answered.reply {
            CallReply::Ok(body) => Answer::Ok(from_slice::<Value>(&body).unwrap()),
            CallReply::Fault(fault) => Answer::Fault(fault),
            CallReply::Break => Answer::Break,
            CallReply::Unsupported(_) => unreachable!("a dispatch handler serves every Call"),
        }
    }

    fn roundtrip(request: &Sent) -> Answer {
        roundtrip_with(request, &mut PanicsOnYield)
    }

    fn roundtrip_with(request: &Sent, yielder: &mut dyn RawYielder) -> Answer {
        roundtrip_on(&handler(), request, yielder)
    }

    fn roundtrip_on(
        handler: &CatalogHandler,
        request: &Sent,
        yielder: &mut dyn RawYielder,
    ) -> Answer {
        let payload = request.payload();
        let reply = handler
            .dispatch(request.call(&payload), yielder)
            .expect("this handler never fails itself");
        answer(reply)
    }

    fn request(target: Target<'static>, method: &str, args: Vec<Value>) -> Sent {
        Sent {
            target,
            method: method.into(),
            args,
            kwargs: vec![],
            block_given: false,
        }
    }

    // @behavior T-137
    #[test]
    fn routed_call_returns_the_receiver_value() {
        let req = request(Target::Path("MyService::KV"), "echo", vec![Value::Int(7)]);
        assert_eq!(roundtrip(&req), Answer::Ok(Value::Int(7)));
    }

    // @behavior T-145
    #[test]
    fn kwargs_reach_the_receiver_intact() {
        let mut req = request(Target::Path("MyService::KV"), "first_kwarg", vec![]);
        req.kwargs = vec![("limit".into(), Value::Int(9))];
        assert_eq!(roundtrip(&req), Answer::Ok(Value::Int(9)));
    }

    /// The Fault's category — the discriminator the guest uses to pick
    /// the proxy-side error, so a test can tell a rejection kind apart
    /// from a receiver that ran and failed.
    fn fault_type(answer: &Answer) -> &'static str {
        let Answer::Fault(fault) = answer else {
            panic!("expected a fault envelope, got an ok answer");
        };
        fault.kind.name()
    }

    // @behavior T-140
    #[test]
    fn receiver_fault_folds_into_a_runtime_fault() {
        let req = request(Target::Path("MyService::KV"), "explode", vec![]);
        assert_eq!(
            fault_type(&roundtrip(&req)),
            "runtime",
            "a receiver failure through dispatch must fold into the runtime fault envelope"
        );
    }

    // @behavior T-139
    #[test]
    fn unknown_path_folds_into_an_undefined_fault() {
        let req = request(Target::Path("Nope::Nada"), "echo", vec![]);
        assert_eq!(
            fault_type(&roundtrip(&req)),
            "undefined",
            "an unbound path target through dispatch must fold into the undefined fault"
        );
    }

    // @behavior T-042
    #[test]
    fn unknown_handle_target_folds_into_an_undefined_fault() {
        let req = request(Target::Handle(1), "echo", vec![]);
        assert_eq!(
            fault_type(&roundtrip(&req)),
            "undefined",
            "an unissued Handle target through dispatch must fold into the undefined fault"
        );
    }

    // Per-invocation resolution wins over the sealed Catalog: the placeholder
    // bound at install (`AnswersByMethod`, no `label`) is shadowed by the fresh object.
    // @behavior SV-021
    #[test]
    fn resolution_wins_over_the_sealed_catalog() {
        let mut catalog = Catalog::default();
        catalog
            .bind("File", AnswersByMethod.into_receiver())
            .expect("a single segment is a whole path");
        let handler = CatalogHandler::new(
            Arc::new(catalog),
            Arc::default(),
            vec![(
                "File".to_string(),
                AnswersLabel("fresh").into_receiver() as Arc<dyn Receiver>,
            )],
        );
        let req = request(Target::Path("File"), "label", vec![]);
        assert_eq!(
            roundtrip_on(&handler, &req, &mut PanicsOnYield),
            Answer::Ok(Value::Str("fresh".into())),
            "a path resolved for this invocation must win over the sealed Catalog"
        );
    }

    // @behavior T-006
    #[test]
    fn allocated_handle_routes_the_next_dispatch_to_its_object() {
        let handler = handler();
        let make = request(Target::Path("MyService::KV"), "make", vec![]);
        let Answer::Ok(token) = roundtrip_on(&handler, &make, &mut PanicsOnYield) else {
            panic!("make must answer with a Handle token");
        };
        assert_eq!(
            token,
            Value::Handle(1),
            "the first id of an invocation is 1"
        );

        let Value::Handle(id) = token else {
            unreachable!("asserted above");
        };
        let chained = request(Target::Handle(id), "label", vec![]);
        assert_eq!(
            roundtrip_on(&handler, &chained, &mut PanicsOnYield),
            Answer::Ok(Value::Str("bob".into())),
            "a Handle target must route to the very object the allocation bound"
        );
    }

    /// An `AnswersByMethod` narrowed to its `echo` method by the opt-in
    /// predicate.
    struct ExposesOnlyEcho;

    impl ValueReceiver for ExposesOnlyEcho {
        fn call(
            &self,
            method: &str,
            args: &[Value],
            kwargs: &[(String, Value)],
            block: Option<&mut Yielder<'_>>,
            handles: &Handles<'_>,
        ) -> Result<Value, Fault> {
            AnswersByMethod.call(method, args, kwargs, block, handles)
        }

        fn responds_to_guest(&self, method: &str) -> bool {
            method == "echo"
        }
    }

    // The hidden method in both narrowing tests is `explode`, whose
    // body fails as a *runtime* fault when it runs: only the fault
    // type can tell "rejected before running" (undefined) apart from
    // "ran and failed" (runtime).
    // @behavior T-126 T-197
    #[test]
    fn narrowing_predicate_rejects_an_unexposed_method_before_it_runs() {
        let mut catalog = Catalog::default();
        catalog
            .bind("MyService::Narrow", ExposesOnlyEcho.into_receiver())
            .expect("a constant path binds");
        let handler = CatalogHandler::new(Arc::new(catalog), Arc::default(), Vec::new());
        let visible = request(
            Target::Path("MyService::Narrow"),
            "echo",
            vec![Value::Int(7)],
        );
        assert_eq!(
            roundtrip_on(&handler, &visible, &mut PanicsOnYield),
            Answer::Ok(Value::Int(7)),
            "a truthy predicate answer leaves the call unchanged"
        );
        let hidden = request(Target::Path("MyService::Narrow"), "explode", vec![]);
        assert_eq!(
            fault_type(&roundtrip_on(&handler, &hidden, &mut PanicsOnYield)),
            "undefined",
            "a falsy predicate answer must reject the dispatch as undefined before the method runs"
        );
    }

    // @behavior T-125 T-197
    #[test]
    fn narrowing_predicate_applies_to_a_handle_target() {
        let handles: Arc<Mutex<HandleTable>> = Arc::default();
        let id = handles
            .lock()
            .unwrap()
            .alloc(ExposesOnlyEcho.into_receiver())
            .unwrap();
        let handler = CatalogHandler::new(Arc::new(Catalog::default()), handles, Vec::new());
        let visible = request(Target::Handle(id), "echo", vec![Value::Int(7)]);
        assert_eq!(
            roundtrip_on(&handler, &visible, &mut PanicsOnYield),
            Answer::Ok(Value::Int(7))
        );
        let hidden = request(Target::Handle(id), "explode", vec![]);
        assert_eq!(
            fault_type(&roundtrip_on(&handler, &hidden, &mut PanicsOnYield)),
            "undefined",
            "a Handle-table entry's narrowing predicate must reject the dispatch as undefined like a bound Service's"
        );
    }

    // @behavior T-003
    #[test]
    fn handle_argument_resolves_to_the_live_object() {
        let handler = handler();
        let make = request(Target::Path("MyService::KV"), "make", vec![]);
        let Answer::Ok(token) = roundtrip_on(&handler, &make, &mut PanicsOnYield) else {
            panic!("make must answer with a Handle token");
        };
        let read = request(Target::Path("MyService::KV"), "read_label", vec![token]);
        assert_eq!(
            roundtrip_on(&handler, &read, &mut PanicsOnYield),
            Answer::Ok(Value::Str("bob".into())),
            "a Handle passed back as an argument must resolve to the bound object"
        );
    }

    // @behavior T-163
    #[test]
    fn a_malformed_payload_folds_into_an_internal_fault() {
        // The envelope is well-formed; only its payload is garbage — the
        // arm the codec owns, so the handler answers with a fault
        // rather than letting the failure reach the driver.
        let call = Call {
            target: Target::Path("MyService::KV"),
            method: "echo",
            block_given: false,
            payload: &[0xd9],
        };
        let reply = handler()
            .dispatch(call, &mut PanicsOnYield)
            .expect("this handler never fails itself");
        assert_eq!(
            fault_type(&answer(reply)),
            "internal",
            "an undecodable payload must fold into the internal fault arm — the Service \
             never ran, so nothing about it failed"
        );
    }

    // @behavior T-390
    #[test]
    fn a_call_it_cannot_route_answers_undefined_before_reading_the_payload() {
        let mut catalog = Catalog::default();
        catalog
            .bind("MyService::Narrow", ExposesOnlyEcho.into_receiver())
            .expect("a constant path binds");
        let handler = CatalogHandler::new(Arc::new(catalog), Arc::default(), Vec::new());
        let types = [
            (Target::Path("Nope::Nada"), "echo"),
            (Target::Path("MyService::Narrow"), "explode"),
        ]
        .map(|(target, method)| {
            let call = Call {
                target,
                method,
                block_given: false,
                payload: &[0xd9],
            };
            let reply = handler
                .dispatch(call, &mut PanicsOnYield)
                .expect("this handler never fails itself");
            fault_type(&answer(reply)).to_string()
        });
        assert_eq!(
            types,
            ["undefined", "undefined"],
            "a Call to an unbound path, or to a method the Receiver does not expose, must fold \
             into the undefined fault arm whatever its payload holds, since routing reads only \
             the target and the method"
        );
    }

    fn block_request(method: &str, args: Vec<Value>) -> Sent {
        let mut req = request(Target::Path("MyService::KV"), method, args);
        req.block_given = true;
        req
    }

    // @behavior T-085
    #[test]
    fn yield_results_flow_back_through_the_receiver_value() {
        let req = block_request("yield_each", vec![Value::Int(1), Value::Int(2)]);
        let mut yielder = RepliesFromScript::from_replies(vec![
            arm(YieldReply::Ok, &Value::Int(10)),
            arm(YieldReply::Ok, &Value::Int(20)),
        ]);
        assert_eq!(
            roundtrip_with(&req, &mut yielder),
            Answer::Ok(Value::Array(vec![Value::Int(10), Value::Int(20)]))
        );
    }

    // @behavior T-089
    #[test]
    fn break_answers_the_guest_with_a_break() {
        let req = block_request(
            "yield_each",
            vec![Value::Int(1), Value::Int(2), Value::Int(3)],
        );
        let mut yielder = RepliesFromScript::from_replies(vec![
            arm(YieldReply::Ok, &Value::Int(10)),
            YieldReply::Break,
        ]);
        assert_eq!(
            roundtrip_with(&req, &mut yielder),
            Answer::Break,
            "a block exit must unwind the receiver and answer the guest with a break, \
             leaving the exit to the guest that kept it"
        );
    }

    // @behavior T-164
    #[test]
    fn break_overrides_even_a_receiver_that_swallows_it() {
        let req = block_request("swallow_break", vec![]);
        let mut yielder = RepliesFromScript::from_replies(vec![YieldReply::Break]);
        assert_eq!(
            roundtrip_with(&req, &mut yielder),
            Answer::Break,
            "the guest must still be answered with a break when the receiver discards \
             YieldError::Break"
        );
    }

    // Two yields sent to the script shows the second reached the guest
    // rather than being answered on the `Yielder`'s own.
    // @behavior T-295
    #[test]
    fn a_yield_after_a_break_runs_the_block_and_the_break_goes_on() {
        let req = block_request("yield_after_break", vec![]);
        let mut yielder = RepliesFromScript::from_replies(vec![
            YieldReply::Break,
            arm(YieldReply::Ok, &Value::Int(7)),
        ]);
        let answer = roundtrip_with(&req, &mut yielder);
        assert_eq!(
            (answer, yielder.sent.len()),
            (Answer::Break, 2),
            "a receiver yielding again after a break through call_values must run the block, \
             and the Call must still answer the first break"
        );
    }

    // The yielder panics if yielded to, so each case also shows the block
    // never ran.
    // @behavior T-157
    #[test]
    fn an_unrecovered_yield_refusal_is_the_receivers_failure() {
        let req = block_request("yield_too_deep", vec![]);
        assert_eq!(
            fault_type(&roundtrip_with(&req, &mut PanicsOnYield)),
            "runtime",
            "a receiver propagating the refusal of a yield argument the host cannot write \
             must answer as that receiver's failure, not as an exchange that failed"
        );
    }

    // @behavior T-216
    #[test]
    fn a_receiver_recovering_its_yield_refusal_answers_what_it_returned() {
        let req = block_request("yield_too_deep_recovering", vec![]);
        assert_eq!(
            roundtrip_with(&req, &mut PanicsOnYield),
            Answer::Ok(Value::Sym("recovered".into())),
            "a receiver matching the refusal of yield arguments nested past the wire bound \
             must answer with what it returned"
        );
    }

    // @behavior T-088
    #[test]
    fn receiver_that_never_yields_discards_the_block() {
        let req = block_request("ignores_block", vec![]);
        assert_eq!(
            roundtrip_with(&req, &mut PanicsOnYield),
            Answer::Ok(Value::Sym("ok".into()))
        );
    }

    // @behavior T-095
    #[test]
    fn propagated_block_failure_folds_into_a_block_fault() {
        let req = block_request("yield_each", vec![Value::Int(1)]);
        let mut yielder = RepliesFromScript::from_replies(vec![YieldReply::Error(ErrorRecord {
            name: "LocalJumpError".into(),
            message: "crossed".into(),
            backtrace: Vec::new(),
        })]);
        assert_eq!(
            fault_type(&roundtrip_with(&req, &mut yielder)),
            "block",
            "a propagated block failure must fold into the block fault envelope, so the guest \
             continues its own exception rather than hearing that a Service failed"
        );
    }

    /// Answers with a message whose value's address it keeps.
    #[derive(Default)]
    struct KeepsItsAnswer(std::sync::Mutex<usize>);

    impl Receiver for KeepsItsAnswer {
        fn call(
            &self,
            _method: &str,
            _payload: &[u8],
            _block: Option<&mut Yielder<'_>>,
            _handles: &Handles<'_>,
        ) -> Result<OkMessage, Fault> {
            let message = OkMessage::from(&[0xc0][..]);
            *self.0.lock().expect("never poisoned") = message.as_ptr() as usize;
            Ok(message)
        }
    }

    #[test]
    fn a_receivers_answer_is_sent_in_the_message_it_wrote() {
        let receiver = Arc::new(KeepsItsAnswer::default());
        let mut catalog = Catalog::default();
        catalog
            .bind("MyService::Keeps", receiver.clone())
            .expect("a constant path binds");
        let handler = CatalogHandler::new(Arc::new(catalog), Arc::default(), Vec::new());
        let call = Call {
            target: Target::Path("MyService::Keeps"),
            method: "answer",
            block_given: false,
            payload: &[],
        };

        let answered = handler.answer(&call, &mut PanicsOnYield);

        let CallReply::Ok(message) = answered.reply else {
            panic!("a Receiver answering Ok must reply on the ok arm");
        };
        assert_eq!(
            message.as_ptr() as usize,
            *receiver.0.lock().expect("never poisoned"),
            "a Receiver's answer must reach the reply in the message it wrote, not a copy of it"
        );
    }
}
