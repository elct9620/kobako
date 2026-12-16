//! The Run envelope — the host→guest request one `#run` invocation carries.
//!
//! Run is Call's reverse-direction sibling — `entrypoint` routes it, the
//! payload feeds it. It carries no `method` because the entrypoint is
//! invoked through its own `#call`, and no `block_given` because `#run`
//! supplies no block. It is the body of a `run` downcall.

use super::bytes::{Reader, Writer};
use super::{DecodeError, EncodeError};

/// One `#run` invocation: which top-level constant, and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub entrypoint: String,
    pub payload: Vec<u8>,
}

impl Run {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(bytes);
        let entrypoint = reader.read_text()?.to_owned();
        Ok(Run {
            entrypoint,
            payload: reader.remaining().to_vec(),
        })
    }

    pub(crate) fn write<'w>(&self, writer: &'w mut Writer) -> Result<&'w mut Writer, EncodeError> {
        Ok(writer
            .bytes(self.entrypoint.as_bytes())?
            .remainder(&self.payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes `run` writes as a run downcall's body.
    fn body(run: &Run) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        run.write(&mut writer)?;
        Ok(writer.into_bytes())
    }

    // @behavior WE-044
    #[test]
    fn a_run_round_trips() -> Result<(), EncodeError> {
        let run = Run {
            entrypoint: "Entry".into(),
            payload: vec![0x92, 0x90, 0x80],
        };
        let encoded = body(&run)?;
        assert_eq!(
            Run::decode(&encoded),
            Ok(run),
            "a Run must survive a host encode and decode unchanged"
        );
        Ok(())
    }

    // @behavior WE-045
    #[test]
    fn a_run_with_no_arguments_round_trips() -> Result<(), EncodeError> {
        let run = Run {
            entrypoint: "Entry".into(),
            payload: Vec::new(),
        };
        let encoded = body(&run)?;
        assert_eq!(
            Run::decode(&encoded),
            Ok(run),
            "a Run with an empty payload must decode as empty, not as a truncation"
        );
        Ok(())
    }

    // @behavior WE-046
    #[test]
    fn golden_layout_pins_the_run_field_order() -> Result<(), EncodeError> {
        let run = Run {
            entrypoint: "E".into(),
            payload: vec![0xc0],
        };
        assert_eq!(
            body(&run)?,
            vec![
                0, 0, 0, 1, b'E', // entrypoint
                0xc0, // payload remainder
            ],
            "the Run byte layout must stay fixed for both peers to agree"
        );
        Ok(())
    }
}
