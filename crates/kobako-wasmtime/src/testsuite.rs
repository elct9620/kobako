//! Runs wasi-testsuite's prebuilt preview1 tests as a preview1 Guest Binary
//! runs, wrapped in the preview1 adapter over kobako's WASI 0.2 host, each
//! over a Bind of its own copy of the directory it is handed. Only what kobako
//! deliberately does not answer may fail, and `testsuite-expected.txt` names
//! it.
//!
//! `rake crates:testsuite` fetches the suite at the version it pins, so no
//! test reaches the network. Where the suite was never fetched the test has
//! nothing to run: it says so and passes, and under CI it fails.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use kobako_runtime::filesystem::Bind;
use kobako_runtime::filesystem::Filesystem;
use kobako_runtime::grant::Grant;
use kobako_runtime::mount::{Access, Mount};
use kobako_runtime::profile::Profile;
use wasi_preview1_component_adapter_provider::WASI_SNAPSHOT_PREVIEW1_COMMAND_ADAPTER;
use wasmtime::component::Component;
use wasmtime::Store;
use wasmtime_wasi::I32Exit;

use crate::cache::load_engine;
use crate::component;
use crate::componentize::wrap;
use crate::config::Config;
use crate::invocation::Invocation;
use crate::testing::HostDir;
use crate::trap::arm_ticks;
use crate::wasi::Wasi;

/// The export a command runs, as `wasi:cli/run` names it at any version.
const RUN: &str = "wasi:cli/run@";

const SUITE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tmp/wasi-testsuite/tests/rust/testsuite/wasm32-wasip1"
);

/// What may fail, one test per line, with why after a `#`.
const EXPECTED_FAILURES: &str = include_str!("testsuite-expected.txt");

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("the copy must make its directory");
    for entry in fs::read_dir(from).expect("the suite's directory must list") {
        let entry = entry.expect("the suite's directory must list");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("an entry has a type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("the suite's file must copy");
        }
    }
}

/// What the test at `wasm` ended with: its exit code, or why it never reached
/// one.
fn run(wasm: &Path, root: &Path) -> Result<i32, String> {
    let engine = load_engine().map_err(|err| err.to_string())?;
    let bind = Bind::new(root).map_err(|err| err.to_string())?;
    let filesystem = Filesystem::new(bind).map_err(|err| format!("{err:?}"))?;
    let mount = Mount::new("/", filesystem, Access::ReadWrite).map_err(|err| err.to_string())?;
    let config = Config::for_profile(Profile::Permissive);
    let wasi = Wasi::for_invocation(&config, &[Grant::Mount(mount)], None)
        .map_err(|err| err.to_string())?;
    let mut store = Store::new(engine, Invocation::new(wasi));
    arm_ticks(&mut store);
    let deadline = Instant::now() + Duration::from_secs(30);
    let module = fs::read(wasm).map_err(|err| err.to_string())?;
    let wrapped = wrap(&module, WASI_SNAPSHOT_PREVIEW1_COMMAND_ADAPTER)?;
    let component = Component::from_binary(engine, &wrapped).map_err(|err| err.to_string())?;
    let run = component
        .component_type()
        .exports(engine)
        .map(|(name, _)| name.to_string())
        .find(|name| name.starts_with(RUN))
        .ok_or("the wrapped test exports no wasi:cli/run")?;
    let linker = component::linker().map_err(|err| err.to_string())?;
    let started = kobako_runtime::sched::run_task(Some(deadline), None, None, || {
        let instance = linker
            .instantiate(&mut store, &component)
            .map_err(|err| format!("{err:#}"))?;
        let start = instance
            .get_export_index(&mut store, None, &run)
            .and_then(|interface| instance.get_export_index(&mut store, Some(&interface), "run"))
            .and_then(|index| {
                instance
                    .get_typed_func::<(), (Result<(), ()>,)>(&mut store, index)
                    .ok()
            })
            .ok_or("the wrapped test's run takes no typed call")?;
        Ok::<_, String>(start.call(&mut store, ()))
    })
    .0?;
    match started {
        Ok((Ok(()),)) => Ok(0),
        Ok((Err(()),)) => Ok(1),
        Err(err) => match err.downcast_ref::<I32Exit>() {
            Some(exit) => Ok(exit.0),
            // A test aborts on its first failed assertion, which it wrote to
            // stderr, so that says what the call answered.
            None => Err(
                String::from_utf8_lossy(&store.data().wasi().stderr_capture().bytes).to_string(),
            ),
        },
    }
}

fn expected_failures() -> BTreeMap<String, String> {
    EXPECTED_FAILURES
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (name, why) = line.split_once('#').unwrap_or((line, ""));
            (name.trim().to_string(), why.trim().to_string())
        })
        .collect()
}

/// What each test of the suite at `suite` that did not exit with zero ended
/// with, by name. The tests share nothing, so they run on as many threads as
/// the host has cores.
fn failures(suite: &Path, wasms: &[PathBuf]) -> BTreeMap<String, String> {
    let scratch = HostDir::new("testsuite");
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(BTreeMap::new());
    let workers = thread::available_parallelism().map_or(1, usize::from);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(wasm) = wasms.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let name = wasm
                        .file_stem()
                        .expect("a test has a name")
                        .to_string_lossy()
                        .to_string();
                    let root = scratch.join(&name);
                    copy_tree(&suite.join("fs-tests.dir"), &root);
                    let ended = match run(wasm, &root) {
                        Ok(0) => continue,
                        Ok(code) => format!("exit {code}"),
                        Err(why) => why,
                    };
                    failed
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(name, ended);
                }
            });
        }
    });
    failed.into_inner().unwrap_or_else(PoisonError::into_inner)
}

// @behavior RT-192
#[test]
fn only_what_kobako_refuses_fails_wasi_testsuite() {
    let suite = PathBuf::from(SUITE);
    if !suite.exists() {
        assert!(
            std::env::var_os("CI").is_none(),
            "wasi-testsuite is not at {SUITE} under CI; run `rake crates:testsuite`"
        );
        eprintln!("skipped: wasi-testsuite is not at {SUITE}; run `rake crates:testsuite`");
        return;
    }
    let mut wasms: Vec<PathBuf> = fs::read_dir(&suite)
        .expect("the suite must list")
        .map(|entry| entry.expect("the suite must list").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "wasm"))
        .collect();
    wasms.sort();

    let failed = failures(&suite, &wasms);
    let expected = expected_failures();
    let unexpected: Vec<_> = failed
        .iter()
        .filter(|(name, _)| !expected.contains_key(*name))
        .collect();
    let passing: Vec<_> = expected
        .keys()
        .filter(|name| !failed.contains_key(*name))
        .collect();
    assert!(
        unexpected.is_empty() && passing.is_empty(),
        "wasi-testsuite through the preview1 adapter over kobako's WASI 0.2 host must fail \
         only what \
         testsuite-expected.txt names; unexpected failures: {unexpected:#?}; now passing: \
         {passing:?}"
    );
}
