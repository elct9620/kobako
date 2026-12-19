//! Process-wide caches for the wasmtime `Engine` and the compiled Guest
//! Binary, plus the on-disk compiled-artifact cache.
//!
//! Wasm engine types stay hidden from the Host App and downstream
//! gems. To amortise Engine creation and
//! JIT compilation across multiple sandbox constructions, the
//! driver keeps a process-scope shared Engine and a per-path cache of what
//! it compiled, a core module or a component. Both are transparent to
//! frontends, which construct a `Driver` via `Driver::from_file` and never
//! see either.
//!
//! Across processes, the Cranelift compile cost is amortised by a
//! best-effort `.cwasm` disk cache keyed by the SHA-256 of the Guest
//! Binary bytes and the engine that compiles them; every cache failure
//! falls back to in-process compilation.
//!
//! Concurrency: the Mutex is held only for the HashMap lookup and insert,
//! never across a compile, so threads building Drivers at once do not
//! wait on each other. Two concurrent misses on one path both compile,
//! and the later insert wins with an equivalent one.
//!
//! The engine's epoch ticker is the process's too: one thread, awake only
//! while a guest may run.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, Thread};
use std::time::{Duration, SystemTime};

#[cfg(unix)]
use unix::PrivateDir;
#[cfg(windows)]
use windows::PrivateDir;

use sha2::{Digest, Sha256};
use wasmtime::component::Component;
use wasmtime::{Config as WtConfig, Engine as WtEngine, Module as WtModule};

use kobako_runtime::error::SetupError;
use kobako_runtime::fork::ProcessLocal;

static SHARED_ENGINE: OnceLock<WtEngine> = OnceLock::new();
static COMPILED_CACHE: OnceLock<Mutex<HashMap<PathBuf, Compiled>>> = OnceLock::new();

/// A Guest Binary compiled for the shared Engine, as the kind of Wasm its
/// bytes are.
#[derive(Clone)]
pub(crate) enum Compiled {
    Module(WtModule),
    Component(Component),
}

impl Compiled {
    /// Compile `binary` as `kind`.
    fn new(engine: &WtEngine, binary: &[u8], kind: Kind) -> wasmtime::Result<Self> {
        match kind {
            Kind::Module => WtModule::from_binary(engine, binary).map(Self::Module),
            Kind::Component => Component::from_binary(engine, binary).map(Self::Component),
        }
    }

    fn serialize(&self) -> wasmtime::Result<Vec<u8>> {
        match self {
            Self::Module(module) => module.serialize(),
            Self::Component(component) => component.serialize(),
        }
    }
}

/// Which kind of Wasm a binary is, read from its header.
#[derive(Clone, Copy)]
enum Kind {
    Module,
    Component,
}

impl Kind {
    fn of(binary: &[u8]) -> Self {
        if wasmparser::Parser::is_component(binary) {
            Self::Component
        } else {
            Self::Module
        }
    }
}

/// Ticker cadence for the process-singleton epoch ticker. Bounds the
/// granularity of the wall-clock timeout: the
/// `epoch_deadline_callback` fires once per tick (`Continue(1)`), so the
/// trap can lag the deadline by at most one tick under nominal
/// scheduling. 10 ms keeps the lag small enough that it does not skew
/// short test timeouts while leaving the ticker cheap (one wake-up per
/// 10 ms across the whole process, while a guest may run).
const EPOCH_TICK: Duration = Duration::from_millis(10);

/// The exceptions proposal is on because the mruby wasi build emits
/// new-style exception handling (`-mllvm -wasm-use-legacy-eh=false`) for
/// its setjmp path. Epoch interruption backs the wall-clock cap, driven by
/// one ticker thread per process.
pub(crate) fn load_engine() -> Result<&'static WtEngine, SetupError> {
    if let Some(engine) = SHARED_ENGINE.get() {
        spawn_epoch_ticker(engine)?;
        return Ok(engine);
    }
    let mut config = WtConfig::new();
    config.wasm_exceptions(true);
    config.epoch_interruption(true);
    catch_traps(&mut config);
    let engine =
        WtEngine::new(&config).map_err(|e| SetupError::Dead(format!("engine init: {e}")))?;
    let engine = SHARED_ENGINE.get_or_init(|| engine);
    spawn_epoch_ticker(engine)?;
    Ok(engine)
}

/// macOS hands a guest's faults to wasmtime over a Mach port by default,
/// which no forked child can use; POSIX signals carry across a fork. The
/// choice belongs to the whole process, so every Engine in it must make the
/// same one, or wasmtime panics creating the one that differs.
fn catch_traps(config: &mut WtConfig) {
    config.macos_use_mach_ports(!cfg!(feature = "posix-signals-on-macos"));
}

/// The ticker is the process's own: a forked child, which inherits the Engine
/// but no thread, starts one of its own, or no deadline would fire in it. A
/// host with no thread to start for it fails the caller, and the next caller
/// starts it again.
///
/// It ticks while a Store is ticked and sleeps while none is, so a process
/// whose Sandboxes are idle wakes for nothing.
fn spawn_epoch_ticker(engine: &WtEngine) -> Result<(), SetupError> {
    TICKER.with(|ticker| {
        if ticker.is_none() {
            let engine = engine.clone();
            let handle = thread::Builder::new()
                .name("kobako-epoch-ticker".into())
                .spawn(move || loop {
                    if TICKED_STORES.is_empty() {
                        thread::park();
                    } else {
                        thread::sleep(EPOCH_TICK);
                        engine.increment_epoch();
                    }
                })
                .map_err(|err| SetupError::Dead(format!("can't create Thread: {err}")))?;
            *ticker = Some(handle.thread().clone());
        }
        Ok(())
    })
}

static TICKER: ProcessLocal<Thread> = ProcessLocal::new();

/// The Stores ticked now. A forked child inherits the count with the memory,
/// so one a parent's other thread held is counted in the child for good: its
/// ticker never sleeps, and none of its deadlines goes unticked.
static TICKED_STORES: TickedStores = TickedStores::new();

/// How many Stores the ticker ticks for.
struct TickedStores(AtomicUsize);

impl TickedStores {
    const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }

    /// Count one more, answering whether it is the first: the one the ticker
    /// may be asleep for.
    fn add_one(&self) -> bool {
        self.0.fetch_add(1, Ordering::SeqCst) == 0
    }

    fn remove_one(&self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }

    /// Whether the ticker has no Store to tick for.
    fn is_empty(&self) -> bool {
        self.0.load(Ordering::SeqCst) == 0
    }
}

/// One Store the ticker ticks for, from its deadline's arming until it drops:
/// a guest's code runs in no Store but a ticked one, so each tick that would
/// stop it comes.
pub(crate) struct TickedStore(());

impl TickedStore {
    /// The first ticked Store wakes the ticker, which reads the count again
    /// before it sleeps, so it never sleeps past one.
    pub(crate) fn new() -> Self {
        if TICKED_STORES.add_one() {
            let ticker = TICKER.with(|ticker| ticker.clone());
            if let Some(ticker) = ticker {
                ticker.unpark();
            }
        }
        Self(())
    }
}

impl Drop for TickedStore {
    fn drop(&mut self) {
        TICKED_STORES.remove_one();
    }
}

/// The Guest Binary at `path`, text or binary, compiled as the core module or
/// component it is. A missing file answers `SetupError::GuestBinaryNotFound`,
/// the common state of a fresh clone before `rake compile`.
pub(crate) fn load_compiled(path: &Path) -> Result<Compiled, SetupError> {
    let cache = COMPILED_CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    if let Some(compiled) = cache
        .lock()
        .expect("compiled cache mutex poisoned")
        .get(path)
        .cloned()
    {
        return Ok(compiled);
    }

    if !path.exists() {
        return Err(SetupError::GuestBinaryNotFound(format!(
            "Sandbox runtime not found at {}",
            path.display()
        )));
    }

    let bytes = fs::read(path).map_err(|e| {
        SetupError::Dead(format!(
            "failed to read Sandbox runtime at {}: {e}",
            path.display()
        ))
    })?;
    let not_compiled = |e: &dyn std::fmt::Display| {
        SetupError::Dead(format!("failed to compile Sandbox runtime: {e}"))
    };
    let binary = wat::parse_bytes(&bytes).map_err(|e| not_compiled(&e))?;
    let kind = Kind::of(&binary);
    let engine = load_engine()?;
    let artifact = artifact_path(engine, &bytes);
    let compiled = match artifact
        .as_deref()
        .and_then(|p| load_artifact(engine, p, kind))
    {
        Some(compiled) => compiled,
        None => {
            let compiled = Compiled::new(engine, &binary, kind).map_err(|e| not_compiled(&e))?;
            if let Some(p) = artifact.as_deref() {
                store_artifact(&compiled, p);
            }
            compiled
        }
    };
    cache
        .lock()
        .expect("compiled cache mutex poisoned")
        .insert(path.to_path_buf(), compiled.clone());
    Ok(compiled)
}

/// Retention window for unused cache entries. A hit refreshes the
/// artifact's mtime, so only entries no process has loaded for the
/// whole window are removed by `prune_stale`.
const ARTIFACT_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Content addressing makes a rebuilt Guest Binary a new entry rather than
/// an invalidation problem. The engine segment names the wasmtime release
/// and Config that compiled the artifact, because wasmtime's own
/// deserialize check compares only the major version: without it, an
/// artifact from a release with a since-fixed miscompile would load
/// under the patched one.
fn artifact_path(engine: &WtEngine, wasm_bytes: &[u8]) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(cache_home)?;
    let digest = Sha256::digest(wasm_bytes);
    let mut name = String::with_capacity(96);
    for byte in digest {
        let _ = write!(name, "{:02x}", byte);
    }
    let _ = write!(name, "-{:016x}.cwasm", engine_key(engine));
    Some(base.join("kobako").join(name))
}

/// Where the platform keeps a user's caches when `XDG_CACHE_HOME` names
/// none: `~/.cache` on Unix, as the XDG Base Directory spec sets, and the
/// local application data folder on Windows.
#[cfg(unix)]
fn cache_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache"))
}

#[cfg(windows)]
fn cache_home() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// wasmtime's hash of everything an artifact's compatibility depends on,
/// its full release version included. `DefaultHasher::new` is unseeded,
/// so every process of one build derives the same key.
fn engine_key(engine: &WtEngine) -> u64 {
    let mut hasher = DefaultHasher::new();
    engine.precompile_compatibility_hash().hash(&mut hasher);
    hasher.finish()
}

/// A hit refreshes the file's mtime, so the retention window measures time
/// since last use rather than since creation. A component's artifact is read
/// whole before it is deserialized, as wasmtime offers no open-file form for
/// one.
fn load_artifact(engine: &WtEngine, artifact: &Path, kind: Kind) -> Option<Compiled> {
    use std::io::Read as _;
    let dir = PrivateDir::open(artifact.parent()?)?;
    let mut file = dir.open_entry(artifact.file_name()?)?;
    let _ = file.set_modified(SystemTime::now());
    // SAFETY: deserializing trusts the artifact bytes, and the open-file form
    // needs them unchanged while the Module lives. The file was opened
    // through the directory `PrivateDir::open` checked, which no other user
    // can write, so it is an artifact this module stored, addressed by the
    // content hash of the Guest Binary being constructed — it carries
    // exactly that binary's trust.
    match kind {
        Kind::Module => unsafe { WtModule::deserialize_open_file(engine, file) }
            .ok()
            .map(Compiled::Module),
        Kind::Component => {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).ok()?;
            unsafe { Component::deserialize(engine, &bytes) }
                .ok()
                .map(Compiled::Component)
        }
    }
}

/// The temp-file and rename pair keeps concurrent processes from observing
/// a partial write, and syncing the bytes before the rename keeps a crash
/// from leaving the artifact's name over blocks never written, which the
/// unsafe deserialize would trust. Failures are swallowed because the
/// cache is only an optimisation, and pruning on write keeps the
/// directory bounded across rebuilds.
fn store_artifact(compiled: &Compiled, artifact: &Path) {
    use std::io::Write as _;
    let (Some(dir), Some(name)) = (artifact.parent(), artifact.file_name()) else {
        return;
    };
    let Ok(bytes) = compiled.serialize() else {
        return;
    };
    if PrivateDir::create(dir).is_err() {
        return;
    }
    let Some(dir) = PrivateDir::open(dir) else {
        return;
    };
    let Some((tmp, mut file)) = dir.create_temp(name) else {
        return;
    };
    if file
        .write_all(&bytes)
        .and_then(|()| file.sync_all())
        .is_err()
    {
        return;
    }
    if dir.rename(&tmp, name) {
        prune_stale(&dir, name);
    }
}

/// Live temp files are seconds old and never qualify; foreign file names
/// are left untouched.
fn prune_stale(dir: &PrivateDir, keep: &OsStr) {
    for (name, mtime) in dir.entries() {
        if name == keep || !name.to_str().is_some_and(is_cache_entry_name) {
            continue;
        }
        let stale = SystemTime::now()
            .duration_since(mtime)
            .is_ok_and(|age| age > ARTIFACT_TTL);
        if stale {
            dir.remove(&name);
        }
    }
}

fn is_cache_entry_name(name: &str) -> bool {
    name.ends_with(".cwasm") || name.contains(".tmp")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview1::testing::HostDir;
    use wasmtime::ModuleVersionStrategy;

    fn engine_with(version: &str) -> WtEngine {
        let mut config = WtConfig::new();
        config
            .module_version(ModuleVersionStrategy::Custom(version.into()))
            .expect("a short version string is accepted");
        catch_traps(&mut config);
        WtEngine::new(&config).expect("engine")
    }

    fn entry_name(engine: &WtEngine) -> PathBuf {
        let path = artifact_path(engine, b"\0asm").expect("a cache root");
        PathBuf::from(path.file_name().expect("an entry name"))
    }

    #[test]
    fn the_ticker_ticks_only_while_a_store_is_counted_and_only_the_first_wakes_it() {
        let stores = TickedStores::new();
        let none = stores.is_empty();
        let first = stores.add_one();
        let second = stores.add_one();
        let both = stores.is_empty();
        stores.remove_one();
        let one = stores.is_empty();
        stores.remove_one();
        assert_eq!(
            [none, first, second, both, one, stores.is_empty()],
            [true, true, false, false, false, true],
            "the ticker must sleep with no Store counted, be woken by the first one alone, \
             and tick until the last one is gone"
        );
    }

    // A custom module version stands in for another wasmtime release:
    // wasmtime's compatibility hash covers its full version the same way.
    // @behavior RT-108
    #[test]
    fn an_artifact_from_another_engine_release_is_never_the_entry_read() {
        assert_ne!(
            entry_name(&engine_with("49.0.3")),
            entry_name(&engine_with("49.0.4")),
            "a Guest Binary cached by one engine release must not be the entry another release reads"
        );
    }

    // Two writers in one process take temp files in turn; each must get a
    // file of its own rather than reopen the other's.
    // @behavior RT-113
    #[test]
    fn two_writers_of_one_artifact_never_share_a_temp_file() {
        let host = HostDir::new("temp");
        let root = host.join("cache");
        PrivateDir::create(&root).expect("a scratch directory");
        let dir = PrivateDir::open(&root).expect("a private directory");
        let name = std::ffi::OsStr::new("entry.cwasm");
        let first = dir.create_temp(name).map(|(path, _)| path);
        let second = dir.create_temp(name).map(|(path, _)| path);
        let (first, second) = (
            first.expect("a temp file"),
            second.expect("a second temp file"),
        );
        assert_ne!(
            first, second,
            "two stores of one artifact in one process must each write a temp file of their own"
        );
    }

    /// Whether `binary`, compiled and cached in a private directory, is read
    /// back from that cache as the kind it is.
    fn read_back(binary: &[u8], name: &str) -> (bool, Option<bool>) {
        let root = HostDir::new(name);
        let artifact = root.join("kobako").join("entry.cwasm");
        let engine = load_engine().expect("an engine");
        let kind = Kind::of(binary);
        let compiled = Compiled::new(engine, binary, kind).expect("an empty binary compiles");
        store_artifact(&compiled, &artifact);
        let read = load_artifact(engine, &artifact, kind)
            .map(|compiled| matches!(compiled, Compiled::Component(_)));
        (artifact.exists(), read)
    }

    // The in-process cache is keyed by path, so a store and a load through
    // the disk tier alone stand for two processes.
    // @behavior RT-412
    #[test]
    fn an_artifact_one_build_stores_is_the_one_the_next_build_reads() {
        assert_eq!(
            [
                read_back(b"\0asm\x01\0\0\0", "reread-module"),
                read_back(b"\0asm\x0d\0\x01\0", "reread-component"),
            ],
            [(true, Some(false)), (true, Some(true))],
            "a Guest Binary one build compiled and cached in a private directory must be read \
             back from that cache by the next build, a core module as a module and a component \
             as a component"
        );
    }

    // @behavior RT-108
    #[test]
    fn engines_of_one_release_and_config_share_the_entry() {
        assert_eq!(
            entry_name(&engine_with("49.0.4")),
            entry_name(&engine_with("49.0.4")),
            "two engines of one release and Config must read the entry either of them cached"
        );
    }
}
