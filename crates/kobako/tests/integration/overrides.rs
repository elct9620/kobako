//! Integration coverage for the per-invocation override closure:
//! `eval_with` / `run_with` fill a fillable or shadow a declared binding for
//! one invocation, and refuse an undeclared override before the guest runs.
//!
//! The Services here are written against the bundled schema's overlay,
//! which is what makes each case readable, so the file stands with that
//! overlay. The byte-level path they share is walked in `byte_surface.rs`.
#![cfg(all(feature = "msgpack", feature = "wasmtime"))]

use crate::common::real_sandbox;
use kobako::msgpack::{Value, ValueReceiver};
use kobako::{ArgumentKind, Error, Fault, Handles, RunPayload, Yielder};

/// A host store the guest reaches as the bound constant; `get` returns its
/// fixed value so a test can witness which object backed the path.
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

// @behavior SV-022
#[test]
fn eval_with_fills_a_fillable_for_the_invocation() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .bind_fillable("Store")
        .expect("declare a fillable path");

    let value = sandbox
        .eval_with("Store.get(1)", |ctx| {
            ctx.bind("Store", AnswersFixed("filled").into_receiver())
        })
        .expect("a filled fillable must dispatch to the override object")
        .value()
        .expect("the override object returns its value");

    assert_eq!(
        value,
        Value::Str("filled".into()),
        "eval_with must fill the fillable so the guest reaches the override object"
    );
}

// @behavior SV-026 SV-027
#[test]
fn eval_with_shadows_a_static_binding_for_one_invocation_only() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .bind("Store", AnswersFixed("base").into_receiver())
        .expect("bind a static Service");

    let overridden = sandbox
        .eval_with("Store.get(1)", |ctx| {
            ctx.bind("Store", AnswersFixed("override").into_receiver())
        })
        .expect("an override shadows the static binding")
        .value()
        .expect("the override object returns its value");
    let plain = sandbox
        .eval("Store.get(1)")
        .expect("the base binding resolves without an override")
        .value()
        .expect("the base object returns its value");

    assert_eq!(
        overridden,
        Value::Str("override".into()),
        "an override must shadow the static binding for this invocation"
    );
    assert_eq!(
        plain,
        Value::Str("base".into()),
        "the override lasts only its own invocation; the next eval sees the base binding"
    );
}

// @behavior SV-032
#[test]
fn a_second_override_of_a_path_wins_over_the_first() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .bind_fillable("Store")
        .expect("declare a fillable path");

    let value = sandbox
        .eval_with("Store.get(1)", |ctx| {
            ctx.bind("Store", AnswersFixed("first").into_receiver())?;
            ctx.bind("Store", AnswersFixed("second").into_receiver())
        })
        .expect("a repeated override resolves to a live object")
        .value()
        .expect("the winning override object returns its value");

    assert_eq!(
        value,
        Value::Str("second".into()),
        "a later ctx.bind on the same path must shadow the earlier one, matching the Ruby \
         frontend's last-wins override semantics"
    );
}

// @behavior SV-023 SV-041
#[test]
fn eval_with_rejects_an_undeclared_override_before_the_guest_runs() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .bind_fillable("Store")
        .expect("declare a fillable path");

    let err = sandbox
        .eval_with("1", |ctx| {
            ctx.bind("Undeclared", AnswersFixed("x").into_receiver())
        })
        .expect_err("overriding an undeclared path must fail before the guest runs");

    assert!(
        matches!(
            err,
            Error::Argument {
                kind: ArgumentKind::Undeclared,
                ..
            }
        ),
        "an undeclared override must surface as Error::Argument, keeping the key set fixed, got {err:?}"
    );
}

// @behavior SV-025
#[test]
fn run_with_fills_a_fillable_for_the_invocation() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .preload("Worker", "Worker = ->(*_a, **_k) { Store.get(1) }")
        .expect("preload the entrypoint");
    sandbox
        .bind_fillable("Store")
        .expect("declare a fillable path");

    let value = sandbox
        .run_with("Worker", RunPayload::from_values(vec![], vec![]), |ctx| {
            ctx.bind("Store", AnswersFixed("filled").into_receiver())
        })
        .expect("a filled fillable must dispatch to the override object")
        .value()
        .expect("the override object returns its value");

    assert_eq!(
        value,
        Value::Str("filled".into()),
        "run_with must fill the fillable so the run entrypoint reaches the override object"
    );
}

// @behavior SV-025 SV-026
#[test]
fn run_with_shadows_a_static_binding_for_one_invocation_only() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .preload("Worker", "Worker = ->(*_a, **_k) { Store.get(1) }")
        .expect("preload the entrypoint");
    sandbox
        .bind("Store", AnswersFixed("base").into_receiver())
        .expect("bind a static Service");

    let overridden = sandbox
        .run_with("Worker", RunPayload::from_values(vec![], vec![]), |ctx| {
            ctx.bind("Store", AnswersFixed("override").into_receiver())
        })
        .expect("an override shadows the static binding")
        .value()
        .expect("the override object returns its value");
    let plain = sandbox
        .run("Worker", RunPayload::from_values(vec![], vec![]))
        .expect("the base binding resolves without an override")
        .value()
        .expect("the base object returns its value");

    assert_eq!(
        overridden,
        Value::Str("override".into()),
        "run_with must shadow the static binding for this invocation"
    );
    assert_eq!(
        plain,
        Value::Str("base".into()),
        "the override lasts only its own invocation; the next run sees the base binding"
    );
}

// @behavior SV-023 SV-041
#[test]
fn run_with_rejects_an_undeclared_override_before_the_guest_runs() {
    let Some(mut sandbox) = real_sandbox() else {
        return;
    };
    sandbox
        .preload("Worker", "Worker = ->(*_a, **_k) { 1 }")
        .expect("preload the entrypoint");
    sandbox
        .bind_fillable("Store")
        .expect("declare a fillable path");

    let err = sandbox
        .run_with("Worker", RunPayload::from_values(vec![], vec![]), |ctx| {
            ctx.bind("Undeclared", AnswersFixed("x").into_receiver())
        })
        .expect_err("overriding an undeclared path must fail before the guest runs");

    assert!(
        matches!(
            err,
            Error::Argument {
                kind: ArgumentKind::Undeclared,
                ..
            }
        ),
        "an undeclared override must surface as Error::Argument on the run path too, got {err:?}"
    );
}
