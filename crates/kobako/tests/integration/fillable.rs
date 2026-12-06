//! Integration coverage for a fillable Service path: declared
//! with `bind_fillable`, or as an Extension backend with `Lifetime::Fillable`,
//! and left unfilled, it enters the Preamble so the guest sees the constant, but a
//! dispatch to it fails closed as a Service failure — the same fail-closed
//! path as an idiom with no backend. A `ctx.bind` override fills it for one
//! invocation.
//!
//! The Services here are written against the bundled schema's overlay,
//! which is what makes each case readable, so the file stands with that
//! overlay. The byte-level path they share is walked in `byte_surface.rs`.
#![cfg(all(feature = "msgpack", feature = "wasmtime"))]

use std::sync::Arc;

use crate::common::real_sandbox;
use kobako::msgpack::{Value, ValueReceiver};
use kobako::{Backend, Error, Extension, Fault, Handles, Lifetime, Yielder};

/// A host store the guest reaches through the filled backend; `get` returns
/// its fixed value so a test can witness the fill.
struct AnswersFixed(&'static str);

impl ValueReceiver for AnswersFixed {
    fn call(
        &self,
        _method: &str,
        _args: &[Value],
        _kwargs: &[(String, Value)],
        _block: Option<&mut Yielder<'_>>,
        _handles: &Handles<'_>,
    ) -> Result<Value, Fault> {
        Ok(Value::Str(self.0.to_string()))
    }
}

/// An Extension whose backend is fillable — the guest idiom forwards every
/// call to the `Store` path, which stays unresolved until a `ctx.bind`
/// override supplies the object.
struct LeavesStoreFillable;

impl Extension for LeavesStoreFillable {
    fn name(&self) -> &str {
        "Store"
    }

    fn source(&self) -> &str {
        "class Store; extend Kobako::Proxy; end"
    }

    fn backend(&self) -> Option<Backend> {
        Some(Backend {
            path: "Store".to_string(),
            lifetime: Lifetime::Fillable,
        })
    }
}

// @behavior SV-017
#[test]
fn an_unfilled_fillable_dispatch_fails_closed_as_a_service_error() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .bind_fillable("Store")
        .expect("declare a fillable path");

    // The guest ran (so `eval` is `Ok`); the fillable failure is the run's
    // guest-level outcome, not a could-not-start.
    let err = sandbox
        .eval("Store.get(1)")
        .expect("the guest ran")
        .value()
        .expect_err("a dispatch to an unfilled fillable must fail closed");

    assert!(
        matches!(err, Error::Service(_)),
        "an unfilled fillable's dispatch must surface as a Service failure, got {err:?}"
    );
}

// @behavior SV-019
#[test]
fn a_fillable_is_distinct_from_an_undeclared_constant() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .bind_fillable("Store")
        .expect("declare a fillable path");

    // A never-declared constant raises a guest NameError → Sandbox failure,
    // observably distinct from the declared-but-unfilled fillable above. The
    // guest ran, so the failure rides the returned Execution's outcome.
    let err = sandbox
        .eval("Undeclared.get(1)")
        .expect("the guest ran")
        .value()
        .expect_err("a reference to a never-declared constant must fail");

    assert!(
        matches!(err, Error::Sandbox(_)),
        "a never-declared constant is a guest-side Sandbox failure, distinct from a \
         fillable's Service failure, got {err:?}"
    );
}

// @behavior EX-037
#[test]
fn an_extension_fillable_backend_left_unfilled_fails_closed() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .install(Arc::new(LeavesStoreFillable))
        .expect("install the fillable-backed Extension");

    let err = sandbox
        .eval("Store.get(1)")
        .expect("the guest ran")
        .value()
        .expect_err("a dispatch to an unfilled Extension fillable backend must fail closed");

    assert!(
        matches!(err, Error::Service(_)),
        "an unfilled Lifetime::Fillable backend's dispatch must surface as a Service failure, \
         got {err:?}"
    );
}

// @behavior SV-022
#[test]
fn a_ctx_bind_override_fills_an_extension_fillable_backend() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .install(Arc::new(LeavesStoreFillable))
        .expect("install the fillable-backed Extension");

    let value = sandbox
        .eval_with("Store.get(1)", |ctx| {
            ctx.bind("Store", AnswersFixed("filled").into_receiver())
        })
        .expect("the guest ran")
        .value()
        .expect("a filled Extension backend dispatches to the override object");

    assert_eq!(
        value,
        Value::Str("filled".into()),
        "a ctx.bind override must fill a Lifetime::Fillable backend so the guest reaches the \
         supplied object"
    );
}
