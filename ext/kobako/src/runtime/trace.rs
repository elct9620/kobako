//! `Kobako::Trace`: a sampled run's finished trace at the Ruby boundary,
//! read into Ruby values only when the host app reads it.

use std::time::UNIX_EPOCH;

use magnus::{
    Error as MagnusError, IntoValue, RArray, RClass, RModule, Ruby, TypedData, Value, method,
    prelude::*, typed_data::DataTypeFunctions, typed_data::Obj,
};

use kobako_runtime::dispatch::Exception;
use kobako_runtime::trace::{EXCEPTION, Phase, Trace as RuntimeTrace, Value as TraceValue};

/// Where a trace keeps its events once read, so each read answers the same
/// frozen Array.
const EVENTS_IVAR: &str = "@events";

pub(super) fn register(ruby: &Ruby, kobako: RModule) -> Result<(), MagnusError> {
    let trace = crate::define_wrapped::<Trace>(ruby, kobako, "Trace")?;
    trace.define_method("events", method!(Trace::events, 0))?;
    trace.define_method(
        "with_root_exception",
        method!(Trace::with_root_exception, 2),
    )?;
    trace.define_method("dropped_events", method!(Trace::dropped_events, 0))?;
    trace.define_method("started_at", method!(Trace::started_at, 0))?;
    Ok(())
}

/// The trace `TraceBuffer::finish` handed over, holding no Ruby value, so
/// the collector has nothing to mark in it.
#[derive(TypedData)]
#[magnus(class = "Kobako::Trace", free_immediately, size)]
pub(super) struct Trace(RuntimeTrace);

impl DataTypeFunctions for Trace {}

impl Trace {
    pub(super) fn new(trace: RuntimeTrace) -> Self {
        Self(trace)
    }

    /// Each event as a frozen `Kobako::Event`, oldest first, in a frozen
    /// Array read on the first call and answered again after.
    fn events(ruby: &Ruby, rb_self: Obj<Self>) -> Result<RArray, MagnusError> {
        if let Some(events) = rb_self.ivar_get::<_, Option<RArray>>(EVENTS_IVAR)? {
            return Ok(events);
        }
        let event_class: RClass = ruby
            .class_object()
            .const_get::<_, RModule>("Kobako")?
            .const_get("Event")?;
        let events = ruby.ary_new_capa(rb_self.0.events.len());
        for event in &rb_self.0.events {
            let phase = match event.phase {
                Phase::Entry => "entry",
                _ => "exit",
            };
            let payload = ruby.hash_new();
            for (key, value) in &event.payload {
                payload.aset(ruby.to_symbol(key), to_value(ruby, value))?;
            }
            payload.freeze();
            let name = ruby.str_new(event.name);
            name.freeze();
            events.push(event_class.funcall::<_, _, Value>(
                "new",
                (magnus::kwargs!(
                    "name" => name,
                    "phase" => ruby.sym_new(phase),
                    "id" => event.id.get(),
                    "parent_id" => event.parent.map(|parent| parent.get()),
                    "time" => event.time.as_secs_f64(),
                    "payload" => payload
                ),),
            )?)?;
        }
        events.freeze();
        rb_self.ivar_set(EVENTS_IVAR, events)?;
        Ok(events)
    }

    /// This trace with its root closed by the exception `class` names, for an
    /// answer the frontend could not read once the run had ended.
    fn with_root_exception(
        ruby: &Ruby,
        rb_self: &Self,
        class: String,
        message: String,
    ) -> Obj<Self> {
        let mut trace = rb_self.0.clone();
        if let Some(root_exit) = trace.events.last_mut() {
            let exception = TraceValue::from(&Exception::new(class, message));
            root_exit.payload.push((EXCEPTION, exception));
        }
        ruby.obj_wrap(Self(trace))
    }

    fn dropped_events(&self) -> usize {
        self.0.dropped_events
    }

    /// The wall-clock `Time` each event's time counts from.
    fn started_at(ruby: &Ruby, rb_self: &Self) -> Result<Value, MagnusError> {
        let seconds = rb_self
            .0
            .started_at
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |since| since.as_secs_f64());
        ruby.class_object()
            .const_get::<_, RClass>("Time")?
            .funcall("at", (seconds,))
    }
}

/// `value` as a frozen Ruby value, so a read event changes for no reader.
fn to_value(ruby: &Ruby, value: &TraceValue) -> Value {
    match value {
        TraceValue::Text(text) => {
            let text = ruby.str_new(text);
            text.freeze();
            text.into_value_with(ruby)
        }
        TraceValue::Integer(integer) => integer.into_value_with(ruby),
        TraceValue::Bool(flag) => flag.into_value_with(ruby),
        TraceValue::List(values) => {
            let list = ruby.ary_from_iter(values.iter().map(|value| to_value(ruby, value)));
            list.freeze();
            list.into_value_with(ruby)
        }
        TraceValue::Float(float) => float.into_value_with(ruby),
        TraceValue::Bytes(bytes) => {
            let bytes = ruby.str_from_slice(bytes);
            bytes.freeze();
            bytes.into_value_with(ruby)
        }
        _ => ruby.qnil().into_value_with(ruby),
    }
}
