//! The `run` position: a payload spelled as a value tree.

use std::sync::Arc;

use kobako_codec::msgpack::{Encode, Encoder};

use super::{Arguments, Value};

use crate::error::{ArgumentKind, Error};
use crate::handles::Handles;
use crate::payload::RunPayload;
use crate::receiver::Receiver;

/// A `run` argument in the value-tree spelling: a `Value` passes by
/// value and carries no Handle, a host object auto-wraps into a capability Handle the guest
/// can call back into (the counterpart of the Ruby `#run` auto-wrap;
/// wrapping applies to the top-level argument position).
pub enum RunArg {
    Value(Value),
    Object(Arc<dyn Receiver>),
}

impl From<Value> for RunArg {
    fn from(value: Value) -> Self {
        RunArg::Value(value)
    }
}

impl RunPayload<'_> {
    /// The value-tree spelling of a run's arguments: positional and
    /// keyword arguments as wire values, with each host object
    /// auto-wrapped into a Handle from this invocation's table.
    pub fn from_values(args: Vec<RunArg>, kwargs: Vec<(String, RunArg)>) -> Self {
        RunPayload::from_fn(move |handles, message| encode_values(handles, args, kwargs, message))
    }
}

fn encode_values(
    handles: &Handles<'_>,
    args: Vec<RunArg>,
    kwargs: Vec<(String, RunArg)>,
    message: Vec<u8>,
) -> Result<Vec<u8>, Error> {
    let args = args
        .into_iter()
        .map(|arg| wrap(handles, arg))
        .collect::<Result<_, _>>()?;
    let kwargs = kwargs
        .into_iter()
        .map(|(key, arg)| Ok((key, wrap(handles, arg)?)))
        .collect::<Result<_, Error>>()?;
    let mut encoder = Encoder::from(message);
    Arguments::new(args, kwargs)
        .encode(&mut encoder)
        .map(|()| encoder.into_bytes())
        .map_err(|err| {
            Error::argument(
                ArgumentKind::Unencodable,
                format!("arguments are not wire-encodable: {err}"),
            )
        })
}

/// Table exhaustion surfaces as an outer `Err`, since the guest never ran.
/// A `Value::Handle` the Host App wrote is refused as an argument error,
/// since only this invocation's table issues the id a Handle carries.
fn wrap(handles: &Handles<'_>, arg: RunArg) -> Result<Value, Error> {
    match arg {
        RunArg::Value(value) if carries_handle(&value) => Err(Error::argument(
            ArgumentKind::Handle,
            "a run argument cannot carry a Handle; pass the host object as RunArg::Object",
        )),
        RunArg::Value(value) => Ok(value),
        RunArg::Object(object) => Ok(Value::Handle(handles.alloc(object)?)),
    }
}

fn carries_handle(value: &Value) -> bool {
    match value {
        Value::Handle(_) => true,
        Value::Array(items) => items.iter().any(carries_handle),
        Value::Map(pairs) => pairs
            .iter()
            .any(|(key, value)| carries_handle(key) || carries_handle(value)),
        _ => false,
    }
}
