use std::sync::Arc;

use kobako_runtime::egress::{Builder, Egress, Entry};
use kobako_runtime::filesystem::Filesystem;
use kobako_runtime::grant::Grant;
use kobako_runtime::mount::{Access, Mount, MountRequest};
use kobako_runtime::policy::Policy;

use crate::catalog::Catalog;
use crate::dispatch::Resolutions;
use crate::error::{ArgumentKind, Error};
use crate::grants::shares_key;
use crate::receiver::Receiver;

/// What one invocation's override closure chose: the Services it rebound
/// and the Grants it replaced.
pub(super) struct Overrides {
    pub(super) resolutions: Resolutions,
    pub(super) grants: Vec<Grant>,
}

pub(super) fn collect_overrides<F>(catalog: &Catalog, overrides: F) -> Result<Overrides, Error>
where
    F: FnOnce(&mut Context<'_>) -> Result<(), Error>,
{
    let mut ctx = Context {
        catalog,
        overrides: Vec::new(),
        grants: Vec::new(),
    };
    overrides(&mut ctx)?;
    Ok(Overrides {
        resolutions: ctx.overrides,
        grants: ctx.grants,
    })
}

/// The per-invocation Context handed to an `eval_with`, `run_with`, or
/// `Command::overrides` closure — the Rust peer of the Ruby frontend's
/// `Kobako::Context`. Here it carries the overrides alone, of Services, Mounts,
/// and egress entries; the run's Handle table and observables ride into its
/// `Execution` instead. Each override takes priority over that path's
/// per-invocation provider result and its static base for that one invocation,
/// and is discarded when it ends. The borrow keeps it from outliving the
/// closure, which is what spends it.
pub struct Context<'a> {
    catalog: &'a Catalog,
    overrides: Resolutions,
    grants: Vec<Grant>,
}

impl Context<'_> {
    /// Use `filesystem` for the Mount at `at` during this invocation only,
    /// with its own `access`. Replacing a path nothing was mounted at returns
    /// `Error::Argument`, so an override never adds a Mount.
    pub fn mount(
        &mut self,
        at: &str,
        filesystem: Arc<Filesystem>,
        access: Access,
    ) -> Result<(), Error> {
        self.replace_mount(Mount::new(at, filesystem, access)?)
    }

    /// `mount`, with a `policy` judging each call `access` allows, as
    /// `Sandbox::mount_with_policy` takes it.
    pub fn mount_with_policy(
        &mut self,
        at: &str,
        filesystem: Arc<Filesystem>,
        access: Access,
        policy: Arc<dyn for<'a> Policy<MountRequest<'a>>>,
    ) -> Result<(), Error> {
        self.replace_mount(Mount::new(at, filesystem, access)?.with_policy(policy))
    }

    /// Use `entry` for the egress entry named `name` during this invocation
    /// only; it may reach more than the Sandbox's own. Replacing a name the
    /// Sandbox never gave returns `Error::Argument`, so an override never adds
    /// an entry.
    pub fn egress(&mut self, name: &str, entry: Arc<dyn Entry>) -> Result<(), Error> {
        let refusal = format!("cannot override undeclared egress entry {name:?}");
        self.replace(Grant::Egress(Egress::new(name, entry)?), refusal)
    }

    /// `egress`, with the entry `build` writes, as `Sandbox::egress_with`
    /// gives one.
    pub fn egress_with(
        &mut self,
        name: &str,
        build: impl FnOnce(&mut Builder),
    ) -> Result<(), Error> {
        let mut builder = Builder::default();
        build(&mut builder);
        self.egress(name, Arc::new(builder))
    }

    fn replace_mount(&mut self, mount: Mount) -> Result<(), Error> {
        let refusal = format!("cannot override unmounted path {:?}", mount.at());
        self.replace(Grant::Mount(mount), refusal)
    }

    /// Stand `grant` in for the Sandbox's Grant of its kind at its key, or
    /// refuse with `refusal` when the Sandbox holds none there.
    fn replace(&mut self, grant: Grant, refusal: String) -> Result<(), Error> {
        if !self.catalog.grants.holds(&grant) {
            return Err(Error::argument(ArgumentKind::Undeclared, refusal));
        }
        self.grants.retain(|replaced| !shares_key(replaced, &grant));
        self.grants.push(grant);
        Ok(())
    }

    /// Override the object bound at an already-declared `path` for this
    /// invocation. Overriding a path that was never declared returns
    /// `Error::Argument`, so an override can never grow the sealed key set;
    /// a second override of the same `path` wins over the first.
    pub fn bind(&mut self, path: &str, object: Arc<dyn Receiver>) -> Result<(), Error> {
        if self.catalog.lookup(path).is_none() {
            return Err(Error::argument(
                ArgumentKind::Undeclared,
                format!("cannot override undeclared path {path:?}"),
            ));
        }
        self.overrides.retain(|(other, _)| other != path);
        self.overrides.push((path.to_string(), object));
        Ok(())
    }
}
