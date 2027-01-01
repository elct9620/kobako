//! Whether the Guest Binary speaks the host's ABI, judged as the host will
//! call it: its imports link against the host's `kobako:abi` interface, and
//! an instance of it answers the downcall the invocation calls. Both follow
//! WIT's semver, so a Guest Binary of another ABI version is one the host
//! cannot call. A command states no ABI version: the host calls the
//! `wasi:cli/run` it exports instead.
//!
//! The answer belongs to the Guest Binary and not to the sandbox asking for
//! it, so the check runs alongside the `Template` it guards
//! (`crate::instance_pre`) and is amortised with it, rather than once per
//! `Driver::from_file`.

use std::time::{Duration, Instant};

use wasmparser::{CanonicalFunction, CanonicalOption, Parser, Payload};
use wasmtime::component::types::ComponentItem;
use wasmtime::component::{Component, InstancePre};
use wasmtime::{AsContextMut, Store as WtStore};

use crate::cache::load_engine;
use crate::exports::{EntryPoint, RUN_INTERFACE};
use crate::invocation::Invocation;
use crate::trap;
use crate::wasi::Wasi;
use kobako_runtime::error::SetupError;
use kobako_runtime::sched;
use kobako_transport::abi::{ABI_VERSION, DOWNCALL, GUEST_INTERFACE, HOST_INTERFACE, PREAMBLE};

/// How the host enters the Guest Binary linked in `pre`. One it cannot call
/// is a deterministic artifact fault, so every failure is a `SetupError`.
/// `setup_timeout` bounds instantiating the artifact, so a start function that
/// never returns fails construction instead of hanging it. The handle answered
/// belongs to the probe's own Store, so only its kind outlives this call.
pub(crate) fn verify(
    pre: &InstancePre<Invocation>,
    setup_timeout: Option<Duration>,
) -> Result<EntryPoint, SetupError> {
    let wasi = Wasi::for_probe().map_err(|t| SetupError::Dead(t.to_string()))?;
    // The memory budget stays off: it arms per invocation, and the probe is
    // none.
    let mut store = WtStore::try_new(load_engine()?, Invocation::new(wasi))
        .map_err(|err| SetupError::Dead(format!("failed to create the probe's store: {err}")))?;
    trap::arm_ticks(&mut store);
    let deadline = setup_timeout.map(|limit| Instant::now() + limit);
    let instance = sched::run_task(deadline, None, None, || {
        pre.instantiate(store.as_context_mut())
    })
    .0
    .map_err(|e| match trap::signal_of(&e) {
        Some(signal) => SetupError::from_signal(signal, setup_timeout),
        None => trap::to_setup_error(e),
    })?;
    let states_abi = exports_guest_interface(pre.component())?;
    EntryPoint::resolve(&instance, store.as_context_mut())
        // One stating an ABI version is held to it, whatever else it exports.
        .filter(|entry_point| matches!(entry_point, EntryPoint::Downcall(_)) || !states_abi)
        .ok_or_else(|| {
            SetupError::Dead(format!(
                "the Guest Binary exports no {GUEST_INTERFACE} {DOWNCALL} the host can call, nor \
                 is it a command exporting {RUN_INTERFACE} alone; rebuild it against ABI version \
                 {ABI_VERSION}"
            ))
        })
}

/// Refuse the Guest Binary in `binary`, a component exporting the ABI's guest
/// interface, when it lifts a function with a post-return: wasmtime runs that
/// before the host can copy the answer it frees. Only the component's own
/// lifts are seen: one inside a component it is composed of may answer that
/// component alone, which copies the answer out first.
pub(crate) fn ensure_no_post_return(binary: &[u8]) -> Result<(), SetupError> {
    let guest = interface_name(GUEST_INTERFACE);
    let mut depth = 0;
    let mut states_abi = false;
    let mut has_post_return = false;
    // A malformed component is compiling's to refuse.
    for payload in Parser::new(0).parse_all(binary).map_while(Result::ok) {
        match payload {
            Payload::Version { .. } => depth += 1,
            Payload::End(_) => depth -= 1,
            Payload::ComponentExportSection(exports) if depth == 1 => {
                states_abi |= exports
                    .into_iter()
                    .flatten()
                    .any(|export| interface_name(export.name.name) == guest);
            }
            Payload::ComponentCanonicalSection(functions) if depth == 1 => {
                has_post_return |= functions.into_iter().flatten().any(|function| {
                    matches!(&function, CanonicalFunction::Lift { options, .. }
                        if options.iter().any(|option| matches!(option, CanonicalOption::PostReturn(_))))
                });
            }
            _ => {}
        }
    }
    if states_abi && has_post_return {
        return Err(SetupError::Dead(format!(
            "the Guest Binary frees what its {GUEST_INTERFACE} exports answer, through a \
             post-return (cabi_post_*) function, before the host reads it; rebuild it without one"
        )));
    }
    Ok(())
}

/// Whether `component` exports the ABI's guest interface, at any version.
fn exports_guest_interface(component: &Component) -> Result<bool, SetupError> {
    let guest = interface_name(GUEST_INTERFACE);
    Ok(component
        .component_type()
        .exports(load_engine()?)
        .any(|(name, _)| interface_name(name) == guest))
}

/// Whether `component` imports the ABI's `preamble`. It has linked, so
/// whichever version of the host interface it names is one the host answers.
pub(crate) fn imports_preamble(component: &Component) -> Result<bool, SetupError> {
    let engine = load_engine()?;
    let host = interface_name(HOST_INTERFACE);
    Ok(component
        .component_type()
        .imports(engine)
        .filter(|(name, _)| interface_name(name) == host)
        .any(|(_, import)| match import.ty {
            ComponentItem::ComponentInstance(instance) => {
                instance.get_export(engine, PREAMBLE).is_some()
            }
            _ => false,
        }))
}

/// `interface` without the version it names.
pub(crate) fn interface_name(interface: &str) -> &str {
    interface
        .split_once('@')
        .map_or(interface, |(name, _)| name)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use kobako_runtime::error::SetupError;
    use kobako_runtime::profile::Profile;

    use crate::{Config, Driver};

    // @behavior RT-112
    #[test]
    fn a_guest_binary_that_never_finishes_instantiating_fails_construction() {
        const FIXTURE: &str = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../test/fixtures/minimal_spinning_start.wat"
        );
        let mut config = Config::for_profile(Profile::Hermetic);
        config.limits.setup_timeout = Some(Duration::from_millis(300));
        let result = Driver::from_file(Path::new(FIXTURE), config);
        assert!(
            matches!(&result,Err(SetupError::Dead(message)) if message.contains("within 300ms")),
            "a Guest Binary whose start never returns must fail the Driver's construction once \
             the setup deadline passes, saying so; got {:?}",
            result.as_ref().err()
        );
    }
}
