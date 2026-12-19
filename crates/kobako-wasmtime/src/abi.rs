//! Reading the Guest Binary's declared ABI version, from its export names,
//! for the endpoint to accept or refuse, once the artifact has shown it
//! instantiates.
//!
//! An artifact reports one ABI version, so the answer belongs to the
//! Guest Binary and not to the sandbox asking for it. The check therefore
//! runs alongside the `Template` it guards (`crate::instance_pre`) and is
//! amortised with it, rather than once per `Driver::from_file`.

use std::time::{Duration, Instant};

use wasmtime::component::types::ComponentItem;
use wasmtime::component::Component;
use wasmtime::{AsContextMut, Engine, Store as WtStore};

use crate::cache::load_engine;
use crate::instance_pre::Template;
use crate::invocation::Invocation;
use crate::trap;
use crate::wasi::Wasi;
use kobako_runtime::endpoint;
use kobako_runtime::error::SetupError;
use kobako_runtime::sched;

/// An absent or unequal version is a deterministic artifact fault, so
/// every failure is a `SetupError`. `setup_timeout` bounds instantiating
/// the artifact, so a start function that never returns fails construction
/// instead of hanging it.
pub(crate) fn verify(
    template: &Template,
    setup_timeout: Option<Duration>,
) -> Result<(), SetupError> {
    let wasi = Wasi::for_probe().map_err(|t| SetupError::Dead(t.to_string()))?;
    // The memory budget stays off: it arms per invocation, and the probe is
    // none.
    let mut store = WtStore::try_new(load_engine()?, Invocation::new(wasi))
        .map_err(|err| SetupError::Dead(format!("failed to create the probe's store: {err}")))?;
    trap::arm_ticks(&mut store);
    let deadline = setup_timeout.map(|limit| Instant::now() + limit);
    sched::run_task(deadline, None, None, || match template {
        Template::Module(pre) => pre.instantiate(store.as_context_mut()).map(drop),
        Template::Component(pre) => pre.instantiate(store.as_context_mut()).map(drop),
    })
    .0
    .map_err(|e| match trap::signal_of(&e) {
        Some(signal) => SetupError::from_signal(signal, setup_timeout),
        None => trap::to_setup_error(e),
    })?;
    let names = export_names(template, load_engine()?);
    endpoint::verify_abi_version(names.iter().map(String::as_str))
}

/// The names a Guest Binary exports.
fn export_names(template: &Template, engine: &Engine) -> Vec<String> {
    match template {
        Template::Module(pre) => pre
            .module()
            .exports()
            .map(|export| export.name().to_string())
            .collect(),
        Template::Component(pre) => component_export_names(pre.component(), engine),
    }
}

/// The names a component exports. A function inside an exported instance
/// is named as the Canonical ABI's legacy core naming spells it, the
/// instance, `#`, then the function, so a downcall reads the same from
/// either kind.
pub(crate) fn component_export_names(component: &Component, engine: &Engine) -> Vec<String> {
    component
        .component_type()
        .exports(engine)
        .flat_map(|(name, export)| match export.ty {
            ComponentItem::ComponentInstance(instance) => instance
                .exports(engine)
                .map(|(function, _)| format!("{name}#{function}"))
                .collect(),
            _ => vec![name.to_string()],
        })
        .collect()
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
        let built = Driver::from_file(Path::new(FIXTURE), config);
        assert!(
            matches!(&built, Err(SetupError::Dead(message)) if message.contains("within 300ms")),
            "a Guest Binary whose start never returns must fail the Driver's construction once \
             the setup deadline passes, saying so"
        );
    }
}
