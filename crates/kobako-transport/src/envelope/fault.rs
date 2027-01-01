//! The host refusing or failing a Call.
//!
//! Every byte of a Fault is kobako's — a category and a message —
//! so it rides the envelope and a guest reads a refusal with no payload
//! codec at all.
//!
//! Distinct from an `ErrorRecord`, which travels the other way. The
//! direction decides what each carries: a Fault crosses host to guest,
//! where a backtrace would put host paths and object graphs in front of
//! untrusted code, so it structurally has none.

use super::bytes::{Reader, Writer};
use super::{DecodeError, EncodeError};

const KIND_RUNTIME: u8 = 0;
const KIND_ARGUMENT: u8 = 1;
const KIND_UNDEFINED: u8 = 2;
const KIND_INTERNAL: u8 = 3;
const KIND_BLOCK: u8 = 4;

/// Which failure a Fault reports.
///
/// The set grows, so a reader that meets a category it does not know
/// degrades rather than failing the exchange. `Undefined` stays
/// indistinguishable across its causes — an unbound path, an unknown
/// method, a rejected name — so a guest probing the surface learns
/// nothing from which refusal it got, which is also what makes it the
/// landing place for a category this reader predates: it attributes
/// nothing to the Service that a newer category might contradict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FaultKind {
    /// A Ruby exception raised inside the Service method.
    Runtime,
    /// The Service method refused its arguments, whether the call would
    /// not bind or the method rejected what it was given.
    Argument,
    /// No such member or method.
    Undefined,
    /// The exchange itself failed, so no Service outcome exists to
    /// report — the request was unreadable, or the host ran out of the
    /// resources the exchange needs. Separate from `Runtime` because
    /// retrying the same call against a working host would behave
    /// differently, which is not true of a Service that raised.
    Internal,
    /// The caller's own block raised while the Service was yielding to
    /// it, and the Service did not rescue it. The failure is the
    /// caller's, so it carries no host detail: the caller still holds
    /// the exception it raised and re-raises that, which is what the
    /// same code would do without a Sandbox between the two frames.
    Block,
}

impl FaultKind {
    fn tag(self) -> u8 {
        match self {
            FaultKind::Runtime => KIND_RUNTIME,
            FaultKind::Argument => KIND_ARGUMENT,
            FaultKind::Undefined => KIND_UNDEFINED,
            FaultKind::Internal => KIND_INTERNAL,
            FaultKind::Block => KIND_BLOCK,
        }
    }

    /// Read a category from its tag, degrading one this reader predates
    /// to the category that claims the least about what failed.
    fn from_tag(tag: u8) -> Self {
        match tag {
            KIND_RUNTIME => FaultKind::Runtime,
            KIND_ARGUMENT => FaultKind::Argument,
            KIND_INTERNAL => FaultKind::Internal,
            KIND_BLOCK => FaultKind::Block,
            _ => FaultKind::Undefined,
        }
    }

    /// The spelling the guest raises under and a frontend reports.
    pub fn name(self) -> &'static str {
        match self {
            FaultKind::Runtime => "runtime",
            FaultKind::Argument => "argument",
            FaultKind::Undefined => "undefined",
            FaultKind::Internal => "internal",
            FaultKind::Block => "block",
        }
    }

    /// Read a category from the name a frontend uses, or `None` when this
    /// build predates the name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "runtime" => Some(FaultKind::Runtime),
            "argument" => Some(FaultKind::Argument),
            "undefined" => Some(FaultKind::Undefined),
            "internal" => Some(FaultKind::Internal),
            "block" => Some(FaultKind::Block),
            _ => None,
        }
    }
}

/// A Service-level refusal: the guest re-raises it as a rescuable
/// exception, never a wasm trap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub kind: FaultKind,
    pub message: String,
    /// On `FaultKind::Block`, the yield whose block failed, counted from `0`
    /// at the invocation's first Yield Call. No other kind carries it.
    pub seq: Option<u32>,
}

impl Fault {
    pub fn new(kind: FaultKind, message: impl Into<String>) -> Self {
        Fault {
            kind,
            message: message.into(),
            seq: None,
        }
    }

    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let kind = FaultKind::from_tag(reader.read_u8()?);
        let message = reader.read_text()?.to_owned();
        let seq = match kind {
            FaultKind::Block if !reader.rest().is_empty() => Some(reader.read_u32()?),
            _ => None,
        };
        // A Fault gains fields as the contract does, and it is the last
        // thing a Reply carries, so whatever follows the fields this
        // reader knows belongs to a later version of them.
        reader.skip_unknown_fields();
        Ok(Fault { kind, message, seq })
    }

    pub(crate) fn write<'w>(&self, writer: &'w mut Writer) -> Result<&'w mut Writer, EncodeError> {
        let writer = writer.u8(self.kind.tag()).bytes(self.message.as_bytes())?;
        Ok(match (self.kind, self.seq) {
            (FaultKind::Block, Some(seq)) => writer.u32(seq),
            _ => writer,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // @behavior WE-038
    #[test]
    fn every_kind_round_trips_through_the_wire() -> Result<(), EncodeError> {
        for kind in [
            FaultKind::Runtime,
            FaultKind::Argument,
            FaultKind::Undefined,
            FaultKind::Internal,
            FaultKind::Block,
        ] {
            let fault = Fault::new(kind, "boom");
            let mut w = Writer::new();
            fault.write(&mut w)?;
            let bytes = w.into_bytes();
            let mut r = Reader::new(&bytes);
            assert_eq!(
                Fault::read(&mut r),
                Ok(fault),
                "every Fault kind must survive an encode and decode unchanged"
            );
        }
        Ok(())
    }

    // @behavior WE-039
    #[test]
    fn a_kind_the_reader_does_not_know_degrades_to_undefined() {
        let bytes = vec![0xfe, 0, 0, 0, 1, b'x'];
        let mut r = Reader::new(&bytes);
        assert_eq!(
            Fault::read(&mut r),
            Ok(Fault::new(FaultKind::Undefined, "x")),
            "a Fault category added after this reader was built must deliver its message \
             under the category that claims the least, not fail the exchange"
        );
    }

    // @behavior WE-040
    #[test]
    fn a_field_the_reader_does_not_know_is_skipped() -> Result<(), EncodeError> {
        let mut w = Writer::new();
        Fault::new(FaultKind::Undefined, "no such method").write(&mut w)?;
        w.bytes(b"a field a later contract version appended")?;
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        assert_eq!(
            Fault::read(&mut r),
            Ok(Fault::new(FaultKind::Undefined, "no such method")),
            "a Fault field added after this reader was built must be skipped, so the \
             fields it does know still arrive"
        );
        Ok(())
    }

    // @behavior WE-041
    #[test]
    fn golden_layout_is_kind_then_message() -> Result<(), EncodeError> {
        let mut w = Writer::new();
        Fault::new(FaultKind::Argument, "m").write(&mut w)?;
        assert_eq!(
            w.into_bytes(),
            vec![
                1, // kind: argument
                0, 0, 0, 1, b'm', // message
            ],
            "the Fault byte layout must stay fixed for both peers to agree"
        );
        Ok(())
    }

    // @behavior WE-098 WE-099
    #[test]
    fn a_block_fault_names_its_yield_after_the_message() -> Result<(), EncodeError> {
        let without_seq = Fault::new(FaultKind::Block, "m");
        let with_seq = Fault {
            seq: Some(7),
            ..without_seq.clone()
        };
        let layouts: [(Fault, &[u8]); 2] = [
            (without_seq, &[4, 0, 0, 0, 1, b'm']),
            (with_seq, &[4, 0, 0, 0, 1, b'm', 0, 0, 0, 7]),
        ];
        for (fault, bytes) in layouts {
            let mut w = Writer::new();
            fault.write(&mut w)?;
            assert_eq!(
                w.into_bytes(),
                bytes,
                "a block Fault must write its yield's number after its message, and nothing \
                 where it names none"
            );
            assert_eq!(
                Fault::read(&mut Reader::new(bytes)),
                Ok(fault),
                "a block Fault must read back with the yield it names, or none where it ends \
                 at its message"
            );
        }
        Ok(())
    }

    // @behavior WE-042 WE-043
    #[test]
    fn names_map_both_ways() {
        for kind in [
            FaultKind::Runtime,
            FaultKind::Argument,
            FaultKind::Undefined,
            FaultKind::Internal,
            FaultKind::Block,
        ] {
            assert_eq!(
                FaultKind::from_name(kind.name()),
                Some(kind),
                "a kind's name must read back as the same kind"
            );
        }
        assert_eq!(
            FaultKind::from_name("other"),
            None,
            "a name this build predates must not resolve to a kind"
        );
    }
}
