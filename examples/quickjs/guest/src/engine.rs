//! One invocation's JavaScript context: booting it from the Preamble,
//! running the entry, and answering with an Outcome.
//!
//! The host gives every invocation a fresh instance and discards it once
//! the Outcome is read, so the context is never torn down here: whatever
//! a script leaves behind goes with the instance.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use kobako_codec::msgpack::{Arguments, Decode, Encoder};
use kobako_core::{sandbox_panic, Outcome, Preamble, Run};
use kobako_transport::envelope::{
    ErrorRecord, Origin, Panic, Snippet, BOOT_ERROR, BYTECODE_ERROR, NO_SERVICE_ERROR,
    SANDBOX_ERROR, SERVICE_ARGUMENT_ERROR, SERVICE_ERROR, UNDEFINED_ENTRYPOINT_ERROR,
    UNSUPPORTED_FLAG_ERROR,
};
use rquickjs::context::EvalOptions;
use rquickjs::convert::Coerced;
use rquickjs::function::Args;
use rquickjs::promise::PromiseState;
use rquickjs::{
    qjs, Context, Ctx, Error, Function, Object, Persistent, Runtime, Symbol, Value as JsValue,
};

use crate::convert::Bridge;

thread_local! {
    /// The context of the invocation in progress, for the yield downcall,
    /// which re-enters while that invocation is still on the stack.
    static CURRENT: Cell<Option<NonNull<qjs::JSContext>>> = const { Cell::new(None) };
    /// The prelude's Handle key and Handle factory.
    static BRIDGE: RefCell<Option<(Persistent<Symbol<'static>>, Persistent<Function<'static>>)>> =
        const { RefCell::new(None) };
}

/// The classes a Service call throws. An uncaught one is the Service's
/// failure rather than the script's.
const SERVICE_ERRORS: [&str; 3] = [SERVICE_ERROR, NO_SERVICE_ERROR, SERVICE_ARGUMENT_ERROR];

/// The `eval` operation: the user source is the script.
pub(crate) fn eval(preamble: Preamble, source: Vec<u8>) -> Outcome {
    invoke(&preamble, move |ctx| {
        let value = ctx.eval_with_options::<JsValue, _>(source, script_options("(eval)"));
        value.map_err(|err| panic(ctx, err))
    })
}

/// The `run` operation: call the global the Run names with its arguments.
/// An object answering `call` is called through it, as the mruby guest
/// calls an entrypoint constant.
pub(crate) fn run(preamble: Preamble, run: Run) -> Outcome {
    let arguments = match Arguments::decode(&run.payload) {
        Ok(arguments) => arguments,
        Err(err) => {
            return Outcome::Panic(sandbox_panic(
                SANDBOX_ERROR,
                format!("unreadable invocation argument: {err}"),
            ))
        }
    };
    invoke(&preamble, move |ctx| {
        let entry = entrypoint(ctx, &run.entrypoint)?;
        let (function, this) = callable(ctx, entry, &run.entrypoint)?;
        let called = (|| {
            let bridge = bridge(ctx)?;
            let mut args = Args::new(ctx.clone(), arguments.args.len() + 1);
            args.this(this)?;
            for arg in arguments.args {
                args.push_arg(bridge.to_js(ctx, arg)?)?;
            }
            if !arguments.kwargs.is_empty() {
                let pairs = arguments
                    .kwargs
                    .into_iter()
                    .map(|(name, value)| (kobako_codec::msgpack::Value::Sym(name), value));
                args.push_arg(
                    bridge.to_js(ctx, kobako_codec::msgpack::Value::Map(pairs.collect()))?,
                )?;
            }
            args.apply::<JsValue>(&function)
        })();
        called.map_err(|err| panic(ctx, err))
    })
}

/// Boot a context from the Preamble, run `entry` in it, and answer with
/// the value it settles on.
fn invoke<F>(preamble: &Preamble, entry: F) -> Outcome
where
    F: for<'js> FnOnce(&Ctx<'js>) -> Result<JsValue<'js>, Panic>,
{
    if let Some(flag) = preamble.flags.iter().find(|flag| flag.critical) {
        return Outcome::Panic(sandbox_panic(
            UNSUPPORTED_FLAG_ERROR,
            format!("unsupported flag: {}", flag.name),
        ));
    }
    let Ok(runtime) = Runtime::new() else {
        return Outcome::Panic(sandbox_panic(
            BOOT_ERROR,
            "failed to start the JavaScript runtime",
        ));
    };
    let Ok(context) = Context::full(&runtime) else {
        return Outcome::Panic(sandbox_panic(
            BOOT_ERROR,
            "failed to start the JavaScript context",
        ));
    };
    let outcome = context.with(|ctx| {
        CURRENT.set(Some(ctx.as_raw()));
        let settled = boot(&ctx, preamble)
            .and_then(|()| entry(&ctx))
            .and_then(|value| settle(&ctx, value));
        settled
            .and_then(|value| answer(&ctx, value))
            .unwrap_or_else(Outcome::Panic)
    });
    // The instance is discarded with everything in it, so freeing the
    // context first would only spend the invocation's time.
    std::mem::forget(context);
    std::mem::forget(runtime);
    outcome
}

/// Install the prelude, the bound Services, and the snippets, in that
/// order, so a snippet already reaches every Service.
fn boot(ctx: &Ctx<'_>, preamble: &Preamble) -> Result<(), Panic> {
    let factories = prelude(ctx).map_err(|err| panic(ctx, err))?;
    let service: Function = factories.get("service").map_err(|err| panic(ctx, err))?;
    for path in &preamble.bindings.paths {
        bind(ctx, &service, path).map_err(|err| panic(ctx, err))?;
    }
    for snippet in &preamble.snippets.entries {
        match snippet {
            Snippet::Source { name, body } => {
                let loaded = ctx.eval_with_options::<(), _>(body.as_bytes(), script_options(name));
                loaded.map_err(|err| panic(ctx, err))?;
            }
            Snippet::Bytecode { .. } => {
                return Err(sandbox_panic(
                    BYTECODE_ERROR,
                    "this guest compiles no bytecode to replay",
                ));
            }
        }
    }
    Ok(())
}

/// Evaluate the prelude with the native bridges, keeping the Handle key
/// and factory for every later conversion.
fn prelude<'js>(ctx: &Ctx<'js>) -> rquickjs::Result<Object<'js>> {
    let native = Object::new(ctx.clone())?;
    native.set("call", Function::new(ctx.clone(), crate::service::call)?)?;
    native.set("write", Function::new(ctx.clone(), crate::host::write)?)?;
    native.set(
        "readFile",
        Function::new(ctx.clone(), crate::host::read_file)?,
    )?;
    native.set(
        "writeFile",
        Function::new(ctx.clone(), crate::host::write_file)?,
    )?;
    let handle_key: Symbol = ctx.eval("Symbol('kobako.handle')")?;

    let install: Function =
        ctx.eval_with_options(include_str!("prelude.js"), script_options("kobako:prelude"))?;
    let factories: Object = install.call((native, handle_key.clone()))?;
    let handle: Function = factories.get("handle")?;
    BRIDGE.with(|slot| {
        *slot.borrow_mut() = Some((
            Persistent::save(ctx, handle_key),
            Persistent::save(ctx, handle),
        ));
    });
    Ok(factories)
}

/// Place the Service bound at `path` on the global object: `KV::Lookup`
/// becomes `KV.Lookup`, each segment but the last an object holding the
/// next.
fn bind<'js>(ctx: &Ctx<'js>, service: &Function<'js>, path: &str) -> rquickjs::Result<()> {
    let mut parent = ctx.globals();
    let mut segments = path.split("::").peekable();
    while let Some(segment) = segments.next() {
        if segments.peek().is_none() {
            let proxy: JsValue = service.call((path,))?;
            parent.set(segment, proxy)?;
            break;
        }
        let next: JsValue = parent.get(segment)?;
        parent = match next.into_object() {
            Some(object) => object,
            None => {
                let object = Object::new(ctx.clone())?;
                parent.set(segment, object.clone())?;
                object
            }
        };
    }
    Ok(())
}

/// The global an entrypoint names. A top-level `function` is a property
/// of the global object, while a `class` or `const` lives in the global
/// scope only, so a plain identifier is also looked up there.
fn entrypoint<'js>(ctx: &Ctx<'js>, name: &str) -> Result<JsValue<'js>, Panic> {
    let mut value: JsValue = ctx.globals().get(name).map_err(|err| panic(ctx, err))?;
    let identifier = name.chars().enumerate().all(|(i, c)| {
        c == '_' || c == '$' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit())
    });
    if value.is_undefined() && identifier && !name.is_empty() {
        value = ctx
            .eval(format!(
                "typeof {name} === 'undefined' ? undefined : {name}"
            ))
            .map_err(|err| panic(ctx, err))?;
    }
    if value.is_undefined() {
        return Err(sandbox_panic(
            UNDEFINED_ENTRYPOINT_ERROR,
            format!("undefined entrypoint: {name}"),
        ));
    }
    Ok(value)
}

/// The function an entrypoint is called through, and its `this`. A `call`
/// of its own, such as a class's `static call`, wins; any other function
/// is called directly, since every function inherits a `call` that is not
/// the entrypoint's.
fn callable<'js>(
    ctx: &Ctx<'js>,
    entry: JsValue<'js>,
    name: &str,
) -> Result<(Function<'js>, JsValue<'js>), Panic> {
    let own = (|| {
        let Some(object) = entry.as_object() else {
            return Ok(None);
        };
        let call: JsValue = object.get("call")?;
        let inherited: JsValue = ctx.eval("Function.prototype.call")?;
        Ok(call
            .into_function()
            .filter(|call| *call.as_value() != inherited))
    })();
    match own.map_err(|err| panic(ctx, err))? {
        Some(call) => Ok((call, entry)),
        None => match entry.into_function() {
            Some(function) => Ok((function, JsValue::new_undefined(ctx.clone()))),
            None => Err(sandbox_panic(
                SANDBOX_ERROR,
                format!("entrypoint {name} does not respond to call"),
            )),
        },
    }
}

/// Run the jobs the script queued, then take the value a Promise settled
/// on, so an `async` entry answers with what it resolved to.
fn settle<'js>(ctx: &Ctx<'js>, value: JsValue<'js>) -> Result<JsValue<'js>, Panic> {
    // SAFETY: `ctx` holds the runtime's lock for the whole invocation, and
    // a job runs on the context it was queued on.
    unsafe {
        let runtime = qjs::JS_GetRuntime(ctx.as_raw().as_ptr());
        let mut job_ctx = std::ptr::null_mut();
        while qjs::JS_ExecutePendingJob(runtime, &mut job_ctx) > 0 {}
    }
    let Some(promise) = value.as_promise() else {
        return Ok(value);
    };
    match promise.state() {
        PromiseState::Pending => Err(sandbox_panic(
            SANDBOX_ERROR,
            "the invocation ended on a Promise that never settled",
        )),
        _ => match promise.result::<JsValue>() {
            Some(Ok(value)) => Ok(value),
            Some(Err(err)) => Err(panic(ctx, err)),
            None => unreachable!("a settled Promise has a result"),
        },
    }
}

/// The Outcome carrying `value`, or a Sandbox failure when it has no wire
/// form.
fn answer<'js>(ctx: &Ctx<'js>, value: JsValue<'js>) -> Result<Outcome, Panic> {
    let wire = bridge(ctx).and_then(|bridge| bridge.to_wire(ctx, &value));
    let wire = wire.map_err(|err| {
        let record = error_record(ctx, err);
        sandbox_panic(
            SANDBOX_ERROR,
            format!("failed to write the invocation value: {}", record.message),
        )
    })?;
    Encoder::encode(&wire).map(Outcome::Ok).map_err(|err| {
        sandbox_panic(
            SANDBOX_ERROR,
            format!("failed to write the invocation value: {err}"),
        )
    })
}

/// The context of the invocation in progress.
pub(crate) fn current<'js>() -> Option<Ctx<'js>> {
    // SAFETY: CURRENT is set only inside `Context::with`, which holds the
    // runtime's lock until the invocation answers, and a yield arrives
    // only while that invocation's dispatch is on the stack.
    CURRENT.get().map(|raw| unsafe { Ctx::from_raw(raw) })
}

/// The prelude's half of every conversion.
pub(crate) fn bridge<'js>(ctx: &Ctx<'js>) -> rquickjs::Result<Bridge<'js>> {
    let (key, handle) = BRIDGE
        .with(|slot| slot.borrow().clone())
        .expect("the prelude installs the bridge before any script runs");
    Ok(Bridge {
        handle_key: key.restore(ctx)?,
        handle: handle.restore(ctx)?,
    })
}

/// A failed invocation, attributed to the Service when a Service call
/// threw it.
fn panic(ctx: &Ctx<'_>, err: Error) -> Panic {
    let error = error_record(ctx, err);
    let origin = if SERVICE_ERRORS.contains(&error.name.as_str()) {
        Origin::Service
    } else {
        Origin::Sandbox
    };
    Panic {
        origin,
        error,
        available: Vec::new(),
    }
}

/// What a script threw, as the host reads an exception: its class name,
/// message, and stack lines.
pub(crate) fn error_record(ctx: &Ctx<'_>, err: Error) -> ErrorRecord {
    if !matches!(err, Error::Exception) {
        return ErrorRecord {
            name: "InternalError".into(),
            message: err.to_string(),
            backtrace: Vec::new(),
        };
    }
    let thrown = ctx.catch();
    let Some(object) = thrown.as_object() else {
        let message = thrown
            .get::<Coerced<String>>()
            .map(|text| text.0)
            .unwrap_or_default();
        return ErrorRecord {
            name: "Error".into(),
            message,
            backtrace: Vec::new(),
        };
    };
    let text = |key: &str| {
        object
            .get::<_, Option<Coerced<String>>>(key)
            .ok()
            .flatten()
            .map(|text| text.0)
    };
    let stack = text("stack").unwrap_or_default();
    ErrorRecord {
        name: text("name").unwrap_or_else(|| "Error".into()),
        message: text("message").unwrap_or_default(),
        backtrace: stack
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(String::from)
            .collect(),
    }
}

fn script_options(filename: &str) -> EvalOptions {
    let mut options = EvalOptions::default();
    options.strict = false;
    options.filename = Some(filename.into());
    options
}
