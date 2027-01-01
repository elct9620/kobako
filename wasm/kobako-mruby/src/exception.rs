//! The exception a codec error becomes at the position it happened.
//!
//! A codec reports only what it could not do. The class and wording its
//! error reaches its reader as follow from the position instead, because
//! the position is what fixes the direction the value was travelling and
//! who is listening at the other end.
//!
//! The mapping lives here, apart from the interpreter, so every position
//! can be pinned by a host-side test — the flows that raise and panic from
//! it only compile against a linked mruby.

use crate::codec::CodecError;

// `TRANSPORT_ERROR` is the one class in this table that is kobako's own
// namespaced constant rather than an mruby core class, so a caller
// raising an exception into a guest frame reaches it through `Kobako`
// instead of by name.
pub(crate) use kobako_transport::envelope::{SANDBOX_ERROR, TRANSPORT_ERROR};

/// What the guest reads when a proxied call's exchange did not complete,
/// its message unreadable or its exchange broken.
pub(crate) const PROXY_DISPATCH_FAILED_MESSAGE: &str = "transport envelope error (proxy dispatch)";

/// A place a payload codec is asked to carry a value across.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Position {
    /// A guest→host dispatch's arguments, written by the calling script.
    CallArguments,
    /// The value a dispatch Reply came back with.
    ReplyValue,
    /// The arguments an invocation's entrypoint is called with.
    RunArguments,
    /// The arguments a block is yielded.
    YieldArguments,
    /// The value a block returned.
    BlockReturnValue,
    /// The value one invocation finished with.
    InvocationValue,
}

/// The exception a codec error reaches its reader as: an error class, and
/// the wording that class carries. How it is delivered — raised in the guest
/// frame, framed as a Panic, or written to a Yield Reply's error arm — is
/// the position's own business.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Exception {
    pub class: &'static str,
    pub message: String,
}

impl Exception {
    /// The exchange did not complete, whatever stopped it.
    fn transport(message: impl Into<String>) -> Self {
        Exception {
            class: TRANSPORT_ERROR,
            message: message.into(),
        }
    }
}

impl Position {
    /// What this position calls the value it carries, as the reader's
    /// wording names it.
    fn value_name(self) -> &'static str {
        match self {
            Position::CallArguments => "argument",
            Position::ReplyValue | Position::InvocationValue => "return value",
            Position::RunArguments => "invocation argument",
            Position::YieldArguments => "block argument",
            Position::BlockReturnValue => "block return value",
        }
    }

    /// Who a value with no representation in the schema is reported to.
    /// A script that handed one over made a type error; where no guest
    /// frame is running to hear that, the invocation failed instead.
    fn unrepresentable_class(self) -> &'static str {
        match self {
            Position::CallArguments | Position::ReplyValue | Position::BlockReturnValue => {
                "TypeError"
            }
            Position::InvocationValue => SANDBOX_ERROR,
            Position::RunArguments | Position::YieldArguments => TRANSPORT_ERROR,
        }
    }

    /// What this position says when the message itself was the problem —
    /// worded by the direction it was travelling, since a decode position
    /// failed to read and an encode position failed to write.
    fn unreadable_message(self) -> &'static str {
        match self {
            Position::CallArguments | Position::ReplyValue => PROXY_DISPATCH_FAILED_MESSAGE,
            Position::RunArguments => "failed to decode the invocation arguments",
            Position::YieldArguments => "failed to read the block argument",
            Position::BlockReturnValue => "failed to write the block return value",
            Position::InvocationValue => "failed to write the invocation value",
        }
    }

    /// Who an absent capability is reported to. A script that reached a
    /// position its own guest does not serve asked for something
    /// unimplemented; where no guest frame is listening, the invocation
    /// failed instead. A Reply is the exception: a codec that wrote the
    /// Call owes its answer, so refusing there leaves the exchange
    /// half-served rather than a feature unoffered.
    fn unserved_class(self) -> &'static str {
        match self {
            Position::CallArguments | Position::YieldArguments | Position::BlockReturnValue => {
                "NotImplementedError"
            }
            Position::RunArguments | Position::InvocationValue => SANDBOX_ERROR,
            Position::ReplyValue => TRANSPORT_ERROR,
        }
    }
}

/// Attribute one codec error to the position that provoked it. What mruby
/// raised is no position's to word, so it answers as itself, for its caller
/// to deliver as it does any other exception.
pub(crate) fn at(position: Position, err: CodecError) -> Result<Exception, beni::Error> {
    Ok(match err {
        CodecError::Raised(error) => return Err(error),
        CodecError::Unrepresentable { type_name } => Exception {
            class: position.unrepresentable_class(),
            message: format!(
                "{} of type {type_name} is not a supported sandbox value type",
                position.value_name()
            ),
        },
        CodecError::Malformed => Exception::transport(position.unreadable_message()),
        CodecError::Unserved => Exception {
            class: position.unserved_class(),
            message: format!(
                "this guest's schema does not serve the {} position",
                position.value_name()
            ),
        },
    })
}

/// Attribution coverage for every position × kind, pure string work that
/// needs no interpreter booted. The `Unserved` cases are a refusing
/// codec's only witness: no codec kobako ships refuses at a position, so
/// no frontend reaches that behavior.
#[cfg(test)]
mod tests {
    use super::{CodecError, Exception, Position, TRANSPORT_ERROR};
    use kobako_transport::envelope::Outcome;

    /// The wording `err` takes at `position`, for a kind mruby did not raise.
    fn at(position: Position, err: CodecError) -> Exception {
        super::at(position, err).expect("an error the position words must not answer as raised")
    }

    fn unrepresentable() -> CodecError {
        CodecError::Unrepresentable {
            type_name: "Proc".into(),
        }
    }

    // A script hands a value over at a position a guest frame is running
    // at; the refusal has to read as that script's own mistake, which is
    // the class Ruby already uses for handing over the wrong type.
    // @behavior CD-026
    #[test]
    fn a_value_the_schema_cannot_write_is_the_script_s_type_error() {
        for position in [
            Position::CallArguments,
            Position::ReplyValue,
            Position::BlockReturnValue,
        ] {
            assert_eq!(
                at(position, unrepresentable()).class,
                "TypeError",
                "an unrepresentable value at a position a script handed it to must \
                 refuse as that script's own type error"
            );
        }
    }

    // No guest frame is left to receive an exception once the invocation
    // is writing its own outcome, so the same fact has to reach the host
    // as the invocation failing.
    // @behavior CD-027 CD-028
    #[test]
    fn an_unrepresentable_invocation_value_fails_the_invocation() {
        let exception = at(Position::InvocationValue, unrepresentable());

        assert_eq!(
            exception.class, "Kobako::SandboxError",
            "an unrepresentable invocation value must refuse as the invocation failing, \
             since no guest frame is left to raise into"
        );
        assert_eq!(
            exception.message, "return value of type Proc is not a supported sandbox value type",
            "the refusal must name the type the codec reported, so a developer sees which \
             one failed without an implicit inspect"
        );
    }

    // A message that could not be carried says nothing about a value, so
    // each position answers with what it was carrying and which way. The
    // two dispatch positions share one wording — both halves of the same
    // exchange fail at the same guest call site, so a script cannot act
    // on which half.
    // @behavior CD-030
    #[test]
    fn a_message_that_could_not_be_carried_names_its_position_and_direction() {
        let dispatch = "transport envelope error (proxy dispatch)";
        for (position, expected) in [
            (Position::CallArguments, dispatch),
            (Position::ReplyValue, dispatch),
            (
                Position::RunArguments,
                "failed to decode the invocation arguments",
            ),
            (
                Position::YieldArguments,
                "failed to read the block argument",
            ),
            (
                Position::BlockReturnValue,
                "failed to write the block return value",
            ),
            (
                Position::InvocationValue,
                "failed to write the invocation value",
            ),
        ] {
            assert_eq!(
                at(position, CodecError::Malformed).message,
                expected,
                "a message that could not be carried at {position:?} must name what it was \
                 carrying and which way it was going"
            );
        }
    }

    // A `#run` payload is read before anything of the invocation runs, so
    // its report is the only account of the failure a host ever gets.
    // @behavior CD-031
    #[test]
    fn a_run_payload_reports_what_the_codec_reported() {
        let exceptions = [
            at(Position::RunArguments, unrepresentable()),
            at(Position::RunArguments, CodecError::Malformed),
            at(Position::RunArguments, CodecError::Unserved),
        ];
        let messages: Vec<_> = exceptions.iter().map(|e| e.message.as_str()).collect();

        assert_eq!(
            messages.len(),
            messages
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            "a run payload must word each kind distinctly — the Panic it becomes is the \
             host's only account of why the invocation never started: {messages:?}"
        );
    }

    // @behavior CD-047
    #[test]
    fn an_unframed_run_is_worded_apart_from_every_argument_refusal() {
        let argument_messages = [
            CodecError::Malformed,
            CodecError::Unserved,
            unrepresentable(),
        ]
        .map(|err| at(Position::RunArguments, err).message);

        // Never entered: the run's body fails to frame before any entry.
        struct NeverRuns;
        impl kobako_core::Guest for NeverRuns {
            fn eval(_: kobako_core::Preamble, _: &[u8]) -> Outcome<kobako_core::OkMessage> {
                unreachable!()
            }
            fn run(
                _: kobako_core::Preamble,
                _: kobako_core::Run<'_>,
            ) -> Outcome<kobako_core::OkMessage> {
                unreachable!()
            }
        }
        let answer = kobako_core::abi::handle::<NeverRuns>(&[0x02, 0xff]);
        let Ok(Outcome::Panic(unframed)) = Outcome::decode(answer) else {
            panic!("a Run whose envelope does not frame must answer with a Panic");
        };

        assert!(
            !argument_messages.contains(&unframed.error.message),
            "a Run whose envelope does not frame must fail under wording distinct from every \
             refusal of its arguments: {argument_messages:?}"
        );
    }

    // A script asked for a position this schema does not serve. That is
    // not the value's fault and not the wire's — the capability is simply
    // absent, which is the one thing a bare `rescue` should not swallow.
    // @behavior CD-032
    #[test]
    fn a_position_the_schema_does_not_serve_refuses_as_unimplemented() {
        for position in [
            Position::CallArguments,
            Position::YieldArguments,
            Position::BlockReturnValue,
        ] {
            assert_eq!(
                at(position, CodecError::Unserved).class,
                "NotImplementedError",
                "a position this schema does not serve must refuse as unimplemented at \
                 {position:?}, so a script's bare rescue does not swallow a missing capability"
            );
        }
    }

    // A codec that wrote the Call but cannot read the Reply left the
    // exchange half-served. Nothing is missing from the script's point of
    // view — the guest was assembled inconsistently.
    // @behavior CD-033
    #[test]
    fn a_reply_the_schema_does_not_serve_is_an_incomplete_exchange() {
        assert_eq!(
            at(Position::ReplyValue, CodecError::Unserved).class,
            TRANSPORT_ERROR,
            "a schema that serves a Call but not its Reply must refuse as an exchange that \
             did not complete, since the guest was assembled with half a dispatch"
        );
    }

    // With no guest frame left to raise into, an absent capability can
    // only be reported as the invocation failing.
    // @behavior CD-034
    #[test]
    fn an_absent_capability_the_host_reads_fails_the_invocation() {
        for position in [Position::RunArguments, Position::InvocationValue] {
            assert_eq!(
                at(position, CodecError::Unserved).class,
                "Kobako::SandboxError",
                "a position only the host reads must refuse as the invocation failing at \
                 {position:?}, since no guest frame is left to raise into"
            );
        }
    }

    // The two dispatch positions are the only ones delivered by raising
    // into a live guest frame, which resolves a class by name. Anything
    // they could name beyond mruby's own core classes would have to come
    // from kobako's namespace, where no name lookup reaches it.
    // @behavior CD-035
    #[test]
    fn a_dispatch_refusal_names_a_class_a_guest_frame_can_raise() {
        for position in [Position::CallArguments, Position::ReplyValue] {
            for err in [
                unrepresentable(),
                CodecError::Malformed,
                CodecError::Unserved,
            ] {
                let class = at(position, err).class;

                assert!(
                    class == TRANSPORT_ERROR
                        || ["TypeError", "NotImplementedError"].contains(&class),
                    "a refusal raised into a guest frame must name an mruby core class or \
                     kobako's own transport class, since nothing else resolves there — \
                     {position:?} named {class}"
                );
            }
        }
    }

    // `encode_value` is the capability floor, so nothing stops a codec
    // returning `Unserved` from it anyway — the two positions it serves
    // still need a real answer rather than an unreachable assertion.
    // @behavior CD-036
    #[test]
    fn the_floor_s_own_positions_still_answer_an_unserved_refusal() {
        for position in [Position::BlockReturnValue, Position::InvocationValue] {
            assert!(
                !at(position, CodecError::Unserved).message.is_empty(),
                "a codec refusing at {position:?} must still be reported, since the trait \
                 requires the method but cannot forbid the refusal"
            );
        }
    }
}
