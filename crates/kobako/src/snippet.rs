//! Preloaded snippets: the per-Sandbox replay table the Preamble carries
//! to the guest.
//!
//! The SDK twin of the Ruby gem's `Kobako::Catalog::Snippets`: an
//! insertion-ordered table sealed together with the Service registry,
//! replayed into the fresh guest before per-invocation source or
//! entrypoint resolution. Source entries carry their canonical
//! backtrace name; bytecode entries stay opaque — their name, when
//! present, lives in the RITE `debug_info` the guest reads at load
//! time.

use std::sync::OnceLock;

use kobako_runtime::runtime::{Runtime, SealedPreamble};
use kobako_transport::envelope::name::is_constant_name;
use kobako_transport::envelope::{self, Preamble, Snippet};

use crate::error::{ArgumentKind, Error};

/// Insertion-ordered snippet table for one Sandbox.
#[derive(Default)]
pub(crate) struct Snippets {
    table: envelope::Snippets,
    // Set once a compile answers, so a sealed table gains its bytecode
    // without a lock, and an invocation that began before replays the
    // source.
    bytecode_table: OnceLock<envelope::Snippets>,
    // The Preamble sealed with each table, encoded the first time an
    // invocation sends it.
    source_preamble: OnceLock<SealedPreamble>,
    bytecode_preamble: OnceLock<SealedPreamble>,
}

impl Snippets {
    /// The Preamble `seal` encodes with the table an invocation sends now:
    /// the bytecode once a compile answered, the source before. Each is
    /// sealed once, so every invocation after shares its bytes.
    pub(crate) fn sealed_preamble(
        &self,
        seal: impl FnOnce(&envelope::Snippets) -> SealedPreamble,
    ) -> SealedPreamble {
        match self.bytecode_table.get() {
            Some(table) => self.bytecode_preamble.get_or_init(|| seal(table)),
            None => self.source_preamble.get_or_init(|| seal(&self.table)),
        }
        .clone()
    }

    pub(crate) fn register_source(&mut self, name: &str, body: &str) -> Result<(), Error> {
        let snippet = self.source(name, body)?;
        self.add(snippet);
        Ok(())
    }

    /// The source snippet `add` can take. A duplicate name is refused, so
    /// backtrace attribution stays unambiguous.
    pub(crate) fn source(&self, name: &str, body: &str) -> Result<Snippet, Error> {
        if !is_constant_name(name) {
            return Err(Error::argument(
                ArgumentKind::Name,
                format!("snippet name must be a Ruby constant name (got {name:?})"),
            ));
        }
        let duplicate = self
            .table
            .entries
            .iter()
            .any(|entry| matches!(entry, Snippet::Source { name: taken, .. } if taken == name));
        if duplicate {
            return Err(Error::argument(
                ArgumentKind::Taken,
                format!("snippet {name:?} already preloaded"),
            ));
        }
        Ok(Snippet::Source {
            name: name.to_string(),
            body: body.to_string(),
        })
    }

    pub(crate) fn add(&mut self, snippet: Snippet) {
        self.table.entries.push(snippet);
    }

    /// Recorded verbatim; the guest validates it at first replay.
    pub(crate) fn register_binary(&mut self, body: Vec<u8>) {
        self.add(Snippet::Bytecode { body });
    }

    pub(crate) fn table(&self) -> &envelope::Snippets {
        self.bytecode_table.get().unwrap_or(&self.table)
    }

    /// Has `runtime` compile the source entries under `preamble`, which
    /// carries this table, and puts each bytecode it answers in place of
    /// its source, so every invocation after replays it instead of
    /// compiling again. When nothing comes back the source stays.
    pub(crate) fn compile(&self, runtime: &dyn Runtime, preamble: &Preamble) {
        let has_source = self
            .table
            .entries
            .iter()
            .any(|entry| matches!(entry, Snippet::Source { .. }));
        if !has_source {
            return;
        }
        let Some(bytecodes) = runtime.compile(preamble) else {
            return;
        };
        let mut bytecode_table = self.table.clone();
        let sources = bytecode_table
            .entries
            .iter_mut()
            .filter(|entry| matches!(entry, Snippet::Source { .. }));
        for (entry, body) in sources.zip(bytecodes) {
            *entry = Snippet::Bytecode { body };
        }
        let _ = self.bytecode_table.set(bytecode_table);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sealed_bytes(snippets: &Snippets) -> std::sync::Arc<[u8]> {
        snippets
            .sealed_preamble(|table| {
                let mut preamble = Preamble::default();
                preamble.snippets = table.clone();
                SealedPreamble::new(&preamble)
            })
            .bytes()
            .expect("a Preamble within the cap")
    }

    #[test]
    fn every_invocation_shares_the_preamble_sealed_with_the_table() {
        let mut snippets = Snippets::default();
        snippets.register_source("Helper", "X = 1").unwrap();
        let source_preamble = sealed_bytes(&snippets);
        let _ = snippets.bytecode_table.set(envelope::Snippets {
            entries: vec![Snippet::Bytecode { body: vec![0x01] }],
        });
        let bytecode_preamble = sealed_bytes(&snippets);
        assert!(
            !std::sync::Arc::ptr_eq(&source_preamble, &bytecode_preamble)
                && std::sync::Arc::ptr_eq(&bytecode_preamble, &sealed_bytes(&snippets)),
            "invocations after a compile must send the bytecode's Preamble, each sharing \
             the bytes sealed once rather than encoding them again"
        );
    }

    // Replay order is the property the guest depends on.
    #[test]
    fn the_table_carries_source_and_binary_entries_in_insertion_order() {
        let mut snippets = Snippets::default();
        snippets.register_source("Helper", "X = 1").unwrap();
        snippets.register_binary(vec![0x01, 0x02]);
        assert_eq!(
            snippets.table(),
            &envelope::Snippets {
                entries: vec![
                    Snippet::Source {
                        name: "Helper".into(),
                        body: "X = 1".into()
                    },
                    Snippet::Bytecode {
                        body: vec![0x01, 0x02]
                    },
                ]
            },
            "a mixed snippet table must reach the runtime in registration order"
        );
    }

    // @behavior S-085
    #[test]
    fn register_source_rejects_a_non_is_constant_name() {
        for name in ["lower", "1X", "X::Y", "", "Na-me"] {
            let mut snippets = Snippets::default();
            assert!(
                matches!(
                    snippets.register_source(name, "X = 1"),
                    Err(Error::Argument {
                        kind: ArgumentKind::Name,
                        ..
                    })
                ),
                "{name:?} must be rejected"
            );
        }
    }

    // @behavior S-194
    #[test]
    fn register_source_refuses_a_name_past_the_symbol_limit() {
        let name = format!("A{}", "b".repeat(65_534));
        let result = Snippets::default().register_source(&name, "X = 1");
        assert!(
            matches!(&result, Err(Error::Argument { kind: ArgumentKind::Name, message }) if message.contains("constant name")),
            "a snippet name one byte past the symbol limit through register_source must be refused, \
             naming the constraint"
        );
    }

    // @behavior S-086
    #[test]
    fn register_source_rejects_a_duplicate_name() {
        let mut snippets = Snippets::default();
        snippets.register_source("Helper", "X = 1").unwrap();
        assert!(matches!(
            snippets.register_source("Helper", "Y = 2"),
            Err(Error::Argument {
                kind: ArgumentKind::Taken,
                ..
            })
        ));
    }

    // @behavior S-120
    #[test]
    fn register_binary_entries_stay_anonymous_and_may_repeat() {
        let mut snippets = Snippets::default();
        snippets.register_binary(vec![0x01]);
        snippets.register_binary(vec![0x01]);
        assert_eq!(snippets.table().entries.len(), 2);
    }
}
