//! Per-path cache of pre-instantiated wasmtime artifacts.
//!
//! The host imports (`crate::imports` for a core module, `crate::component`
//! for a component) and their type-check against the compiled Guest Binary
//! are identical for every `Driver` on the same path. Caching the resolved
//! `Template` per path — together with the ABI version check it guards
//! (`crate::abi`) — takes both off the `Driver::from_file` hot path.
//!
//! Concurrency: the same as `crate::cache` — the Mutex covers lookup and
//! insert only, and a concurrent miss builds an equivalent `Template`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use wasmtime::component::InstancePre as ComponentInstancePre;
use wasmtime::{InstancePre, ResourcesRequired};

use crate::cache::{load_compiled, Compiled};
use crate::invocation::Invocation;
use crate::{abi, component, imports, trap};
use kobako_runtime::error::SetupError;

static TEMPLATE_CACHE: OnceLock<Mutex<HashMap<PathBuf, Template>>> = OnceLock::new();

/// A Guest Binary linked against the host imports, each invocation
/// instantiating its own instance from it, as the kind of Wasm it is.
#[derive(Clone)]
pub(crate) enum Template {
    Module(InstancePre<Invocation>),
    Component(ComponentInstancePre<Invocation>),
}

impl Template {
    /// What the memories and tables the Guest Binary defines take as it
    /// starts. wasmtime reports none for a component importing a core module
    /// or instance, which a Guest Binary does not; its memories are then
    /// charged as they are made.
    pub(crate) fn resources_required(&self) -> Option<ResourcesRequired> {
        match self {
            Self::Module(pre) => Some(pre.module().resources_required()),
            Self::Component(pre) => pre.component().resources_required(),
        }
    }
}

/// The probe runs only on the first load of a path, so only that load's
/// `setup_timeout` bounds it; a path already verified is not set up again.
pub(crate) fn load_template(
    path: &Path,
    setup_timeout: Option<Duration>,
) -> Result<Template, SetupError> {
    let cache = TEMPLATE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    if let Some(template) = cache
        .lock()
        .expect("template cache mutex poisoned")
        .get(path)
        .cloned()
    {
        return Ok(template);
    }

    let template = match load_compiled(path)? {
        Compiled::Module(module) => imports::linker()?
            .instantiate_pre(&module)
            .map(Template::Module),
        Compiled::Component(component) => component::linker()?
            .instantiate_pre(&component)
            .map(Template::Component),
    }
    .map_err(trap::to_setup_error)?;
    // Verify before the insert, so a rejected artifact is never
    // remembered as a usable template.
    abi::verify(&template, setup_timeout)?;
    cache
        .lock()
        .expect("template cache mutex poisoned")
        .insert(path.to_path_buf(), template.clone());
    Ok(template)
}
