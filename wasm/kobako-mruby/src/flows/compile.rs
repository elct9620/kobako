//! The `compile` downcall — the Preamble's source snippets as bytecode.
//!
//! Each source snippet is compiled under the `(snippet:Name)` filename a
//! replay would give it, and dumped with its debug info, so the bytecode
//! replays with the same backtrace attribution. Nothing compiled here
//! runs. Bytecode snippets have nothing to compile and are left out.

use super::boot;
use super::panic::load_panic;
use crate::runtime::Kobako;
use beni::DumpOptions;
use kobako_transport::envelope::{CompileReply, Panic, Preamble, Snippet};

pub(crate) fn compile<G: crate::MrbGuest>(preamble: &Preamble) -> CompileReply {
    boot::with_vm::<G, _>(|kobako| {
        boot::apply_flags::<G>(kobako, &preamble.flags)?;
        compile_sources(kobako, &preamble.snippets.entries)
    })
    .map_or_else(
        |failure| CompileReply::Error(failure.error),
        CompileReply::Ok,
    )
}

/// One bytecode per source snippet in order, or the first failure: a
/// partial answer would replay some snippets as source and the rest as
/// bytecode for no gain.
fn compile_sources(kobako: &Kobako, snippets: &[Snippet]) -> Result<Vec<Vec<u8>>, Panic> {
    snippets
        .iter()
        .filter_map(|entry| match entry {
            Snippet::Source { name, body } => Some(compile_source(kobako, name, body)),
            Snippet::Bytecode { .. } => None,
        })
        .collect()
}

fn compile_source(kobako: &Kobako, name: &str, body: &str) -> Result<Vec<u8>, Panic> {
    let filename = boot::snippet_filename(name)?;
    let options = DumpOptions {
        debug_info: true,
        locals: false,
    };
    boot::snippet_context(kobako, &filename)?
        .generate_code(body.as_bytes())
        .and_then(|program| program.dump(kobako.mrb(), options))
        .and_then(|bytecode| reads_back(kobako, bytecode))
        .map_err(|err| load_panic(kobako, &filename, err))
}

/// `bytecode` once mruby reads it back as a program without running it.
/// mruby's dump can answer bytecode its own loader refuses, as it does for
/// a string of 64 KiB or more, whose length the dump writes in 16 bits; a
/// compile that answered it would fail every replay the source passes.
fn reads_back(kobako: &Kobako, bytecode: Vec<u8>) -> Result<Vec<u8>, beni::Error> {
    // SAFETY: `bytecode` is `Proc::dump`'s unmodified output from this
    // interpreter, and the program read is dropped without running.
    unsafe { kobako.mrb().read_irep(&bytecode) }.map(|_| bytecode)
}

#[cfg(test)]
mod tests {
    use beni::{Error, Mrb};

    use super::*;
    use crate::codec::ServesNothing;

    struct InstallsNothing;

    impl crate::MrbGuest for InstallsNothing {
        type Codec = ServesNothing;

        fn init_gems(_mrb: &Mrb) -> Result<(), Error> {
            Ok(())
        }
    }

    fn source(name: &str, body: &str) -> Snippet {
        Snippet::Source {
            name: name.into(),
            body: body.into(),
        }
    }

    /// A fresh VM per call, so a test compiles in one interpreter and
    /// replays in another, as a host does.
    fn compile_fresh(snippets: &[Snippet]) -> Result<Vec<Vec<u8>>, Panic> {
        let mrb = Mrb::open().expect("the interpreter must open");
        let kobako = Kobako::init::<InstallsNothing>(&mrb).expect("a bridge-only shell must boot");
        compile_sources(&kobako, snippets)
    }

    fn replay(bytecodes: &[Vec<u8>], script: &str) -> Result<String, String> {
        let mrb = Mrb::open().expect("the interpreter must open");
        for bytecode in bytecodes {
            // SAFETY: each blob is `compile_sources`' unmodified dump from
            // this same mruby release.
            unsafe { mrb.load_irep::<beni::Value>(bytecode) }.map_err(|err| err.message(&mrb))?;
        }
        mrb.eval::<String>(script).map_err(|err| err.message(&mrb))
    }

    // @behavior MR-019
    #[test]
    fn compiled_snippets_replay_what_their_source_defines() {
        let bytecodes = compile_fresh(&[
            source("Greeter", "module Greeter; def self.hi = 'hi'; end"),
            source("Shout", "module Shout; def self.of(s) = s.upcase; end"),
        ])
        .expect("snippets that parse must compile");

        assert_eq!(
            replay(&bytecodes, "Shout.of(Greeter.hi)"),
            Ok("HI".to_string()),
            "source snippets through compile must come back as bytecode that, replayed in \
             order in another interpreter, defines what the source defined"
        );
    }

    // @behavior MR-020
    #[test]
    fn compiled_snippets_keep_their_name_in_backtraces() {
        let bytecodes = compile_fresh(&[source("Boom", "def boom\n  raise 'x'\nend")])
            .expect("a snippet that parses must compile");

        let backtrace = replay(
            &bytecodes,
            "begin; boom; rescue => e; e.backtrace.first; end",
        );

        assert!(
            backtrace
                .as_deref()
                .is_ok_and(|line| line.starts_with("(snippet:Boom):2")),
            "a method from a compiled snippet must raise with a backtrace naming the snippet \
             and its line, as the source replay does, got {backtrace:?}"
        );
    }

    // @behavior MR-021
    #[test]
    fn compiling_runs_nothing_in_the_snippet() {
        let bytecodes = compile_fresh(&[source("Raises", "raise 'ran at compile'")]);

        assert!(
            bytecodes.is_ok(),
            "a snippet that raises when run through compile must still compile, since \
             compiling runs none of it"
        );
    }

    // @behavior MR-022
    #[test]
    fn one_snippet_that_does_not_compile_fails_the_whole_compile() {
        let failed = compile_fresh(&[source("Fine", "1"), source("Broken", "def (")])
            .expect_err("a snippet that does not parse must fail the compile");

        assert_eq!(
            (
                failed.error.name.as_str(),
                failed.error.message.starts_with("(snippet:Broken):")
            ),
            ("SyntaxError", true),
            "a snippet that does not parse through compile must fail the whole compile as a \
             SyntaxError naming the snippet"
        );
    }

    // @behavior MR-028
    #[test]
    fn a_snippet_whose_bytecode_would_not_read_back_fails_the_whole_compile() {
        let half = "x".repeat(32_768);
        let joined = format!("P = %q({half}) + %q({half})");
        let compiled = compile_fresh(&[source("Fine", "1"), source("Joined", &joined)]);

        assert_eq!(
            compiled.map_err(|failed| failed.error.name),
            Err("ScriptError".to_string()),
            "a snippet whose joined string literal reaches 64 KiB must fail the whole compile \
             as mruby's loader refuses its bytecode, since that bytecode would not replay"
        );
    }

    // @behavior MR-023
    #[test]
    fn compiling_the_same_snippets_twice_yields_the_same_bytes() {
        let snippets = [source(
            "Mixed",
            "module Mixed\n  RATE = 1.5\n  TABLE = { a: 1, 'b' => [2.25, :c] }\n  \
             def self.calc(x, *r, key: 3, &b) = b ? b.(x) : \"#{x} #{key}\"\nend",
        )];

        assert_eq!(
            compile_fresh(&snippets),
            compile_fresh(&snippets),
            "the same snippets compiled in two fresh interpreters must yield byte-identical \
             bytecode"
        );
    }

    #[test]
    fn bytecode_snippets_are_left_out() {
        let bytecodes = compile_fresh(&[
            Snippet::Bytecode {
                body: vec![0x52, 0x49, 0x54, 0x45],
            },
            source("Only", "1"),
        ])
        .expect("a source snippet beside a bytecode one must compile");

        assert_eq!(
            bytecodes.len(),
            1,
            "compile must answer one bytecode per source snippet and none for a bytecode one"
        );
    }
}
