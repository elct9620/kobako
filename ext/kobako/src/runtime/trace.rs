//! `Kobako::Trace`: a sampled run's finished record at the Ruby boundary,
//! read into Ruby values only when the Host App reads it.

use std::time::UNIX_EPOCH;

use magnus::{
    method, prelude::*, typed_data::DataTypeFunctions, Error as MagnusError, IntoValue, RArray,
    RModule, Ruby, TypedData, Value,
};

use kobako_runtime::trace::{Phase, Trace as RuntimeTrace, Value as TraceValue};

/// Defines `Kobako::Trace`, and looks it up once, before any record is
/// wrapped.
pub(super) fn register(ruby: &Ruby, kobako: RModule) -> Result<(), MagnusError> {
    let trace = kobako.define_class("Trace", ruby.class_object())?;
    trace.define_method("events", method!(Trace::events, 0))?;
    trace.define_method("dropped", method!(Trace::dropped, 0))?;
    trace.define_method("started_at", method!(Trace::started_at, 0))?;
    Trace::class(ruby);
    Ok(())
}

/// The record `TraceBuffer::finish` handed over, holding no Ruby value, so
/// the collector has nothing to mark in it.
#[derive(TypedData)]
#[magnus(class = "Kobako::Trace", free_immediately, size)]
pub(super) struct Trace(RuntimeTrace);

impl DataTypeFunctions for Trace {}

impl Trace {
    pub(super) fn new(trace: RuntimeTrace) -> Self {
        Self(trace)
    }

    /// Each event as `[name, phase, id, parent_id, time, payload]`, for the
    /// Ruby side to build its `Kobako::Event` from.
    fn events(&self) -> Result<RArray, MagnusError> {
        let ruby = Ruby::get().expect("Ruby thread");
        let events = ruby.ary_new_capa(self.0.events.len());
        for event in &self.0.events {
            let phase = match event.phase {
                Phase::Entry => "entry",
                _ => "exit",
            };
            let payload = ruby.hash_new();
            for (key, value) in &event.payload {
                payload.aset(ruby.to_symbol(key), to_value(&ruby, value))?;
            }
            events.push((
                event.name,
                ruby.to_symbol(phase),
                event.id.get(),
                event.parent.map(|parent| parent.get()),
                event.time.as_secs_f64(),
                payload,
            ))?;
        }
        Ok(events)
    }

    fn dropped(&self) -> usize {
        self.0.dropped
    }

    /// Seconds since the Unix epoch, for `Time.at`.
    fn started_at(&self) -> f64 {
        self.0
            .started_at
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |since| since.as_secs_f64())
    }
}

fn to_value(ruby: &Ruby, value: &TraceValue) -> Value {
    match value {
        TraceValue::Text(text) => ruby.str_new(text).into_value_with(ruby),
        TraceValue::Integer(integer) => integer.into_value_with(ruby),
        TraceValue::Bool(flag) => flag.into_value_with(ruby),
        TraceValue::List(values) => ruby
            .ary_from_iter(values.iter().map(|value| to_value(ruby, value)))
            .into_value_with(ruby),
        TraceValue::Float(float) => float.into_value_with(ruby),
        _ => ruby.qnil().into_value_with(ruby),
    }
}
