//! The requests a downcall and an upcall carry: a tag naming the
//! operation, then that operation's body.
//!
//! A tag the registry has not assigned reads as `Unknown` with its body
//! intact, so a receiver can serve it or answer it as unsupported. An
//! assigned tag already means one thing, so one this direction does not
//! carry as a request is a wire violation, as are an empty request and
//! the invalid tag; each body's own layout refuses what it cannot frame.

use super::bytes::{Reader, Writer};
use super::{tag, Call, DecodeError, EncodeError, Run, SpanEntry, SpanExit};

/// A request the host sends the guest.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Downcall {
    /// Run the user source, UTF-8, as one invocation.
    Eval(Vec<u8>),
    /// Call the entrypoint the Run names.
    Run(Run),
    /// Re-enter the block of the open Call `frame` counts to, from `0`
    /// at the outermost; `args` are its arguments, codec-encoded.
    Yield { frame: u32, args: Vec<u8> },
    /// Compile the Preamble's source Snippets without running them. It
    /// carries no body: what it compiles is the Preamble an invocation
    /// would read.
    Compile,
    /// Run the guest as a process, from the arguments WASI hands it. It
    /// carries no body: a process reads its program and its input as
    /// `ruby` does.
    Main,
    /// A tag the registry has not assigned, with the body it carried.
    Unknown { tag: UnknownTag, body: Vec<u8> },
}

impl Downcall {
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(bytes);
        let tag = read_tag(&mut reader)?;
        let body = reader.remaining();
        Ok(match tag {
            tag::EVAL => Downcall::Eval(body.to_vec()),
            tag::RUN => Downcall::Run(Run::decode(body)?),
            tag::YIELD => Downcall::Yield {
                frame: reader.read_u32()?,
                args: reader.remaining().to_vec(),
            },
            tag::COMPILE if body.is_empty() => Downcall::Compile,
            tag::COMPILE => return Err(DecodeError::new("a compile request carries no body")),
            tag::MAIN if body.is_empty() => Downcall::Main,
            tag::MAIN => return Err(DecodeError::new("a main request carries no body")),
            tag => Downcall::Unknown {
                tag: unknown(tag)?,
                body: body.to_vec(),
            },
        })
    }

    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        match self {
            Downcall::Eval(source) => writer.u8(tag::EVAL).remainder(source),
            Downcall::Run(run) => writer.u8(tag::RUN).remainder(&run.encode()?),
            Downcall::Yield { frame, args } => writer.u8(tag::YIELD).u32(*frame).remainder(args),
            Downcall::Compile => writer.u8(tag::COMPILE),
            Downcall::Main => writer.u8(tag::MAIN),
            Downcall::Unknown { tag, body } => writer.u8(tag.get()).remainder(body),
        };
        Ok(writer.into_bytes())
    }
}

/// A request the guest sends the host.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Upcall<'a> {
    /// Dispatch the Call to a Receiver.
    Call(Call<'a>),
    /// Open a span of the guest's own.
    SpanEntry(SpanEntry<'a>),
    /// Close a span the guest opened.
    SpanExit(SpanExit<'a>),
    /// A tag the registry has not assigned, with the body it carried.
    Unknown { tag: UnknownTag, body: &'a [u8] },
}

impl<'a> Upcall<'a> {
    pub fn decode(bytes: &'a [u8]) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(bytes);
        let tag = read_tag(&mut reader)?;
        let body = reader.remaining();
        Ok(match tag {
            tag::CALL => Upcall::Call(Call::decode(body)?),
            tag::SPAN_ENTRY => Upcall::SpanEntry(SpanEntry::decode(body)?),
            tag::SPAN_EXIT => Upcall::SpanExit(SpanExit::decode(body)?),
            tag => Upcall::Unknown {
                tag: unknown(tag)?,
                body,
            },
        })
    }

    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        match self {
            Upcall::Call(call) => writer.u8(tag::CALL).remainder(&call.encode()?),
            Upcall::SpanEntry(entry) => entry.encode(writer.u8(tag::SPAN_ENTRY)),
            Upcall::SpanExit(exit) => exit.encode(writer.u8(tag::SPAN_EXIT))?,
            Upcall::Unknown { tag, body } => writer.u8(tag.get()).remainder(body),
        };
        Ok(writer.into_bytes())
    }
}

/// A request tag the registry has not assigned. Only such a tag can name
/// an unknown request, so an unknown request never encodes as an
/// operation the registry already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownTag(u8);

impl UnknownTag {
    /// `None` when the registry assigns `tag`, the invalid tag included.
    pub fn new(tag: u8) -> Option<Self> {
        (!tag::is_assigned(tag)).then_some(UnknownTag(tag))
    }

    pub fn get(self) -> u8 {
        self.0
    }
}

fn read_tag(reader: &mut Reader<'_>) -> Result<u8, DecodeError> {
    match reader.read_u8()? {
        tag::INVALID => Err(DecodeError::new("request tag 0x00 is invalid")),
        tag => Ok(tag),
    }
}

fn unknown(tag: u8) -> Result<UnknownTag, DecodeError> {
    UnknownTag::new(tag).ok_or(DecodeError::new(
        "request tag is assigned to the other direction or to an answer",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::Target;

    // @behavior WE-071
    #[test]
    fn golden_layout_pins_each_request_tag() -> Result<(), EncodeError> {
        let run = Run {
            entrypoint: "M".into(),
            payload: vec![0x90],
        };
        let call = Call {
            target: Target::Path("K"),
            method: "m",
            block_given: false,
            payload: &[0x90],
        };
        assert_eq!(
            (
                Downcall::Eval(b"1".to_vec()).encode()?,
                Downcall::Run(run).encode()?,
                Downcall::Yield {
                    frame: 2,
                    args: vec![0x90],
                }
                .encode()?,
                Downcall::Compile.encode()?,
                Downcall::Main.encode()?,
                Upcall::Call(call).encode()?,
                Upcall::SpanEntry(SpanEntry { label: "p" }).encode()?,
                Upcall::SpanExit(SpanExit {
                    id: 3,
                    exception: None,
                    fields: Vec::new(),
                    dropped_fields: 0,
                })
                .encode()?,
            ),
            (
                vec![0x01, b'1'],
                vec![0x02, 0, 0, 0, 1, b'M', 0x90],
                vec![0x03, 0, 0, 0, 2, 0x90],
                vec![0x08],
                vec![0x0B],
                vec![
                    0x04, // tag: call
                    0,    // kind: path
                    0, 0, 0, 1, b'K', // target
                    0, 0, 0, 1, b'm', // method
                    0,    // block_given
                    0x90, // payload
                ],
                vec![0x09, b'p'],
                vec![
                    0x0A, // tag: span exit
                    0, 0, 0, 3, // id
                    0, // failed
                    0, 0, 0, 0, // fields
                    0, 0, 0, 0, // dropped fields
                ],
            ),
            "each request through Downcall and Upcall must open with its operation's tag \
             followed by its body alone"
        );
        Ok(())
    }

    #[test]
    fn every_downcall_round_trips() -> Result<(), EncodeError> {
        for request in [
            Downcall::Eval(b"1 + 1".to_vec()),
            Downcall::Run(Run {
                entrypoint: "Main".into(),
                payload: vec![0x90],
            }),
            Downcall::Yield {
                frame: 0,
                args: vec![0x91, 0x01],
            },
            Downcall::Compile,
            Downcall::Main,
            Downcall::Unknown {
                tag: UnknownTag::new(0xf0).unwrap(),
                body: vec![0xaa, 0xbb],
            },
        ] {
            assert_eq!(
                Downcall::decode(&request.encode()?),
                Ok(request),
                "a downcall request must survive an encode and decode unchanged"
            );
        }
        Ok(())
    }

    // @behavior WE-072
    #[test]
    fn an_unassigned_tag_reads_as_unknown_with_its_body() {
        assert_eq!(
            (
                Downcall::decode(&[0x0C, 0xff]),
                Upcall::decode(&[0xf0, 0x01, 0x02])
            ),
            (
                Ok(Downcall::Unknown {
                    tag: UnknownTag::new(0x0C).unwrap(),
                    body: vec![0xff]
                }),
                Ok(Upcall::Unknown {
                    tag: UnknownTag::new(0xf0).unwrap(),
                    body: &[0x01, 0x02]
                })
            ),
            "a request under a tag the registry has not assigned through Downcall and Upcall \
             must read as unknown with its body intact"
        );
    }

    // @behavior WE-073
    #[test]
    fn an_empty_request_is_refused() {
        assert!(
            Downcall::decode(&[]).is_err() && Upcall::decode(&[]).is_err(),
            "a request of no length through Downcall and Upcall must be refused"
        );
    }

    // @behavior WE-074
    #[test]
    fn a_request_under_the_invalid_tag_is_refused() {
        assert!(
            Downcall::decode(&[0x00, 0x01]).is_err() && Upcall::decode(&[0x00]).is_err(),
            "a request under tag 0x00 through Downcall and Upcall must be refused"
        );
    }

    // @behavior WE-075
    #[test]
    fn a_request_under_a_tag_assigned_elsewhere_is_refused() {
        assert_eq!(
            (
                Downcall::decode(&[0x04, 0x90]).is_err(),
                Downcall::decode(&[0x10, 0x90]).is_err(),
                Upcall::decode(&[0x01, b'1']).is_err(),
                Upcall::decode(&[0x15, 0x00]).is_err(),
            ),
            (true, true, true, true),
            "a request under the other direction's tag or an answer's arm through Downcall and \
             Upcall must be refused rather than read as unknown"
        );
    }

    // @behavior WE-084
    #[test]
    fn a_compile_request_carrying_a_body_is_refused() {
        assert!(
            Downcall::decode(&[0x08, 0x90]).is_err(),
            "a compile request with bytes after its tag through Downcall::decode must be \
             refused, since the operation reads its input from the Preamble"
        );
    }

    // @behavior WE-096
    #[test]
    fn a_main_request_carrying_a_body_is_refused() {
        assert!(
            Downcall::decode(&[0x0B, 0x90]).is_err(),
            "a main request with bytes after its tag through Downcall::decode must be \
             refused, since a process reads its arguments through WASI"
        );
    }

    // @behavior WE-076
    #[test]
    fn an_unknown_tag_cannot_be_made_from_an_assigned_one() {
        assert_eq!(
            [0x00, 0x01, 0x04, 0x08, 0x10, 0x15].map(UnknownTag::new),
            [None; 6],
            "an assigned tag or tag 0x00 through UnknownTag::new must be refused, so an \
             unknown request never encodes as a known operation"
        );
    }

    #[test]
    fn every_upcall_round_trips() -> Result<(), EncodeError> {
        let call = Call {
            target: Target::Handle(7),
            method: "m",
            block_given: true,
            payload: &[0x90],
        };
        for request in [
            Upcall::Call(call),
            Upcall::Unknown {
                tag: UnknownTag::new(0xf1).unwrap(),
                body: &[0xaa],
            },
        ] {
            assert_eq!(
                Upcall::decode(&request.encode()?),
                Ok(request),
                "an upcall request must survive an encode and decode unchanged"
            );
        }
        Ok(())
    }
}
