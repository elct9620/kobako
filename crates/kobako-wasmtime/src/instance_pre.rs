//! Per-path cache of pre-instantiated wasmtime artifacts.
//!
//! The host imports (`crate::component`) and their type-check against the
//! compiled Guest Binary are identical for every `Driver` on the same path.
//! Caching the resolved `Template` per path — together with the ABI version
//! check it guards (`crate::abi`) — takes both off the `Driver::from_file`
//! hot path.
//!
//! Concurrency: the same as `crate::cache` — the Mutex covers lookup and
//! insert only, and a concurrent miss builds an equivalent `Template`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use wasmtime::component::InstancePre;

use crate::cache::load_compiled;
use crate::exports::EntryPoint;
use crate::invocation::Invocation;
use crate::{abi, component, trap};
use kobako_runtime::error::SetupError;

/// A Guest Binary linked against the host imports, each invocation
/// instantiating its own instance from it.
#[derive(Clone)]
pub(crate) struct Template {
    pub(crate) pre: InstancePre<Invocation>,
    /// Whether the guest can ask for its Preamble at all. A link keeps only
    /// the imports the guest calls, so one without it never reads what the
    /// Host App set.
    pub(crate) reads_preamble: bool,
    /// Whether the guest is a command, entered by `wasi:cli/run`: it runs as
    /// a process and serves no other operation.
    pub(crate) is_command: bool,
}

static TEMPLATE_CACHE: OnceLock<Mutex<HashMap<PathBuf, Template>>> = OnceLock::new();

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

    let pre = component::linker()?
        .instantiate_pre(&load_compiled(path)?)
        .map_err(trap::to_setup_error)?;
    // Verify before the insert, so a rejected artifact is never
    // remembered as a usable template.
    let entry_point = abi::verify(&pre, setup_timeout)?;
    let template = Template {
        is_command: matches!(entry_point, EntryPoint::Run(_)),
        reads_preamble: abi::imports_preamble(pre.component())?,
        pre,
    };
    cache
        .lock()
        .expect("template cache mutex poisoned")
        .insert(path.to_path_buf(), template.clone());
    Ok(template)
}
