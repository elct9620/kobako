//! The message of a downcall the host sends, written before it is sent.
//!
//! A frontend copies the body it was handed straight after the header the
//! transport wrote, so the request it sends is that message and nothing is
//! copied again to frame it.

use super::bytes::Writer;
use super::{tag, EncodeError};

/// A downcall's message as the host sends it: the transport's header, then
/// the body a frontend writes after it. The header is set again once the
/// body is written, so the request's kind and where it goes are the
/// transport's to decide: a frontend that touches the header spoils only
/// its own body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DowncallMessage {
    message: Vec<u8>,
    body: usize,
}

impl DowncallMessage {
    /// An eval downcall whose source `source` writes.
    pub fn eval(source: impl FnOnce(&mut Vec<u8>)) -> Self {
        Self::write(&[tag::EVAL], source)
    }

    /// A run downcall to `entrypoint` whose arguments `payload` writes.
    pub fn run(entrypoint: &str, payload: impl FnOnce(&mut Vec<u8>)) -> Result<Self, EncodeError> {
        let mut header = Writer::new();
        header.u8(tag::RUN).bytes(entrypoint.as_bytes())?;
        Ok(Self::write(&header.into_bytes(), payload))
    }

    /// A yield downcall to the block of the open Call `frame` counts to,
    /// whose arguments `args` writes.
    pub fn yield_to(frame: u32, args: impl FnOnce(&mut Vec<u8>)) -> Self {
        let mut header = Writer::new();
        header.u8(tag::YIELD).u32(frame);
        Self::write(&header.into_bytes(), args)
    }

    fn write(header: &[u8], body: impl FnOnce(&mut Vec<u8>)) -> Self {
        let start = header.len();
        let mut message = header.to_vec();
        body(&mut message);
        if message.len() < start {
            message.resize(start, 0);
        }
        message[..start].copy_from_slice(header);
        DowncallMessage {
            message,
            body: start,
        }
    }

    /// What the frontend wrote: the source, or the arguments.
    pub fn body(&self) -> &[u8] {
        &self.message[self.body..]
    }

    /// The whole message, as the guest is handed it.
    pub fn bytes(&self) -> &[u8] {
        &self.message
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::{Downcall, Run};

    #[test]
    fn each_downcall_carries_the_body_written_after_its_header() {
        let body = |message: &mut Vec<u8>| message.extend_from_slice(b"1 + 1");
        let run = DowncallMessage::run("Entry", body).unwrap();
        let yielded = DowncallMessage::yield_to(3, body);
        let eval = DowncallMessage::eval(body);
        assert_eq!(
            [
                Downcall::decode(eval.bytes()),
                Downcall::decode(run.bytes()),
                Downcall::decode(yielded.bytes()),
            ],
            [
                Ok(Downcall::Eval(b"1 + 1")),
                Ok(Downcall::Run(Run {
                    entrypoint: "Entry",
                    payload: b"1 + 1",
                })),
                Ok(Downcall::Yield {
                    frame: 3,
                    args: b"1 + 1",
                }),
            ],
            "a DowncallMessage must send the body its frontend wrote under the header the \
             transport wrote"
        );
    }

    #[test]
    fn a_frontend_that_rewrites_the_header_still_sends_the_same_request() {
        let rewrites: [fn(&mut Vec<u8>); 2] = [
            |message| *message = vec![0x14, 0, 0, 0, 9, 0x2a],
            |message| message.clear(),
        ];
        for rewrite in rewrites {
            let eval = DowncallMessage::eval(rewrite);
            let run = DowncallMessage::run("Entry", rewrite).unwrap();
            let yielded = DowncallMessage::yield_to(3, rewrite);
            assert!(
                matches!(Downcall::decode(eval.bytes()), Ok(Downcall::Eval(_)))
                    && matches!(
                        Downcall::decode(run.bytes()),
                        Ok(Downcall::Run(Run {
                            entrypoint: "Entry",
                            ..
                        }))
                    )
                    && matches!(
                        Downcall::decode(yielded.bytes()),
                        Ok(Downcall::Yield { frame: 3, .. })
                    ),
                "a DowncallMessage whose frontend rewrote its header must still send the request \
                 kind and the target the transport wrote, since they are the transport's to decide"
            );
        }
    }
}
