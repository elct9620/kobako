//! Host side of a guest's span requests: the spans a guest marks itself,
//! recorded without calling the host app.
//!
//! The guest is untrusted, so each answer is the same whether the run is
//! recorded or not, and the trace takes from the guest only what it
//! cannot use to pass for kobako. An exit closes the guest's innermost
//! span, at the dispatch frame that opened it: one sent from inside a
//! service's yield would otherwise close the service's own spans.

use kobako_transport::envelope::{CallReply, FieldValue, OkMessage, SpanEntry, SpanExit, span};

use crate::trace::{
    self, EXCEPTION, INSTRUMENT_SPAN, Key, MAX_EVENTS, MAX_TEXT_BYTES, SpanId, Value,
};

/// The bytes a span's label keeps, as Cloudflare cuts a span name to 64
/// bytes.
pub(crate) const MAX_LABEL_BYTES: usize = 64;

/// The bytes a span exit's fields keep together, as Linux caps one write
/// to `trace_marker`.
pub(crate) const MAX_FIELD_BYTES: usize = MAX_TEXT_BYTES;

/// The guest spans open at once, as many as the trace keeps of one name.
const MAX_OPEN_SPANS: usize = MAX_EVENTS / 2;

/// The spans a guest has open on one instance, innermost last.
#[derive(Default)]
pub(super) struct Spans {
    next_id: u32,
    open_spans: Vec<GuestSpan>,
}

/// A guest span: the id its entry was answered with, the dispatch frame it
/// opened at, and the id of the span the trace kept for it, if it kept one.
struct GuestSpan {
    id: u32,
    frame: u32,
    span_id: Option<SpanId>,
}

impl Spans {
    /// Answer `entry`, opened at dispatch `frame`, with its id.
    pub(super) fn enter(&mut self, frame: u32, entry: SpanEntry<'_>) -> CallReply {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if let Some(recorder) = trace::recorder() {
            if self.open_spans.len() < MAX_OPEN_SPANS {
                let label = Value::text(trace::truncate(entry.label, MAX_LABEL_BYTES));
                let span_id = recorder.enter(
                    INSTRUMENT_SPAN,
                    None,
                    &[(Key::Borrowed(span::LABEL_KEY), label)],
                );
                self.open_spans.push(GuestSpan { id, frame, span_id });
            } else {
                recorder.count_dropped();
            }
        }
        CallReply::Ok(OkMessage::from(&id.to_be_bytes()[..]))
    }

    /// Answer `exit`, sent at dispatch `frame`, writing it when it closes
    /// the innermost span at the frame that opened it.
    pub(super) fn exit(&mut self, frame: u32, exit: &SpanExit<'_>) -> CallReply {
        if let Some(recorder) = trace::recorder() {
            let innermost = self
                .open_spans
                .last()
                .is_some_and(|span| span.id == exit.id && span.frame == frame);
            if !innermost {
                recorder.count_dropped();
            } else if let Some(span_id) = self.open_spans.pop().and_then(|span| span.span_id) {
                recorder.exit(span_id, &payload_of(exit));
            }
        }
        CallReply::Ok(OkMessage::from(&[][..]))
    }
}

/// What `exit` records: its exception, then its fields while they fit, and
/// how many it left out, the guest's own count of what it could not read
/// among them. The exception takes its room first, so the whole
/// exit stays within `MAX_FIELD_BYTES`. A field naming a key kobako writes
/// itself leaves every field out, so the span closes with none the guest
/// sent. The count rides the span, as OTLP counts a span's dropped
/// attributes on it.
fn payload_of(exit: &SpanExit<'_>) -> Vec<(Key, Value)> {
    let refused = exit.fields.iter().any(|(key, _)| span::is_reserved(key));
    let mut payload_bytes = 0;
    let exception = exit.exception.map(|(class, message)| {
        payload_bytes = size_of::<(Key, Value)>();
        let class = charge(class, &mut payload_bytes);
        Value::exception(class, charge(message, &mut payload_bytes))
    });
    let mut payload: Vec<(Key, Value)> = exit
        .fields
        .iter()
        .take_while(|_| !refused)
        .map_while(|&(key, field)| {
            payload_bytes += size_of_field(key, field);
            (payload_bytes <= MAX_FIELD_BYTES)
                .then(|| (Key::Owned(key.to_owned()), value_of(field)))
        })
        .collect();
    let skipped = exit.fields.len() - payload.len();
    let dropped_fields = i64::try_from(skipped)
        .unwrap_or(i64::MAX)
        .saturating_add(i64::from(exit.dropped_fields));
    if dropped_fields > 0 {
        payload.push((
            Key::Borrowed(span::DROPPED_FIELDS_KEY),
            Value::Integer(dropped_fields),
        ));
    }
    if let Some(exception) = exception {
        payload.push((EXCEPTION, exception));
    }
    payload
}

/// The first bytes of `text` the exit's room still holds after
/// `payload_bytes`, charged to it.
fn charge<'a>(text: &'a str, payload_bytes: &mut usize) -> &'a str {
    let head = trace::truncate(text, MAX_FIELD_BYTES.saturating_sub(*payload_bytes));
    *payload_bytes += head.len();
    head
}

/// The bytes the trace spends keeping one field: the pair itself, its
/// key, and its text. A field with neither still costs its pair, so the
/// fields an exit keeps are bounded in number as well as in size.
fn size_of_field(key: &str, field: FieldValue<'_>) -> usize {
    let text = match field {
        FieldValue::Text(text) => text.len(),
        FieldValue::Nil | FieldValue::Bool(_) | FieldValue::Integer(_) | FieldValue::Float(_) => 0,
    };
    size_of::<(Key, Value)>() + key.len() + text
}

fn value_of(field: FieldValue<'_>) -> Value {
    match field {
        FieldValue::Nil => Value::Nil,
        FieldValue::Bool(value) => Value::Bool(value),
        FieldValue::Integer(value) => Value::Integer(value),
        FieldValue::Float(bits) => Value::Float(f64::from_bits(bits)),
        FieldValue::Text(text) => Value::text(text),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::sched;
    use crate::trace::{Event, Phase, Recorder, Trace, TraceBuffer};

    /// What `steps` leave in a recorded run's trace.
    fn recorded(steps: impl FnOnce(&mut Spans, &TraceBuffer)) -> Trace {
        let buffer = Arc::new(TraceBuffer::new());
        let recorder: Arc<dyn Recorder> = buffer.clone();
        let mut spans = Spans::default();
        sched::run_task(None, None, Some(recorder), || steps(&mut spans, &buffer));
        buffer.finish()
    }

    fn id_of(reply: CallReply) -> u32 {
        let CallReply::Ok(body) = reply else {
            panic!("a span entry must be answered on the ok arm");
        };
        u32::from_be_bytes((*body).try_into().expect("an entry's answer is one u32"))
    }

    fn exit<'a>(id: u32, fields: Vec<(&'a str, FieldValue<'a>)>) -> SpanExit<'a> {
        SpanExit {
            id,
            exception: None,
            fields,
            dropped_fields: 0,
        }
    }

    fn dropped_fields_of(trace: &Trace) -> Option<i64> {
        guest_exit(trace)?
            .payload
            .iter()
            .find_map(|(key, value)| match (key.as_ref(), value) {
                ("dropped_fields", Value::Integer(count)) => Some(*count),
                _ => None,
            })
    }

    fn guest_exit(trace: &Trace) -> Option<&Event> {
        crate::trace::testing::first_exit(&trace.events, INSTRUMENT_SPAN)
    }

    // @behavior OB-050
    #[test]
    fn a_label_keeps_its_first_64_bytes() {
        let label = "x".repeat(100);
        let trace = recorded(|spans, _| {
            spans.enter(0, SpanEntry { label: &label });
        });
        assert_eq!(
            trace.events[0].payload,
            [(Key::Borrowed("label"), Value::text("x".repeat(64)))],
            "a guest span entered with a label of 100 bytes must keep the first 64"
        );
    }

    // @behavior OB-051
    #[test]
    fn an_exit_keeps_its_fields_up_to_4096_bytes() {
        let long = "y".repeat(3000);
        let trace = recorded(|spans, _| {
            let id = id_of(spans.enter(0, SpanEntry { label: "p" }));
            spans.exit(
                0,
                &exit(
                    id,
                    vec![
                        ("a", FieldValue::Text(&long)),
                        ("b", FieldValue::Text(&long)),
                    ],
                ),
            );
        });
        let keys: Vec<_> = guest_exit(&trace)
            .expect("the span closes")
            .payload
            .iter()
            .map(|(key, _)| key.as_ref())
            .collect();
        assert_eq!(
            (keys, dropped_fields_of(&trace), trace.dropped_events),
            (vec!["a", "dropped_fields"], Some(1), 0),
            "a guest exit with two 3000-byte text fields must keep the first and count the second \
             as one dropped field on its span, losing no event"
        );
    }

    // @behavior OB-059
    #[test]
    fn the_fields_a_guest_left_out_count_on_its_span() {
        let trace = recorded(|spans, _| {
            let id = id_of(spans.enter(0, SpanEntry { label: "p" }));
            spans.exit(
                0,
                &SpanExit {
                    dropped_fields: 2,
                    ..exit(id, vec![("a", FieldValue::Integer(1))])
                },
            );
        });
        assert_eq!(
            (dropped_fields_of(&trace), trace.dropped_events),
            (Some(2), 0),
            "a guest exit carrying one field and saying it left two out must count two dropped \
             fields on its span, losing no event"
        );
    }

    // @behavior OB-053
    #[test]
    fn an_exit_sent_inside_a_services_yield_is_refused() {
        let trace = recorded(|spans, buffer| {
            let id = id_of(spans.enter(0, SpanEntry { label: "p" }));
            buffer.enter("service:call", None, &[]);
            buffer.enter("service:yield", None, &[]);
            spans.exit(1, &exit(id, Vec::new()));
        });
        let exits: Vec<_> = trace
            .events
            .iter()
            .filter(|e| e.phase == Phase::Exit)
            .map(|e| (e.name, e.payload.is_empty()))
            .collect();
        assert_eq!(
            exits,
            [
                ("service:yield", false),
                ("service:call", false),
                (INSTRUMENT_SPAN, false)
            ],
            "a guest exit sent at a deeper frame than its entry must leave the Service's spans \
             open, so only finishing closes them as forced"
        );
        assert_eq!(
            trace.dropped_events, 1,
            "the refused guest exit must be counted as dropped"
        );
    }

    // @behavior OB-054
    #[test]
    fn an_exit_for_a_span_other_than_the_innermost_is_refused() {
        let trace = recorded(|spans, _| {
            let outer = id_of(spans.enter(0, SpanEntry { label: "outer" }));
            spans.enter(0, SpanEntry { label: "inner" });
            spans.exit(0, &exit(outer, Vec::new()));
        });
        assert!(
            trace
                .events
                .iter()
                .filter(|e| e.phase == Phase::Exit)
                .all(|e| e.payload == [(Key::Borrowed("forced"), Value::Bool(true))]),
            "a guest exit naming the outer of two open spans must leave both for finishing to \
             close as forced"
        );
        assert_eq!(
            trace.dropped_events, 1,
            "the refused guest exit must be counted as dropped"
        );
    }

    // @behavior OB-098
    #[test]
    fn an_exception_takes_its_room_from_its_exits_4096_bytes() {
        let closed = |message: &str| {
            let field = "y".repeat(3000);
            let trace = recorded(|spans, _| {
                let id = id_of(spans.enter(0, SpanEntry { label: "p" }));
                spans.exit(
                    0,
                    &SpanExit {
                        id,
                        exception: Some(("RuntimeError", message)),
                        fields: vec![("a", FieldValue::Text(&field))],
                        dropped_fields: 0,
                    },
                );
            });
            let exception = guest_exit(&trace)
                .expect("the span closes")
                .payload
                .iter()
                .find_map(|(key, value)| match (key.as_ref(), value) {
                    ("exception", Value::List(pair)) => match pair.as_slice() {
                        [_, Value::Text(message)] => Some(message.len()),
                        _ => None,
                    },
                    _ => None,
                });
            (exception, dropped_fields_of(&trace))
        };
        assert_eq!(
            closed(&"x".repeat(3000)),
            (Some(3000), Some(1)),
            "a guest exit with an exception of a 3000-byte message and a 3000-byte text field \
             must keep the exception whole and count the field as one dropped field"
        );
        let room = MAX_FIELD_BYTES - size_of::<(Key, Value)>() - "RuntimeError".len();
        assert_eq!(
            closed(&"x".repeat(5000)),
            (Some(room), Some(1)),
            "a guest exit with an exception of a 5000-byte message must keep as much of the \
             message as the exit's 4096 bytes hold after its class"
        );
    }

    // @behavior OB-068
    #[test]
    fn an_exit_keeps_no_more_fields_than_its_room_holds() {
        let fields = vec![("", FieldValue::Nil); 10_000];
        let trace = recorded(|spans, _| {
            let id = id_of(spans.enter(0, SpanEntry { label: "p" }));
            spans.exit(0, &exit(id, fields));
        });
        let field_count = MAX_FIELD_BYTES / size_of::<(Key, Value)>();
        assert_eq!(
            (
                guest_exit(&trace).map(|e| e.payload.len()),
                dropped_fields_of(&trace)
            ),
            (
                Some(field_count + 1),
                i64::try_from(10_000 - field_count).ok()
            ),
            "a guest exit with 10000 fields of an empty key and no value must keep only as many \
             as 4096 bytes hold, and count the rest as dropped fields"
        );
    }

    // @behavior OB-069
    #[test]
    fn an_exit_naming_a_key_kobako_writes_closes_its_span_with_none_of_its_fields() {
        for key in [
            "label",
            "exception",
            "forced",
            "dropped_fields",
            "kobako.event",
        ] {
            let trace = recorded(|spans, _| {
                let id = id_of(spans.enter(0, SpanEntry { label: "p" }));
                spans.exit(
                    0,
                    &exit(
                        id,
                        vec![("rows", FieldValue::Integer(2)), (key, FieldValue::Nil)],
                    ),
                );
            });
            assert_eq!(
                (
                    guest_exit(&trace).map(|e| e.payload.clone()),
                    trace.dropped_events
                ),
                (
                    Some(vec![(Key::Borrowed("dropped_fields"), Value::Integer(2))]),
                    0
                ),
                "a guest exit carrying the key {key:?} beside one other field must close its span \
                 with both counted as dropped fields, losing no event"
            );
        }
    }

    #[test]
    fn an_unrecorded_run_answers_each_entry_with_an_id_all_the_same() {
        let mut spans = Spans::default();
        let ids = sched::run_task(None, None, None, || {
            [
                id_of(spans.enter(0, SpanEntry { label: "a" })),
                id_of(spans.enter(0, SpanEntry { label: "b" })),
            ]
        })
        .0;
        assert_eq!(
            ids,
            [0, 1],
            "a run left out of the sample must answer each span entry with the id a recorded run \
             would"
        );
    }
}
