//! The one place a downcall is read and answered: the request's tag picks
//! the `Guest` entry, and whatever it answers is framed here.

use kobako_transport::envelope::{
    CompileReply, Downcall, EncodeError, OkMessage, Outcome, Preamble, TRANSPORT_ERROR, Unsupported,
};

use super::expect_message;
use crate::{Guest, preamble, sandbox_panic};

/// Answer one downcall request as the encoded message the host reads.
///
/// A tag this guest does not support replies as unsupported, so the
/// host can tell "not here" from a guest that broke. A request that does
/// not frame answers with the Panic of a guest that could not read its
/// invocation, in wording apart from every refusal of its arguments.
pub fn handle<G: Guest>(request: &[u8]) -> Vec<u8> {
    expect_message(match Downcall::decode(request) {
        Ok(Downcall::Eval(source)) => invoke(|preamble| G::eval(preamble, source)),
        Ok(Downcall::Run(run)) => invoke(|preamble| G::run(preamble, run)),
        Ok(Downcall::Yield { frame, args }) => G::yield_to_block(frame, args).encode(),
        Ok(Downcall::Compile) => compile::<G>().encode(),
        Ok(Downcall::Main) => invoke(G::main),
        Ok(_) => Unsupported::new(format!(
            "this guest does not support tag {:#04x}",
            request[0]
        ))
        .encode(),
        Err(_) => Outcome::Panic(sandbox_panic(
            TRANSPORT_ERROR,
            "failed to decode the invocation request",
        ))
        .encode(),
    })
}

/// An invocation starts from its Preamble; one that cannot be read
/// answers as the boot failure it is.
fn invoke(entry: impl FnOnce(Preamble) -> Outcome<OkMessage>) -> Result<Vec<u8>, EncodeError> {
    preamble::read_preamble()
        .map(entry)
        .unwrap_or_else(Outcome::Panic)
        .encode()
}

/// A compile reads the Preamble an invocation would, and reports one it
/// cannot read with the same record.
fn compile<G: Guest>() -> CompileReply {
    preamble::read_preamble()
        .map(G::compile)
        .unwrap_or_else(|failure| CompileReply::Error(failure.error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kobako_transport::envelope::{Origin, Panic, Run, YieldReply};

    /// A guest that opts out of block support by leaving the
    /// `yield_to_block` default in place.
    struct LacksBlocks;

    impl Guest for LacksBlocks {
        fn eval(_preamble: Preamble, _source: &[u8]) -> Outcome<OkMessage> {
            Outcome::Unsupported(Unsupported::new("only the defaults are under test"))
        }
        fn run(_preamble: Preamble, _run: Run<'_>) -> Outcome<OkMessage> {
            Outcome::Unsupported(Unsupported::new("only the defaults are under test"))
        }
    }

    // @behavior T-181
    #[test]
    fn a_guest_supporting_no_block_answers_a_yield_as_unsupported() {
        let answer = handle::<LacksBlocks>(&[0x03, 0, 0, 0, 0, 0x90]);

        assert!(
            matches!(YieldReply::decode(answer), Ok(YieldReply::Unsupported(_))),
            "a yield through handle against a guest with the default yield_to_block must \
             answer as unsupported rather than trap"
        );
    }

    // `handle` takes the Preamble from the host before it routes a compile, so
    // the default answer is witnessed on its own; the routing itself is
    // witnessed through the real guest's compile.
    // @behavior T-281
    #[test]
    fn a_guest_that_does_not_compile_answers_a_compile_as_unsupported() {
        assert!(
            matches!(
                LacksBlocks::compile(Preamble::default()),
                CompileReply::Unsupported(_)
            ),
            "a compile against a guest with the default Guest::compile must answer as \
             unsupported rather than fail"
        );
    }

    // As with a compile, `handle` reads the Preamble first, so the default
    // answer is witnessed on its own.
    // @behavior T-393
    #[test]
    fn a_guest_that_does_not_run_as_a_process_answers_a_main_as_unsupported() {
        assert!(
            matches!(
                LacksBlocks::main(Preamble::default()),
                Outcome::Unsupported(_)
            ),
            "a main against a guest with the default Guest::main must answer as unsupported \
             rather than fail"
        );
    }

    // @behavior T-277
    #[test]
    fn a_tag_the_guest_does_not_support_is_answered_as_unsupported() {
        let answer = handle::<LacksBlocks>(&[0x0C]);

        assert_eq!(
            answer[0], 0x15,
            "a downcall under an unassigned tag through handle must answer on the unsupported arm"
        );
    }

    // @behavior OC-044
    #[test]
    fn an_unframed_run_answers_as_the_sandboxs_wire_failure() {
        let answer = handle::<LacksBlocks>(&[0x02, 0xff]);
        let Ok(Outcome::Panic(panic)) = Outcome::decode(answer) else {
            panic!("a run whose body does not frame must answer the invocation with a Panic");
        };

        assert_eq!(
            (panic.origin, panic.error.name.as_str()),
            (Origin::Sandbox, "Kobako::Transport::Error"),
            "an unframed Run through handle must attribute to the Sandbox under the wire \
             failure's own name"
        );
        assert!(panic.error.backtrace.is_empty());
        assert!(panic.available.is_empty());
    }

    // The invalid tag and a tag another direction carries are refused
    // when read, so the guest never reaches an entry for either.
    // @behavior OC-044
    #[test]
    fn a_request_the_wire_refuses_answers_as_the_sandboxs_wire_failure() {
        for request in [&[0x00][..], &[0x04, 0x90][..]] {
            let answer = handle::<LacksBlocks>(request);

            assert!(
                matches!(
                    Outcome::decode(answer),
                    Ok(Outcome::Panic(Panic { origin: Origin::Sandbox, ref error, .. }))
                        if error.name == "Kobako::Transport::Error"
                ),
                "a downcall under tag {:#04x} through handle must answer as the Sandbox's \
                 wire failure rather than as unsupported",
                request[0]
            );
        }
    }
}
