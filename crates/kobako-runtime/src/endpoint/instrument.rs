//! Host side of a guest's span requests: the spans a guest marks itself,
//! recorded without calling the Host App.
//!
//! The guest is untrusted, so each answer is the same whether the run is
//! recorded or not, and the record takes from the guest only what it
//! cannot use to pass for kobako. An exit closes the guest's innermost
//! span, at the dispatch frame that opened it: one sent from inside a
//! Service's yield would otherwise close the Service's own spans.

use kobako_transport::envelope::{span, CallReply, Field, SpanEntry, SpanExit};

use crate::trace::{self, Key, SpanId, Value, GUEST_SPAN, MAX_GUEST_EVENTS, MAX_TEXT_BYTES};

/// The bytes a span's label keeps, as Cloudflare cuts a span name to 64
/// bytes.
pub const MAX_LABEL_BYTES: usize = 64;

/// The bytes a span exit's fields keep together, as Linux caps one write
/// to `trace_marker`.
pub const MAX_FIELD_BYTES: usize = MAX_TEXT_BYTES;

/// The guest spans open at once, as many as the guest's room can keep.
const MAX_OPEN: usize = MAX_GUEST_EVENTS / 2;

/// The spans a guest has open on one instance, innermost last.
#[derive(Default)]
pub struct Spans {
    next_id: u32,
    open: Vec<GuestSpan>,
}

/// A guest span: the id its entry was answered with, the dispatch frame it
/// opened at, and the event the record kept for it, if it kept one.
struct GuestSpan {
    id: u32,
    frame: u32,
    event: Option<SpanId>,
}

impl Spans {
    /// Answer `entry`, opened at dispatch `frame`, with its id.
    pub(super) fn enter(&mut self, frame: u32, entry: SpanEntry<'_>) -> CallReply {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if let Some(recorder) = trace::recorder() {
            if self.open.len() < MAX_OPEN {
                let label = Value::text(trace::truncate(entry.label, MAX_LABEL_BYTES));
                let event = recorder.enter(GUEST_SPAN, None, &[(Key::Borrowed("label"), label)]);
                self.open.push(GuestSpan { id, frame, event });
            } else {
                recorder.count_dropped();
            }
        }
        CallReply::Ok(id.to_be_bytes().to_vec())
    }

    /// Answer `exit`, sent at dispatch `frame`, writing it when it closes
    /// the innermost span at the frame that opened it.
    pub(super) fn exit(&mut self, frame: u32, exit: SpanExit<'_>) -> CallReply {
        if let Some(recorder) = trace::recorder() {
            let innermost = self
                .open
                .last()
                .is_some_and(|open| open.id == exit.id && open.frame == frame);
            if !innermost {
                recorder.count_dropped();
            } else if let Some(event) = self.open.pop().and_then(|open| open.event) {
                let payload = payload_of(&exit);
                if payload
                    .as_ref()
                    .is_none_or(|kept| kept.len() < sent_of(&exit))
                {
                    recorder.count_dropped();
                }
                recorder.exit(event, &payload.unwrap_or_default());
            }
        }
        CallReply::Ok(Vec::new())
    }
}

/// What `exit` records: its fields while they fit, then its exception.
/// `None` when a field names a key kobako writes itself, so the span
/// closes with nothing the guest sent.
fn payload_of(exit: &SpanExit<'_>) -> Option<Vec<(Key, Value)>> {
    if exit.fields.iter().any(|(key, _)| span::is_reserved(key)) {
        return None;
    }
    let mut kept = 0;
    let mut payload: Vec<(Key, Value)> = exit
        .fields
        .iter()
        .map_while(|&(key, field)| {
            kept += size_of_field(key, field);
            (kept <= MAX_FIELD_BYTES).then(|| (Key::Owned(key.to_owned()), value_of(field)))
        })
        .collect();
    if let Some((class, message)) = exit.exception {
        payload.push((Key::Borrowed("exception"), Value::exception(class, message)));
    }
    Some(payload)
}

/// How many pairs `exit` sent: its fields, and its exception if it has one.
fn sent_of(exit: &SpanExit<'_>) -> usize {
    exit.fields.len() + usize::from(exit.exception.is_some())
}

/// The bytes the record spends keeping one field: the pair itself, its
/// key, and its text. A field with neither still costs its pair, so the
/// fields an exit keeps are bounded in number as well as in size.
fn size_of_field(key: &str, field: Field<'_>) -> usize {
    let text = match field {
        Field::Text(text) => text.len(),
        Field::Nil | Field::Bool(_) | Field::Integer(_) | Field::Float(_) => 0,
    };
    size_of::<(Key, Value)>() + key.len() + text
}

fn value_of(field: Field<'_>) -> Value {
    match field {
        Field::Nil => Value::Nil,
        Field::Bool(value) => Value::Bool(value),
        Field::Integer(value) => Value::Integer(value),
        Field::Float(bits) => Value::Float(f64::from_bits(bits)),
        Field::Text(text) => Value::text(text),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::sched;
    use crate::trace::{Event, Phase, Recorder, Trace, TraceBuffer};

    /// What `steps` leave in a recorded run's record.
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
        u32::from_be_bytes(body.try_into().expect("an entry's answer is one u32"))
    }

    fn exit<'a>(id: u32, fields: Vec<(&'a str, Field<'a>)>) -> SpanExit<'a> {
        SpanExit {
            id,
            exception: None,
            fields,
        }
    }

    fn guest_exit(trace: &Trace) -> Option<&Event> {
        trace
            .events
            .iter()
            .find(|e| e.name == GUEST_SPAN && e.phase == Phase::Exit)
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
                exit(
                    id,
                    vec![("a", Field::Text(&long)), ("b", Field::Text(&long))],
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
            (keys, trace.dropped),
            (vec!["a"], 1),
            "a guest exit with two 3000-byte text fields must keep the first, leave out the \
             second, and count as dropped"
        );
    }

    // @behavior OB-053
    #[test]
    fn an_exit_sent_inside_a_services_yield_is_refused() {
        let trace = recorded(|spans, buffer| {
            let id = id_of(spans.enter(0, SpanEntry { label: "p" }));
            buffer.enter("service:call", None, &[]);
            buffer.enter("service:yield", None, &[]);
            spans.exit(1, exit(id, Vec::new()));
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
                (GUEST_SPAN, false)
            ],
            "a guest exit sent at a deeper frame than its entry must leave the Service's spans \
             open, so only finishing closes them as forced"
        );
        assert_eq!(
            trace.dropped, 1,
            "the refused guest exit must be counted as dropped"
        );
    }

    // @behavior OB-054
    #[test]
    fn an_exit_for_a_span_other_than_the_innermost_is_refused() {
        let trace = recorded(|spans, _| {
            let outer = id_of(spans.enter(0, SpanEntry { label: "outer" }));
            spans.enter(0, SpanEntry { label: "inner" });
            spans.exit(0, exit(outer, Vec::new()));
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
            trace.dropped, 1,
            "the refused guest exit must be counted as dropped"
        );
    }

    // @behavior OB-068
    #[test]
    fn an_exit_keeps_no_more_fields_than_its_room_holds() {
        let fields = vec![("", Field::Nil); 10_000];
        let trace = recorded(|spans, _| {
            let id = id_of(spans.enter(0, SpanEntry { label: "p" }));
            spans.exit(0, exit(id, fields));
        });
        assert_eq!(
            guest_exit(&trace).map(|e| e.payload.len()),
            Some(MAX_FIELD_BYTES / size_of::<(Key, Value)>()),
            "a guest exit with 10000 fields of an empty key and no value must keep only as many \
             as 4096 bytes hold"
        );
    }

    // @behavior OB-069
    #[test]
    fn an_exit_naming_a_key_kobako_writes_closes_its_span_with_no_payload() {
        for key in ["label", "exception", "forced", "kobako.event"] {
            let trace = recorded(|spans, _| {
                let id = id_of(spans.enter(0, SpanEntry { label: "p" }));
                spans.exit(
                    0,
                    exit(id, vec![("rows", Field::Integer(2)), (key, Field::Nil)]),
                );
            });
            assert_eq!(
                (guest_exit(&trace).map(|e| e.payload.clone()), trace.dropped),
                (Some(Vec::new()), 1),
                "a guest exit carrying the key {key:?} must close its span with no payload and be \
                 counted as dropped"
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
