//! The Preamble — what an invocation reads before its entry runs: the
//! paths the host bound, the snippets it preloaded, and the flags it set.
//!
//! It is a counted list of records rather than fixed positions, so a later
//! kind joins as a registry entry instead of a new position every reader
//! must expect. Each record says whether a reader that does not know its
//! kind may skip it, which keeps a restriction from lapsing silently on an
//! older Guest Binary.

use super::bytes::{Reader, Writer};
use super::{DecodeError, EncodeError, ErrorRecord, Origin, Panic, UNSUPPORTED_FLAG_ERROR, tag};

const SNIPPET_SOURCE: u8 = 0;
const SNIPPET_BYTECODE: u8 = 1;

const ADVISORY: u8 = 0;
const CRITICAL: u8 = 1;

/// What the host sets an invocation up with, read by the guest before any
/// entry runs. A later record kind becomes a field here, so it is built
/// from `Default` rather than a literal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Preamble {
    pub bindings: Bindings,
    pub snippets: Snippets,
    pub flags: Vec<Flag>,
}

/// The bound constant paths the guest installs proxies from. An empty
/// list means no Service is bound.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Bindings {
    pub paths: Vec<String>,
}

/// One preloaded snippet. Source carries the filename the guest compiles
/// under; bytecode does not, because its filename — when it has one — lives
/// in the bytecode's own debug section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Snippet {
    Source { name: String, body: String },
    Bytecode { body: Vec<u8> },
}

/// The preloaded snippets, in insertion order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snippets {
    pub entries: Vec<Snippet>,
}

/// A switch the host sets for this invocation's VM, by name. An empty
/// `value` is a plain switch. A Guest Binary that does not recognise the
/// name refuses the invocation when the flag is `critical`, and skips it
/// otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flag {
    pub name: String,
    pub value: String,
    pub critical: bool,
}

impl Flag {
    /// The Panic an invocation answers when nothing recognises this critical
    /// flag, worded once for the guest that reads the Preamble and the host
    /// standing in for a guest that never does.
    pub fn unsupported(&self) -> Panic {
        Panic {
            origin: Origin::Sandbox,
            error: ErrorRecord {
                name: UNSUPPORTED_FLAG_ERROR.into(),
                message: format!(
                    "this Guest Binary does not support the flag {:?}",
                    self.name
                ),
                backtrace: Vec::new(),
            },
            available: Vec::new(),
        }
    }
}

impl Preamble {
    /// A record of a kind this reader does not know is skipped when
    /// advisory and refused when critical. Bindings and snippets each
    /// appear at most once; an absent one reads as empty.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = Reader::new(bytes);
        // Each record costs at least its two leading bytes and a body length.
        let count = reader.read_count(
            2 + size_of::<u32>(),
            DecodeError::new("Preamble declares more records than it holds"),
        )?;
        let mut bindings = None;
        let mut snippets = None;
        let mut flags = Vec::new();
        for _ in 0..count {
            let critical = match reader.read_u8()? {
                ADVISORY => false,
                CRITICAL => true,
                _ => return Err(DecodeError::new("Preamble criticality must be 0 or 1")),
            };
            let kind = reader.read_u8()?;
            let body = reader.read_bytes()?;
            match kind {
                tag::BINDINGS => once(&mut bindings, decode_bindings(body)?)?,
                tag::SNIPPETS => once(&mut snippets, decode_snippets(body)?)?,
                tag::FLAG => flags.push(decode_flag(body, critical)?),
                kind if tag::is_assigned(kind) => {
                    return Err(DecodeError::new(
                        "Preamble record kind is assigned to another message",
                    ));
                }
                _ if critical => {
                    return Err(DecodeError::new(
                        "Preamble carries a critical record of a kind this reader does not know",
                    ));
                }
                _ => {}
            }
        }
        reader.finish()?;
        Ok(Preamble {
            bindings: bindings.unwrap_or_default(),
            snippets: snippets.unwrap_or_default(),
            flags,
        })
    }

    /// Empty bindings and snippets are left out, since an absent record
    /// already reads as empty.
    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let bindings = !self.bindings.paths.is_empty();
        let snippets = !self.snippets.entries.is_empty();
        let mut writer = Writer::new();
        writer.count(usize::from(bindings) + usize::from(snippets) + self.flags.len())?;
        if bindings {
            writer
                .u8(CRITICAL)
                .u8(tag::BINDINGS)
                .framed(|writer| write_bindings(writer, &self.bindings))?;
        }
        if snippets {
            writer
                .u8(CRITICAL)
                .u8(tag::SNIPPETS)
                .framed(|writer| write_snippets(writer, &self.snippets))?;
        }
        for flag in &self.flags {
            writer
                .u8(if flag.critical { CRITICAL } else { ADVISORY })
                .u8(tag::FLAG)
                .framed(|writer| write_flag(writer, flag))?;
        }
        Ok(writer.into_bytes())
    }
}

fn once<T>(slot: &mut Option<T>, value: T) -> Result<(), DecodeError> {
    if slot.replace(value).is_some() {
        return Err(DecodeError::new(
            "Preamble repeats a record that appears once",
        ));
    }
    Ok(())
}

fn decode_bindings(bytes: &[u8]) -> Result<Bindings, DecodeError> {
    let mut reader = Reader::new(bytes);
    let paths = reader.read_text_list()?;
    reader.finish()?;
    Ok(Bindings { paths })
}

fn write_bindings(writer: &mut Writer, bindings: &Bindings) -> Result<(), EncodeError> {
    writer.list(&bindings.paths)?;
    Ok(())
}

fn decode_snippets(bytes: &[u8]) -> Result<Snippets, DecodeError> {
    let mut reader = Reader::new(bytes);
    // Each entry costs at least a kind byte and a `u32` length.
    let count = reader.read_count(
        1 + size_of::<u32>(),
        DecodeError::new("Preamble snippets declare more entries than they hold"),
    )?;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        entries.push(match reader.read_u8()? {
            SNIPPET_SOURCE => Snippet::Source {
                name: reader.read_text()?.to_owned(),
                body: reader.read_text()?.to_owned(),
            },
            SNIPPET_BYTECODE => Snippet::Bytecode {
                body: reader.read_bytes()?.to_vec(),
            },
            _ => return Err(DecodeError::new("Preamble snippet kind must be 0 or 1")),
        });
    }
    reader.finish()?;
    Ok(Snippets { entries })
}

fn write_snippets(writer: &mut Writer, snippets: &Snippets) -> Result<(), EncodeError> {
    writer.count(snippets.entries.len())?;
    for entry in &snippets.entries {
        match entry {
            Snippet::Source { name, body } => {
                writer
                    .u8(SNIPPET_SOURCE)
                    .bytes(name.as_bytes())?
                    .bytes(body.as_bytes())?;
            }
            Snippet::Bytecode { body } => {
                writer.u8(SNIPPET_BYTECODE).bytes(body)?;
            }
        }
    }
    Ok(())
}

fn decode_flag(bytes: &[u8], critical: bool) -> Result<Flag, DecodeError> {
    let mut reader = Reader::new(bytes);
    let name = reader.read_text()?.to_owned();
    let value = reader.read_text()?.to_owned();
    reader.finish()?;
    Ok(Flag {
        name,
        value,
        critical,
    })
}

fn write_flag(writer: &mut Writer, flag: &Flag) -> Result<(), EncodeError> {
    writer
        .bytes(flag.name.as_bytes())?
        .bytes(flag.value.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flag(name: &str, value: &str, critical: bool) -> Flag {
        Flag {
            name: name.into(),
            value: value.into(),
            critical,
        }
    }

    /// One record body on its own, as a hand-built Preamble frames it.
    fn body(
        write: impl FnOnce(&mut Writer) -> Result<(), EncodeError>,
    ) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        write(&mut writer)?;
        Ok(writer.into_bytes())
    }

    fn encode_bindings(bindings: &Bindings) -> Result<Vec<u8>, EncodeError> {
        body(|writer| write_bindings(writer, bindings))
    }

    fn encode_snippets(snippets: &Snippets) -> Result<Vec<u8>, EncodeError> {
        body(|writer| write_snippets(writer, snippets))
    }

    fn encode_flag(flag: &Flag) -> Result<Vec<u8>, EncodeError> {
        body(|writer| write_flag(writer, flag))
    }

    fn record(critical: u8, kind: u8, body: &[u8]) -> Result<Vec<u8>, EncodeError> {
        let mut writer = Writer::new();
        writer.u8(critical).u8(kind).bytes(body)?;
        Ok(writer.into_bytes())
    }

    fn preamble_with(records: &[Vec<u8>]) -> Vec<u8> {
        let count = u32::try_from(records.len()).expect("a record count");
        let mut bytes = count.to_be_bytes().to_vec();
        for record in records {
            bytes.extend_from_slice(record);
        }
        bytes
    }

    // @behavior WE-050
    #[test]
    fn an_empty_preamble_counts_no_records() -> Result<(), EncodeError> {
        let encoded = Preamble::default().encode()?;
        assert_eq!(
            (encoded.as_slice(), Preamble::decode(&encoded)),
            (&[0u8, 0, 0, 0][..], Ok(Preamble::default())),
            "a Preamble with nothing set up through encode must write a zero count and read \
             back empty"
        );
        Ok(())
    }

    // @behavior WE-051
    #[test]
    fn bindings_round_trip_every_path() -> Result<(), EncodeError> {
        let preamble = Preamble {
            bindings: Bindings {
                paths: vec!["MyService::KV".into(), "File".into()],
            },
            ..Preamble::default()
        };
        assert_eq!(
            Preamble::decode(&preamble.encode()?),
            Ok(preamble),
            "every bound path through a Preamble's encode and decode must arrive in order"
        );
        Ok(())
    }

    // @behavior WE-052
    #[test]
    fn snippets_round_trip_both_kinds_in_order() -> Result<(), EncodeError> {
        let preamble = Preamble {
            snippets: Snippets {
                entries: vec![
                    Snippet::Source {
                        name: "Helper".into(),
                        body: "def helper; end".into(),
                    },
                    Snippet::Bytecode {
                        body: vec![0x52, 0x49, 0x54, 0x45],
                    },
                ],
            },
            ..Preamble::default()
        };
        assert_eq!(
            Preamble::decode(&preamble.encode()?),
            Ok(preamble),
            "source and bytecode snippets through a Preamble's encode and decode must arrive \
             in insertion order"
        );
        Ok(())
    }

    // @behavior WE-053
    #[test]
    fn an_absent_record_reads_as_empty() -> Result<(), EncodeError> {
        let bytes = preamble_with(&[record(0, 0x07, &encode_flag(&flag("f", "", false))?)?]);
        let preamble = Preamble::decode(&bytes).expect("a flag-only Preamble must decode");
        assert_eq!(
            (preamble.bindings, preamble.snippets),
            (Bindings::default(), Snippets::default()),
            "a Preamble carrying neither bindings nor snippets through decode must read both \
             as empty"
        );
        Ok(())
    }

    // @behavior WE-054
    #[test]
    fn golden_layout_pins_the_record_list() -> Result<(), EncodeError> {
        let preamble = Preamble {
            bindings: Bindings {
                paths: vec!["A".into()],
            },
            flags: vec![flag("n", "v", false)],
            ..Preamble::default()
        };
        assert_eq!(
            preamble.encode()?,
            vec![
                0, 0, 0, 2, // record count
                1, 0x05, // critical, kind: bindings
                0, 0, 0, 9, // body length
                0, 0, 0, 1, // path count
                0, 0, 0, 1, b'A', //
                0, 0x07, // advisory, kind: flag
                0, 0, 0, 10, // body length
                0, 0, 0, 1, b'n', // name
                0, 0, 0, 1, b'v', // value
            ],
            "a Preamble through encode must write a count, then each record as its \
             criticality, its kind, and its length-prefixed body"
        );
        Ok(())
    }

    // @behavior WE-055
    #[test]
    fn golden_layout_pins_the_snippet_entry_shape() -> Result<(), EncodeError> {
        let snippets = Snippets {
            entries: vec![
                Snippet::Source {
                    name: "N".into(),
                    body: "b".into(),
                },
                Snippet::Bytecode { body: vec![0x52] },
            ],
        };
        assert_eq!(
            encode_snippets(&snippets)?,
            vec![
                0, 0, 0, 2, // entry count
                0, // kind: source
                0, 0, 0, 1, b'N', // name, source only
                0, 0, 0, 1, b'b', // body
                1,    // kind: bytecode
                0, 0, 0, 1, 0x52, // body, no name
            ],
            "a source entry must encode as kind byte 0 with a name and a bytecode entry as \
             kind byte 1 with none, so the two stay distinguishable by their tag alone"
        );
        Ok(())
    }

    // @behavior WE-056
    #[test]
    fn an_unknown_snippet_kind_is_refused() -> Result<(), EncodeError> {
        let bytes = preamble_with(&[record(1, 0x06, &[0, 0, 0, 1, 9])?]);
        assert!(
            Preamble::decode(&bytes).is_err(),
            "a snippet kind that is neither source nor bytecode through Preamble::decode must \
             be refused"
        );
        Ok(())
    }

    // @behavior WE-057
    #[test]
    fn a_count_the_preamble_cannot_satisfy_is_refused() -> Result<(), EncodeError> {
        let records = [0xff, 0xff, 0xff, 0xff];
        let snippets = preamble_with(&[record(1, 0x06, &[0xff, 0xff, 0xff, 0xff])?]);
        // The count's own refusal, not a later read running out of bytes,
        // is what shows nothing was taken for it.
        let refusal = |bytes: &[u8]| {
            Preamble::decode(bytes)
                .err()
                .map(|err| err.message().to_owned())
        };
        assert_eq!(
            (refusal(&records), refusal(&snippets)),
            (
                Some("Preamble declares more records than it holds".to_owned()),
                Some("Preamble snippets declare more entries than they hold".to_owned())
            ),
            "a record or snippet count larger than what follows through Preamble::decode must \
             be refused for its count, before anything is allocated for it"
        );
        Ok(())
    }

    // @behavior WE-058
    #[test]
    fn trailing_bytes_are_refused() -> Result<(), EncodeError> {
        let mut past_the_list = Preamble::default().encode()?;
        past_the_list.push(0);
        let past_a_body = preamble_with(&[record(1, 0x05, &[0, 0, 0, 0, 0])?]);
        assert!(
            Preamble::decode(&past_the_list).is_err() && Preamble::decode(&past_a_body).is_err(),
            "bytes past the last record or past a record body's last field through \
             Preamble::decode must fail loudly as a framing desync"
        );
        Ok(())
    }

    // @behavior WE-077
    #[test]
    fn an_advisory_record_of_an_unknown_kind_is_skipped() -> Result<(), EncodeError> {
        let bytes = preamble_with(&[
            record(0, 0x7e, b"anything")?,
            record(
                1,
                0x05,
                &encode_bindings(&Bindings {
                    paths: vec!["A".into()],
                })?,
            )?,
        ]);
        assert_eq!(
            Preamble::decode(&bytes).map(|preamble| preamble.bindings.paths),
            Ok(vec!["A".to_string()]),
            "an advisory record of a kind the registry has not assigned through \
             Preamble::decode must be skipped, leaving the records around it intact"
        );
        Ok(())
    }

    // @behavior WE-078
    #[test]
    fn a_critical_record_of_an_unknown_kind_is_refused() -> Result<(), EncodeError> {
        let bytes = preamble_with(&[record(1, 0x7e, b"anything")?]);
        assert!(
            Preamble::decode(&bytes).is_err(),
            "a critical record of a kind the registry has not assigned through \
             Preamble::decode must be refused"
        );
        Ok(())
    }

    // @behavior WE-079
    #[test]
    fn a_record_kind_assigned_to_another_message_is_refused() -> Result<(), EncodeError> {
        for kind in [0x00, 0x01, 0x10] {
            let bytes = preamble_with(&[record(0, kind, b"")?]);
            assert!(
                Preamble::decode(&bytes).is_err(),
                "an advisory record of kind {kind:#04x}, which the registry assigns elsewhere, \
                 through Preamble::decode must be refused rather than skipped"
            );
        }
        Ok(())
    }

    // @behavior WE-080
    #[test]
    fn a_repeated_record_is_refused() -> Result<(), EncodeError> {
        let bindings = encode_bindings(&Bindings::default())?;
        let snippets = encode_snippets(&Snippets::default())?;
        for (kind, body) in [(0x05, bindings), (0x06, snippets)] {
            let bytes = preamble_with(&[record(1, kind, &body)?, record(1, kind, &body)?]);
            assert!(
                Preamble::decode(&bytes).is_err(),
                "a second record of kind {kind:#04x} through Preamble::decode must be refused"
            );
        }
        Ok(())
    }

    // @behavior WE-081
    #[test]
    fn flags_round_trip_with_their_criticality_in_order() -> Result<(), EncodeError> {
        let preamble = Preamble {
            flags: vec![flag("strict", "", true), flag("limit", "8", false)],
            ..Preamble::default()
        };
        assert_eq!(
            Preamble::decode(&preamble.encode()?),
            Ok(preamble),
            "flags through a Preamble's encode and decode must arrive in order, each with its \
             value and criticality"
        );
        Ok(())
    }

    // @behavior WE-082
    #[test]
    fn a_criticality_that_is_neither_value_is_refused() -> Result<(), EncodeError> {
        let bytes = preamble_with(&[record(2, 0x07, &encode_flag(&flag("f", "", false))?)?]);
        assert!(
            Preamble::decode(&bytes).is_err(),
            "a criticality byte other than 0 or 1 through Preamble::decode must be refused"
        );
        Ok(())
    }

    // @behavior WE-083
    #[test]
    fn records_read_the_same_in_any_order() -> Result<(), EncodeError> {
        let bindings = record(
            1,
            0x05,
            &encode_bindings(&Bindings {
                paths: vec!["A".into()],
            })?,
        )?;
        let flag = record(0, 0x07, &encode_flag(&flag("f", "", false))?)?;
        assert_eq!(
            Preamble::decode(&preamble_with(&[flag.clone(), bindings.clone()])),
            Preamble::decode(&preamble_with(&[bindings, flag])),
            "the same records in another order through Preamble::decode must read as the same \
             Preamble"
        );
        Ok(())
    }
}
