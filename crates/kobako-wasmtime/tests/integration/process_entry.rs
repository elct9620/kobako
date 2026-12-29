//! The bundled guest run as a process: its arguments reach it through WASI,
//! and each standard stream it is handed stands on the Host App's pipe.

use std::io::{Read, Write};

use crate::support;

use kobako_runtime::filesystem::{FMode, child_pipe};
use kobako_runtime::{ChildPipes, Completion, Entry, Runtime, SealedPreamble};
use kobako_transport::envelope::{Outcome, Preamble};

#[test]
fn a_process_reads_its_arguments_and_its_input_and_writes_the_host_apps_pipe() {
    let Some(driver) = support::bundled_driver() else {
        return;
    };
    let (stdin, mut feed) = child_pipe(FMode::READ).expect("a pipe opens");
    let (mut drain, stdout) = child_pipe(FMode::WRITE).expect("a pipe opens");
    feed.write_all(b"world\n").expect("the pipe takes a line");
    drop(feed);
    let snapshot = driver
        .invoke(
            Entry::Main {
                argv: ["-e", "print ARGV.first, ' ', $stdin.gets", "hello"]
                    .map(String::from)
                    .to_vec(),
                pipes: ChildPipes {
                    stdin: Some(stdin),
                    stdout: Some(stdout),
                    stderr: None,
                },
            },
            &SealedPreamble::new(&Preamble::default()),
            None,
            &[],
            None,
        )
        .expect("the invocation must start");
    let mut printed = String::new();
    drain
        .read_to_string(&mut printed)
        .expect("the guest's output reads to its end");
    let Completion::Outcome(outcome) = snapshot.completion else {
        panic!("the invocation must answer rather than trap");
    };
    assert_eq!(
        (outcome, printed),
        (Outcome::Ok(vec![0x00].into()), "hello world\n".to_string()),
        "Driver::invoke of Entry::Main must hand the guest its arguments and the Host App's \
         stdin, write its stdout into the Host App's pipe, and answer exit status 0"
    );
}
