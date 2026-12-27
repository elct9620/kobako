//! What a `#run` carries into the guest.
//!
//! A payload is either bytes that are already final, or a builder the
//! verb runs once the invocation's Handle table exists. The second form
//! is not a convenience: a payload naming a host object carries the id
//! that invocation's table issued for it, and that table does not exist
//! until the invocation has begun.
//!
//! The verb takes this type rather than a codec's shape, so which schema
//! spells a payload is a choice made here — at a constructor — instead of
//! at the verb. `from_values` is the bundled codec's spelling; a host with its
//! own schema builds its bytes and hands them over.

use std::borrow::Cow;
use std::sync::Mutex;

use crate::error::Error;
use crate::handles::{HandleTable, Handles};

/// The payload one `run` carries.
///
/// Opaque: how a payload reaches its bytes is this crate's business, so
/// a later way of producing them adds a constructor rather than changing
/// what callers match on.
pub struct RunPayload<'a>(Source<'a>);

/// The caller's step from this invocation's table to finished bytes,
/// written after what the message it is handed holds.
type Finish<'a> = Box<dyn FnOnce(&Handles<'_>, Vec<u8>) -> Result<Vec<u8>, Error> + 'a>;

enum Source<'a> {
    /// Bytes the caller already holds — nothing in them names a host
    /// object, so no table is needed to finish them.
    Ready(Cow<'a, [u8]>),
    /// Bytes the caller finishes once the invocation's table exists.
    Deferred(Finish<'a>),
}

impl<'a> RunPayload<'a> {
    /// A payload that is already complete, owned or borrowed, copied once
    /// into the message that carries it.
    pub fn from_bytes(bytes: impl Into<Cow<'a, [u8]>>) -> Self {
        RunPayload(Source::Ready(bytes.into()))
    }

    /// A payload built against this invocation's Handle table — the form
    /// to use when the entrypoint is handed a capability, since the id
    /// standing for it is issued by that table. `build` writes the payload
    /// after what the message it is handed holds and returns that message,
    /// so the payload is never copied to be framed.
    pub fn from_fn(
        build: impl FnOnce(&Handles<'_>, Vec<u8>) -> Result<Vec<u8>, Error> + 'a,
    ) -> Self {
        RunPayload(Source::Deferred(Box::new(build)))
    }

    /// Write the payload after what `message` holds.
    pub(crate) fn write(
        self,
        table: &Mutex<HandleTable>,
        mut message: Vec<u8>,
    ) -> Result<Vec<u8>, Error> {
        match self.0 {
            Source::Ready(bytes) => {
                message.extend_from_slice(&bytes);
                Ok(message)
            }
            Source::Deferred(build) => build(&Handles::new(table), message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_built_payload_is_written_into_the_message_that_carries_it() {
        let table = Mutex::default();
        let mut handed = 0;
        let payload = RunPayload::from_fn(|_, mut message| {
            handed = message.as_ptr() as usize;
            message.extend_from_slice(&[0x90]);
            Ok(message)
        });

        let message = payload
            .write(&table, Vec::with_capacity(64))
            .expect("the payload writes");

        assert_eq!(
            message.as_ptr() as usize,
            handed,
            "a payload built through RunPayload::from_fn must be written into the message the \
             run sends, not copied into it"
        );
    }
}
