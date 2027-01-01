//! The Extension install unit: a guest idiom paired with an optional host
//! backend, composed onto a Sandbox through the existing preload and bind
//! steps.
//!
//! The SDK twin of the Ruby gem's `Kobako::Extension`. `Sandbox::install`
//! registers an Extension's `source` as a preloaded snippet and, when it
//! carries a `Backend`, binds the backend path as a Service — a fixed object
//! for a `Static` lifetime, an object resolved fresh each invocation for a
//! `PerInvocation` one, or the `Unresolved` sentinel for a `Fillable` one that
//! a per-invocation `ctx.bind` override supplies. Behavior parity with the
//! Ruby frontend is pinned by the differential harness.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::catalog::Catalog;
use crate::dispatch::Resolutions;
use crate::error::{ArgumentKind, Error};
use crate::handles::Handles;
use crate::receiver::{Fault, FaultKind, OkMessage, Receiver};
use crate::yielder::Yielder;

/// A backend factory invoked once per invocation. The same `Arc` shared by
/// several Extensions is resolved once per invocation to one object.
///
/// Public because `Lifetime::PerInvocation` carries it: a third party can
/// build one by inference, but without the name they cannot declare a
/// helper that takes or returns one.
pub type ProviderFn = Arc<dyn Fn() -> Arc<dyn Receiver> + Send + Sync>;

/// A guest idiom paired with an optional host backend — the contract
/// `Sandbox::install` consumes. Implement it on your own type; the four
/// methods mirror the Ruby `Kobako::Extension` readers. `Send + Sync`
/// because an installed Extension lives in the shared `Sandbox` an
/// `Arc<Sandbox>` drives across threads.
pub trait Extension: Send + Sync {
    /// Identity: the preloaded snippet's canonical name and the
    /// `depends_on` match key, a Ruby constant token. Independent of any
    /// bound path.
    fn name(&self) -> &str;

    /// The mruby idiom, preloaded as a snippet.
    fn source(&self) -> &str;

    /// Names of Extensions that must also be installed; asserted for
    /// presence at the first invocation. Empty by default.
    fn depends_on(&self) -> &[&str] {
        &[]
    }

    /// The host attachment — a path plus a lifetime — or `None` for a
    /// pure-guest Extension.
    fn backend(&self) -> Option<Backend> {
        None
    }
}

/// The host attachment of an Extension: the constant `path` the backend
/// binds at, paired with the `lifetime` its object lives for.
pub struct Backend {
    pub path: String,
    pub lifetime: Lifetime,
}

/// How long a backend's bound object lives, as .NET's `ServiceLifetime`
/// names a service's: the explicit spelling of the three-kind choice the
/// Ruby `Extension::Backend` makes by keyword.
pub enum Lifetime {
    /// One object for the Sandbox's life.
    Static(Arc<dyn Receiver>),
    /// An object resolved fresh at the start of every invocation. Provider
    /// identity is resource identity — one `Arc` shared by several
    /// Extensions resolves once per invocation to a single shared object.
    PerInvocation(ProviderFn),
    /// No object of its own: the path stays on the `Unresolved` sentinel and
    /// fails closed until a per-invocation `ctx.bind` override supplies one —
    /// the Ruby `Extension::Backend` declared with neither `object:` nor
    /// `provider:`.
    Fillable,
}

/// The sentinel backing an unresolved Service path: the install-time
/// placeholder for a `PerInvocation` backend (whose resolution runs ahead of
/// it every invocation) and the object a fillable path stays bound to until
/// the host supplies one. It keeps the path among the bound paths so the guest
/// sees the constant; a dispatch that reaches it — an unfilled fillable —
/// fails closed as an undefined target, surfacing as a guest `ServiceError`.
struct Unresolved;

impl Receiver for Unresolved {
    /// Refuses before reading the payload: an unfilled fillable has no
    /// schema of its own, and the refusal is the same whatever arrived.
    fn call(
        &self,
        _method: &str,
        _payload: &[u8],
        _block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<OkMessage, Fault> {
        Err(Fault::new(
            FaultKind::Undefined,
            "service is declared but unresolved this invocation",
        ))
    }
}

/// The `Unresolved` sentinel, bound at a fillable path so it enters the
/// Preamble and fails closed until an override fills it.
pub(crate) fn unresolved() -> Arc<dyn Receiver> {
    Arc::new(Unresolved)
}

fn object_of(lifetime: &Lifetime) -> Arc<dyn Receiver> {
    match lifetime {
        Lifetime::Static(object) => object.clone(),
        Lifetime::PerInvocation(_) | Lifetime::Fillable => unresolved(),
    }
}

/// Per-Sandbox registry of installed Extensions: it composes each onto the
/// Catalog at install (source preloaded, backend path bound), asserts
/// declared dependencies at the seal, and resolves each `PerInvocation`
/// backend afresh for every invocation.
#[derive(Default)]
pub(crate) struct Extensions {
    entries: Vec<Arc<dyn Extension>>,
    asserted: AtomicBool,
}

impl Extensions {
    pub(crate) fn install(
        &mut self,
        catalog: &mut Catalog,
        extension: Arc<dyn Extension>,
    ) -> Result<(), Error> {
        // Either may refuse, so the snippet joins only once the backend is
        // bound, and a refused Extension leaves nothing behind.
        let snippet = catalog
            .snippets
            .source(extension.name(), extension.source())?;
        if let Some(backend) = extension.backend() {
            catalog.bind(&backend.path, object_of(&backend.lifetime))?;
        }
        catalog.snippets.add(snippet);
        self.entries.push(extension);
        Ok(())
    }

    /// Presence-only, so dependency cycles are permitted. Concurrent first
    /// invocations may each run it, but it is pure over the sealed entries
    /// so they agree. The asserted flag flips only on success, so a seal
    /// that failed re-checks on the next attempt rather than silently
    /// passing a broken Sandbox.
    pub(crate) fn assert_dependencies(&self) -> Result<(), Error> {
        if self.asserted.load(Ordering::Relaxed) {
            return Ok(());
        }
        let names: Vec<&str> = self.entries.iter().map(|entry| entry.name()).collect();
        for extension in &self.entries {
            for dependency in extension.depends_on() {
                if !names.contains(dependency) {
                    return Err(Error::argument(
                        ArgumentKind::Dependency,
                        format!(
                            "extension {:?} depends on {:?}, which was not installed",
                            extension.name(),
                            dependency
                        ),
                    ));
                }
            }
        }
        self.asserted.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// One object per provider identity, so provider identity is resource
    /// identity.
    pub(crate) fn resolve(&self) -> Resolutions {
        let mut by_provider: Vec<(ProviderFn, Arc<dyn Receiver>)> = Vec::new();
        let mut resolutions = Vec::new();
        for extension in &self.entries {
            let Some(backend) = extension.backend() else {
                continue;
            };
            let Lifetime::PerInvocation(provider) = backend.lifetime else {
                continue;
            };
            let object = match by_provider
                .iter()
                .find(|(other, _)| Arc::ptr_eq(other, &provider))
            {
                Some((_, object)) => object.clone(),
                None => {
                    let object = provider();
                    by_provider.push((provider.clone(), object.clone()));
                    object
                }
            };
            resolutions.push((backend.path, object));
        }
        resolutions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receiver::AnswersNothing;

    struct DeclaresDependencies {
        name: &'static str,
        depends_on: &'static [&'static str],
    }

    impl Extension for DeclaresDependencies {
        fn name(&self) -> &str {
            self.name
        }

        fn source(&self) -> &str {
            "1"
        }

        fn depends_on(&self) -> &[&str] {
            self.depends_on
        }
    }

    fn ext(name: &'static str, depends_on: &'static [&'static str]) -> Arc<dyn Extension> {
        Arc::new(DeclaresDependencies { name, depends_on })
    }

    // Install each into a scratch Catalog, the way a Sandbox does.
    fn install_all(extensions: impl IntoIterator<Item = Arc<dyn Extension>>) -> Extensions {
        let mut catalog = Catalog::default();
        let mut registry = Extensions::default();
        for extension in extensions {
            registry
                .install(&mut catalog, extension)
                .expect("a well-formed Extension installs");
        }
        registry
    }

    // @behavior EX-051
    #[test]
    fn a_refused_install_leaves_nothing_behind() {
        struct BacksStorage;

        impl Extension for BacksStorage {
            fn name(&self) -> &str {
                "File"
            }

            fn source(&self) -> &str {
                "1"
            }

            fn backend(&self) -> Option<Backend> {
                Some(Backend {
                    path: "Storage".to_string(),
                    lifetime: Lifetime::Static(Arc::new(AnswersNothing)),
                })
            }
        }

        let mut path_taken = Catalog::default();
        path_taken
            .bind("Storage", Arc::new(AnswersNothing))
            .expect("the path is free");
        let mut name_taken = Catalog::default();
        name_taken
            .snippets
            .register_source("File", "1")
            .expect("the name is free");
        let refused = [&mut path_taken, &mut name_taken].map(|catalog| {
            Extensions::default()
                .install(catalog, Arc::new(BacksStorage))
                .is_err()
        });
        assert_eq!(
            (
                refused,
                path_taken.snippets.table().entries.len(),
                name_taken.lookup("Storage").is_some()
            ),
            ([true, true], 0, false),
            "an Extension refused at install for a path already bound must leave no snippet, and \
             one refused for a name already taken no Service"
        );
    }

    // @behavior EX-023
    #[test]
    fn assert_dependencies_accepts_a_satisfied_set() {
        let extensions = install_all([ext("Errno", &[]), ext("File", &["Errno"])]);
        assert!(extensions.assert_dependencies().is_ok());
    }

    // @behavior EX-031
    #[test]
    fn assert_dependencies_re_asserts_after_a_failed_seal() {
        let extensions = install_all([ext("File", &["Errno"])]);
        assert!(extensions.assert_dependencies().is_err());
        assert!(
            extensions.assert_dependencies().is_err(),
            "a failed seal re-checks on retry; the asserted flag flips only on a successful seal"
        );
    }

    // @behavior EX-025
    #[test]
    fn assert_dependencies_permits_cycles() {
        let extensions = install_all([ext("A", &["B"]), ext("B", &["A"])]);
        assert!(extensions.assert_dependencies().is_ok());
    }

    // A shared provider resolves once per invocation to one object; the
    // resolution carries every path that provider backs.
    // @behavior EX-017
    #[test]
    fn resolve_shares_one_object_across_paths_of_a_shared_provider() {
        let shared: ProviderFn = Arc::new(|| Arc::new(AnswersNothing) as Arc<dyn Receiver>);
        let resolutions = resolve_specs(&[("File", shared.clone()), ("Dir", shared.clone())]);
        assert_eq!(resolutions.len(), 2);
        assert!(
            Arc::ptr_eq(&resolutions[0].1, &resolutions[1].1),
            "a shared provider backs every path with the same object"
        );
    }

    // @behavior EX-018
    #[test]
    fn resolve_gives_distinct_providers_distinct_objects() {
        let a: ProviderFn = Arc::new(|| Arc::new(AnswersNothing) as Arc<dyn Receiver>);
        let b: ProviderFn = Arc::new(|| Arc::new(AnswersNothing) as Arc<dyn Receiver>);
        let resolutions = resolve_specs(&[("File", a), ("Dir", b)]);
        assert!(
            !Arc::ptr_eq(&resolutions[0].1, &resolutions[1].1),
            "distinct providers resolve to distinct objects"
        );
    }

    // Drive Extensions::resolve with per-invocation backends built from the
    // given (path, provider) pairs.
    fn resolve_specs(specs: &[(&'static str, ProviderFn)]) -> Resolutions {
        struct ProvidesPerInvocation {
            path: &'static str,
            provider: ProviderFn,
        }
        impl Extension for ProvidesPerInvocation {
            fn name(&self) -> &str {
                self.path
            }
            fn source(&self) -> &str {
                "1"
            }
            fn backend(&self) -> Option<Backend> {
                Some(Backend {
                    path: self.path.to_string(),
                    lifetime: Lifetime::PerInvocation(self.provider.clone()),
                })
            }
        }
        install_all(specs.iter().map(|(path, provider)| {
            Arc::new(ProvidesPerInvocation {
                path,
                provider: provider.clone(),
            }) as Arc<dyn Extension>
        }))
        .resolve()
    }
}
