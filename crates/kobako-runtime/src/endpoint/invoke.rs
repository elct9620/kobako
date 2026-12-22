//! Per-invocation messages between the host and the guest: it encodes the
//! Preamble the guest takes and the entry's downcall, and decodes the Outcome
//! the downcall answered with.

use std::borrow::Cow;

use kobako_transport::envelope::{CompileReply, Downcall, EncodeError, Outcome, Preamble, Snippet};

use super::cap::{checked_payload_len, oversized, within_cap};
use crate::error::Trap;
use crate::runtime::Entry;

/// The bytes the host hands the guest through its `preamble` import, held to
/// the 16 MiB cap every message carries; past it, why it cannot be sent.
pub fn preamble_bytes(preamble: &Preamble) -> Result<Vec<u8>, &'static str> {
    preamble.encode().map_err(oversized).and_then(within_cap)
}

/// The downcall `entry` is, held to the 16 MiB cap, so a request past it
/// fails before the guest is called. An eval or a run is sent in the message
/// its frontend wrote.
pub fn request_of(entry: &Entry) -> Result<Cow<'_, [u8]>, Trap> {
    let request = match entry {
        Entry::Eval { request } | Entry::Run { request } => Cow::Borrowed(request.bytes()),
        // A process reads its arguments and its streams through WASI.
        Entry::Main { .. } => Cow::Owned(Downcall::Main.encode().map_err(unframeable)?),
    };
    checked_payload_len(request.len()).map_err(unsendable)?;
    Ok(request)
}

/// A request the downcall cannot frame, which is past the cap, as a field
/// that outgrew its `u32` prefix is.
pub(crate) fn unframeable(err: EncodeError) -> Trap {
    unsendable(oversized(err))
}

/// The downcall that asks the guest to compile its Preamble.
pub fn compile_request() -> Result<Vec<u8>, Trap> {
    Downcall::Compile.encode().map_err(unframeable)
}

/// A message the host cannot send fails the invocation before the guest
/// is called.
fn unsendable(message: &str) -> Trap {
    Trap::Other(message.to_owned())
}

/// A guest that answered without an Outcome the envelope can frame — an
/// empty answer included — has nothing left to attribute, so it is a
/// `Trap` like every other way of failing to read the result.
pub fn read_outcome(bytes: Vec<u8>) -> Result<Outcome, Trap> {
    let empty = bytes.is_empty();
    Outcome::decode(bytes).map_err(|_| {
        Trap::Other(
            if empty {
                "Sandbox exited without producing a result"
            } else {
                "Sandbox produced an unrecognised result"
            }
            .to_string(),
        )
    })
}

/// A compile answer that does not frame is a `Trap` the caller treats like
/// any other failed compile.
pub fn read_compile_reply(bytes: &[u8]) -> Result<CompileReply, Trap> {
    CompileReply::decode(bytes)
        .map_err(|_| Trap::Other("Sandbox produced an unrecognised compile answer".to_string()))
}

/// What a compile answered, to replay in place of `preamble`'s source
/// snippets, or `None` where nothing can be replayed.
pub fn compiled_bytecodes(preamble: &Preamble, reply: CompileReply) -> Option<Vec<Vec<u8>>> {
    match reply {
        CompileReply::Ok(bytecodes) => {
            one_per_source(preamble, bytecodes).filter(|bytecodes| replay_fits(preamble, bytecodes))
        }
        CompileReply::Error(_) | CompileReply::Unsupported(_) => None,
    }
}

/// Each invocation sends the Preamble with every bytecode in place of its
/// source, so an answer that would carry it past the payload cap would trap
/// every invocation the source alone fits.
fn replay_fits(preamble: &Preamble, bytecodes: &[Vec<u8>]) -> bool {
    let mut replay = preamble.clone();
    let sources = replay
        .snippets
        .entries
        .iter_mut()
        .filter(|entry| matches!(entry, Snippet::Source { .. }));
    for (entry, body) in sources.zip(bytecodes) {
        *entry = Snippet::Bytecode { body: body.clone() };
    }
    replay
        .encode()
        .map_err(oversized)
        .and_then(within_cap)
        .is_ok()
}

/// A frontend replays each bytecode in place of one source snippet, in
/// order, so an answer of any other length leaves nothing to replay.
fn one_per_source(preamble: &Preamble, bytecodes: Vec<Vec<u8>>) -> Option<Vec<Vec<u8>>> {
    let sources = preamble
        .snippets
        .entries
        .iter()
        .filter(|entry| matches!(entry, Snippet::Source { .. }))
        .count();
    (bytecodes.len() == sources).then_some(bytecodes)
}

#[cfg(test)]
mod tests {
    use kobako_transport::envelope::Snippets;

    use super::*;

    /// One source between two bytecode snippets: a compile answers one
    /// bytecode for it.
    fn one_source() -> Preamble {
        let mut preamble = Preamble::default();
        preamble.snippets = Snippets {
            entries: vec![
                Snippet::Bytecode { body: vec![0xaa] },
                Snippet::Source {
                    name: "Only".into(),
                    body: "1".into(),
                },
                Snippet::Bytecode { body: vec![0xbb] },
            ],
        };
        preamble
    }

    // @behavior WE-089
    #[test]
    fn a_compiled_answer_of_another_length_leaves_nothing_compiled() {
        let preamble = one_source();

        assert_eq!(
            [
                one_per_source(&preamble, Vec::new()),
                one_per_source(&preamble, vec![vec![0x01], vec![0x02]]),
                one_per_source(&preamble, vec![vec![0x01]]),
            ],
            [None, None, Some(vec![vec![0x01]])],
            "a compiled answer through Driver#compile must be kept only when it carries one \
             bytecode per source snippet"
        );
    }

    #[test]
    fn an_eval_or_a_run_is_sent_in_the_message_its_frontend_wrote() {
        let entries = [
            Entry::eval(|message| message.extend_from_slice(b"1 + 1")),
            Entry::run("Entry", |message| message.extend_from_slice(b"\xc0")).unwrap(),
        ];
        for entry in entries {
            let (Entry::Eval { request } | Entry::Run { request }) = &entry else {
                unreachable!("only an eval and a run are built here");
            };
            assert_eq!(
                request_of(&entry).ok().map(|sent| sent.as_ptr()),
                Some(request.bytes().as_ptr()),
                "a {} through Runtime#invoke must be sent in the message its frontend wrote, not \
                 copied into another",
                entry.verb()
            );
        }
    }

    #[test]
    fn bytecode_is_replayed_only_while_the_preamble_it_makes_fits_the_cap() {
        let preamble = one_source();
        // The replay Preamble at exactly the cap, written out to be sure.
        let mut written = preamble.clone();
        written.snippets.entries[1] = Snippet::Bytecode { body: Vec::new() };
        let largest = kobako_transport::abi::MAX_MESSAGE_LEN - written.encode().unwrap().len();
        let answer = |len: usize| CompileReply::Ok(vec![vec![0; len]]);

        assert_eq!(
            [
                compiled_bytecodes(&preamble, answer(largest)).map(|bytecodes| bytecodes[0].len()),
                compiled_bytecodes(&preamble, answer(largest + 1))
                    .map(|bytecodes| bytecodes[0].len()),
            ],
            [Some(largest), None],
            "bytecode through Driver#compile must be replayed when the Preamble it makes is at the \
             16 MiB cap, and refused one byte past it"
        );
    }
}
