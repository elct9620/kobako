//! Calls from a script to a bound Service, and the host's yields back into
//! the blocks those calls carried.
//!
//! A Call is one round trip through `kobako_core::dispatch`. When the
//! Service yields, the host enters this guest again through the yield
//! downcall while that dispatch is still on the stack, so the block it
//! names is found by counting the Calls still open, from `0` at the
//! outermost, as the host counts them.

use std::cell::RefCell;

use kobako_core::{DispatchError, OkMessage, YieldReply};
use kobako_transport::envelope::{CallMessage, ErrorRecord, TRANSPORT_ERROR, Target};
use rquickjs::{Array, Ctx, Exception, Function, IntoJs, Persistent, Result, Value as JsValue};

use crate::convert::ReadError;
use crate::engine::{self, error_record};

thread_local! {
    /// One slot per open Call: the block it carried, or none.
    static BLOCKS: RefCell<Vec<Option<Persistent<Function<'static>>>>> = const { RefCell::new(Vec::new()) };
}

/// Pops its Call's slot however the dispatch returns.
struct OpenCall;

impl OpenCall {
    fn park(block: Option<Persistent<Function<'static>>>) -> Self {
        BLOCKS.with(|slots| slots.borrow_mut().push(block));
        OpenCall
    }
}

impl Drop for OpenCall {
    fn drop(&mut self) {
        BLOCKS.with(|slots| slots.borrow_mut().pop());
    }
}

/// `native.call(kind, target, method, args, block, kwargs)`: kind `0` names
/// a Service by its path, kind `1` a Handle by its id, and `kwargs` is a
/// plain object or undefined. Answers `[status, value, message]` for the
/// prelude to return or throw.
pub(crate) fn call<'js>(
    ctx: Ctx<'js>,
    kind: i32,
    target: JsValue<'js>,
    method: String,
    args: Array<'js>,
    block: JsValue<'js>,
    kwargs: JsValue<'js>,
) -> Result<Array<'js>> {
    let path;
    let target = if kind == 0 {
        path = target.get::<String>()?;
        Target::Path(&path)
    } else {
        Target::Handle(target.get::<u32>()?)
    };
    let bridge = engine::bridge(&ctx)?;
    let message = CallMessage::new(target, &method)
        .map_err(|err| Exception::throw_range(&ctx, &err.to_string()))?
        .write(|message| bridge.encode_call(&ctx, &args, &kwargs, message))?;
    let block = block
        .into_function()
        .map(|function| Persistent::save(&ctx, function));

    let given = block.is_some();
    let open = OpenCall::park(block);
    let reply = kobako_core::dispatch(message, given);
    drop(open);

    let answer: (&str, JsValue<'js>, Option<String>) = match reply {
        Ok(body) => match bridge.decode(&ctx, &body) {
            Ok(value) => ("ok", value, None),
            Err(ReadError::Js(err)) => return Err(err),
            Err(ReadError::Wire(err)) => (
                "transport",
                JsValue::new_null(ctx.clone()),
                Some(format!("unreadable reply: {err}")),
            ),
        },
        Err(DispatchError::Fault(fault)) => {
            let kind = fault.kind.name().into_js(&ctx)?;
            ("fault", kind, Some(fault.message))
        }
        Err(DispatchError::Unsupported(refusal)) => (
            "unsupported",
            JsValue::new_null(ctx.clone()),
            Some(refusal.message),
        ),
        Err(err) => (
            "transport",
            JsValue::new_null(ctx.clone()),
            Some(err.to_string()),
        ),
    };
    let reply = Array::new(ctx.clone())?;
    reply.set(0, answer.0)?;
    reply.set(1, answer.1)?;
    reply.set(2, answer.2)?;
    Ok(reply)
}

/// The yield downcall: run the block of the open Call `frame` names with
/// the host's arguments, and answer with its value or what it threw.
pub(crate) fn yield_to_block(frame: u32, args: &[u8]) -> YieldReply<OkMessage> {
    let Some(ctx) = engine::current() else {
        return error(
            "RuntimeError",
            "block was called outside an active Sandbox invocation",
        );
    };
    let block = BLOCKS.with(|slots| slots.borrow().get(frame as usize).cloned().flatten());
    let Some(block) = block else {
        return error("LocalJumpError", "no block given (yield)");
    };
    let bridge = match engine::bridge(&ctx) {
        Ok(bridge) => bridge,
        Err(err) => return YieldReply::Error(error_record(&ctx, err)),
    };
    let values = match bridge.decode_elements(&ctx, args) {
        Ok(values) => values,
        Err(ReadError::Js(err)) => return YieldReply::Error(error_record(&ctx, err)),
        Err(ReadError::Wire(_)) => {
            return error(TRANSPORT_ERROR, "the block arguments are unreadable");
        }
    };

    let result = (|| {
        let block = block.restore(&ctx)?;
        let mut call = rquickjs::function::Args::new(ctx.clone(), values.len());
        for value in values {
            call.push_arg(value)?;
        }
        let value: JsValue = call.apply(&block)?;
        OkMessage::write(|message| bridge.encode(&ctx, &value, message))
    })();
    match result {
        Ok(payload) => YieldReply::Ok(payload),
        Err(err) => YieldReply::Error(error_record(&ctx, err)),
    }
}

fn error(name: &str, message: &str) -> YieldReply<OkMessage> {
    YieldReply::Error(ErrorRecord {
        name: name.into(),
        message: message.into(),
        backtrace: Vec::new(),
    })
}
