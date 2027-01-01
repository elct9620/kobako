//! What one invocation records of itself, as Linux's tracepoints record
//! through whatever probe is attached: each tracepoint writes an entry, an
//! exit, or an instant to a `Recorder`, and a frontend chooses the `Recorder`
//! for each run it samples. `TraceBuffer` is the one every frontend of kobako
//! attaches; it holds a fixed number of events, so a long run costs no more
//! than a short one.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use kobako_transport::envelope::span;

/// The events one run keeps of the spans of one name, entries and exits
/// together, as systemd's journal limits each service apart, so a guest
/// repeating one act never crowds out the spans of another. 1024 spans, the
/// most Cloudflare's tail workers keep open at once. A name is never the
/// guest's to choose, so a long run costs no more than a short one.
pub(crate) const MAX_EVENTS: usize = 2048;

/// The instants one run keeps, in a room apart from the spans', so a guest
/// refused over and over never crowds them out. As many as OpenTelemetry's
/// SDK keeps on one span, past which it drops the oldest.
pub(crate) const MAX_INSTANTS: usize = 128;

/// The name of every span a guest marks itself.
pub(crate) const INSTRUMENT_SPAN: &str = "guest:instrument";

/// The name of the span a frontend opens around a whole run.
pub const ROOT_SPAN: &str = "sandbox:invocation";

/// The name of the span every runtime writes from entering `invoke` to
/// calling the guest's export.
pub const INSTANTIATE_SPAN: &str = "sandbox:instantiate";

/// The name of the span every runtime writes while the guest's export runs,
/// until its answer is read.
pub const GUEST_SPAN: &str = "sandbox:guest";

/// The bytes one text value keeps, as Linux caps one write to `trace_marker`
/// at 4096 bytes.
pub(crate) const MAX_TEXT_BYTES: usize = 4096;

/// What a `Recorder` answers an entry with, so the matching exit names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpanId(u32);

impl SpanId {
    /// The number a frontend shows for this id.
    pub fn get(self) -> u32 {
        self.0
    }
}

/// Whether an event opens a span, closes one, or is an instant of its own, as
/// Perfetto tells a slice's begin and end from an instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Phase {
    Entry,
    Exit,
    Instant,
}

impl Phase {
    /// The name a frontend shows for this phase.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Entry => "entry",
            Self::Exit => "exit",
            Self::Instant => "instant",
        }
    }
}

/// One value an event carries.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Value {
    Text(String),
    Integer(i64),
    Bool(bool),
    List(Vec<Value>),
    Float(f64),
    Nil,
    /// A value as the wire carries it, codec-encoded; the subscriber that
    /// shows it decodes it.
    Bytes(Vec<u8>),
}

impl Value {
    /// `text` as a value, cut to `MAX_TEXT_BYTES` bytes on a character boundary.
    pub fn text(text: impl Into<String>) -> Self {
        let mut text = text.into();
        let truncated_len = truncate(&text, MAX_TEXT_BYTES).len();
        text.truncate(truncated_len);
        Self::Text(text)
    }

    /// A failure as an exit records it: its class and its message.
    pub(crate) fn exception(class: impl Into<String>, message: impl Into<String>) -> Self {
        Self::List(vec![Self::text(class), Self::text(message)])
    }

    /// The failure a call failing with `err` records, whichever side of the
    /// frontend wrote it: the `Errno` class of the POSIX name the call is
    /// answered as, as `Errno::ENOENT`, and its name. One with no POSIX name
    /// is answered as `EIO`, so it records `Errno::EIO` and what it knows of
    /// the failure, which the guest never reads. A WASI encoding with no
    /// code for the name hands the guest another; the trace keeps this one,
    /// as Linux's `sys_exit` records the kernel's return value.
    pub fn errno_exception(err: &crate::Errno) -> Self {
        let class = format!("Errno::{}", err.answered_posix_name());
        match err {
            crate::Errno::Other(message) => Self::exception(class, message.clone()),
            _ => Self::exception(class, format!("{err:?}")),
        }
    }

    /// A request's failure as its span records it: the error's kind as the
    /// class and as the message, since the error carries no host text.
    pub(crate) fn http_exception(error: crate::net::HttpError) -> Self {
        Self::exception("HttpError", format!("{error:?}"))
    }
}

impl From<&crate::dispatch::Exception> for Value {
    fn from(exception: &crate::dispatch::Exception) -> Self {
        Self::exception(exception.class.as_str(), exception.message.as_str())
    }
}

/// The key an exit carries a failure under, the one `Value::exception`
/// shapes.
pub const EXCEPTION: Key = Key::Borrowed(span::EXCEPTION_KEY);

/// The key a run's root exit carries how a `throw` or a kill left the run
/// under.
pub const ABORTED: Key = Key::Borrowed("aborted");

/// The keys a run recording content carries it under: what a call, a yield,
/// or a run was handed and what it answered, in wire bytes, an evaluation's
/// source, a process's argv, and what the guest wrote.
pub const ARGUMENTS: Key = Key::Borrowed("arguments");
pub const RESULT: Key = Key::Borrowed("result");
pub const SOURCE: Key = Key::Borrowed("source");
pub const ARGV: Key = Key::Borrowed("argv");
pub const STDOUT: Key = Key::Borrowed("stdout");
pub const STDERR: Key = Key::Borrowed("stderr");

/// `bytes`, a value in wire bytes, under `key`. Bytes past `MAX_TEXT_BYTES`
/// would no longer decode once cut, so they are counted as a dropped field
/// instead, as a guest span's field past it is.
pub fn wire_field(key: Key, bytes: &[u8]) -> (Key, Value) {
    if bytes.len() > MAX_TEXT_BYTES {
        return (Key::Borrowed(span::DROPPED_FIELDS_KEY), Value::Integer(1));
    }
    (key, Value::Bytes(bytes.to_vec()))
}

/// An evaluation's source, as text cut to `MAX_TEXT_BYTES`.
pub fn source_field(source: &[u8]) -> (Key, Value) {
    (SOURCE, Value::text(String::from_utf8_lossy(source)))
}

/// A process's argv, each argument as text cut to `MAX_TEXT_BYTES`.
pub fn argv_field(argv: &[String]) -> (Key, Value) {
    (ARGV, Value::List(argv.iter().map(Value::text).collect()))
}

/// What a guest wrote to one channel, as text cut to `MAX_TEXT_BYTES`, or
/// nothing when it wrote nothing.
pub fn output_field(key: Key, bytes: &[u8]) -> Option<(Key, Value)> {
    (!bytes.is_empty()).then(|| (key, Value::text(String::from_utf8_lossy(bytes))))
}

/// Whether the calling thread's run records content, which only a sampled
/// run can.
pub(crate) fn records_content() -> bool {
    recorder().is_some_and(|recorder| recorder.records_content())
}

/// The first `max` bytes of `text`, cut on a character boundary.
pub(crate) fn truncate(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let end = (0..=max)
        .rev()
        .find(|&end| text.is_char_boundary(end))
        .unwrap_or(0);
    &text[..end]
}

/// The key a value is carried under: kobako's own are fixed, a guest's are
/// its own.
pub type Key = Cow<'static, str>;

/// What an event carries, each value under its key.
pub type Payload = [(Key, Value)];

/// One point a run recorded: the entry or the exit of a span, or an instant.
/// An entry and its exit share `id`, which an instant shares with nothing; an
/// exit names no `parent`. `time` counts from
/// the moment the run's trace began. An exit's `payload` carries
/// `exception` for a failure, `forced` for a span closed before its call
/// answered, `aborted` for a run a frontend left without an exception
/// (`"throw"`, or `"fatal"` for a killed `Thread`), and `dropped_fields` for
/// a guest span that left fields out.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Event {
    pub name: &'static str,
    pub phase: Phase,
    pub id: SpanId,
    pub parent: Option<SpanId>,
    pub time: Duration,
    pub payload: Vec<(Key, Value)>,
}

/// Where a run's tracepoints write. A run writes from its caller's thread
/// and from its guest's, so one is shared between them.
///
/// An implementation must not wait through `sched`, must call nothing
/// outside itself while it holds a lock of its own, must not call into Ruby,
/// and must bound the memory it keeps: a tracepoint fires on paths that hold
/// other locks.
pub trait Recorder: Send + Sync {
    /// Open a span named `name` under `parent`, or under the innermost span
    /// still open when `parent` is `None`. `None` back means the entry was
    /// not kept, so no exit follows it.
    fn enter(
        &self,
        name: &'static str,
        parent: Option<SpanId>,
        payload: &Payload,
    ) -> Option<SpanId>;

    /// Close the span `id` opened.
    fn exit(&self, id: SpanId, payload: &Payload);

    /// Leave the span `id` open while no later entry opens under it, as
    /// OpenTelemetry detaches a span from the current context: the call
    /// that opened it returned, and its exit comes after spans that never
    /// ran inside it.
    fn detach(&self, id: SpanId);

    /// Keep `payload` on the span `id` still open, for its exit to carry
    /// however it closes, as `tracing`'s `Span::record` sets a field after
    /// the span opened: what a call learned before the run forced it
    /// closed. A key recorded again keeps its latest value, and a key the
    /// exit gives wins over one recorded.
    fn record(&self, id: SpanId, payload: &Payload);

    /// Write the instant `name` under `parent` while it is open, or under the
    /// innermost span still open.
    fn write_instant(&self, name: &'static str, parent: Option<SpanId>, payload: &Payload);

    /// Count one event the run could not keep, though no entry was refused:
    /// a guest's exit the endpoint would not write.
    fn count_dropped(&self);

    /// Whether the run's tracepoints write what the run carries, its
    /// arguments, results, and output, beside its shape. None do unless the
    /// recorder asks, since content holds whatever the host app handed the
    /// guest.
    fn records_content(&self) -> bool {
        false
    }
}

/// Where the calling thread's run writes its tracepoints, `None` for a run
/// left out of the sample. The run's task holds it, as a Linux task holds
/// its perf context, and the run hands it over as it starts.
pub(crate) fn recorder() -> Option<Arc<dyn Recorder>> {
    crate::sched::Task::current().recorder()
}

/// Write the instant `name` under `parent`, or the innermost span open on the
/// calling thread's run, when the run is recorded.
pub(crate) fn write_instant(name: &'static str, parent: Option<SpanId>, payload: &Payload) {
    if let Some(recorder) = recorder() {
        recorder.write_instant(name, parent, payload);
    }
}

/// A span still open: the id its entry took and the recorder its exit goes
/// to, as `tracing`'s `Span` holds its id and its subscriber. A tracepoint
/// whose exit comes later, or elsewhere, keeps one until it closes; one its
/// holder lets go of unclosed closes then as forced, as `tracing` closes a
/// span on drop, so a call the guest gave up ends where it was given up. A
/// frontend opens one where a tracepoint of its own fires beneath a run, as
/// a callback into the host app does.
pub struct Span(Option<(Arc<dyn Recorder>, SpanId)>);

impl Span {
    /// Open `name` under the innermost span open on the calling thread's run,
    /// when the run is recorded and its trace keeps the entry.
    pub fn enter(name: &'static str, payload: &Payload) -> Option<Self> {
        let recorder = recorder()?;
        let id = recorder.enter(name, None, payload)?;
        Some(Self(Some((recorder, id))))
    }

    pub fn exit(mut self, payload: &Payload) {
        if let Some((recorder, id)) = self.0.take() {
            recorder.exit(id, payload);
        }
    }

    /// The id its entry took, for an instant written once it is detached.
    pub(crate) fn id(&self) -> Option<SpanId> {
        self.0.as_ref().map(|&(_, id)| id)
    }

    /// Keep `payload` for the exit to carry however the span closes.
    pub fn record(&self, payload: &Payload) {
        if let Some((recorder, id)) = &self.0 {
            recorder.record(*id, payload);
        }
    }

    /// The span as its holder keeps it past the call that opened it, so a
    /// span opened meanwhile stands beside it.
    pub(crate) fn detach(self) -> Self {
        if let Some((recorder, id)) = &self.0 {
            recorder.detach(*id);
        }
        self
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((recorder, id)) = self.0.take() {
            recorder.exit(id, &FORCED_EXIT);
        }
    }
}

/// What a finished `TraceBuffer` hands its frontend.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Trace {
    pub events: Vec<Event>,
    pub dropped_events: usize,
    pub started_at: SystemTime,
}

/// The `Recorder` kobako's frontends attach: it keeps the first events of
/// each span name up to its capacity and counts the rest, since a run's start
/// explains what follows. Each entry it keeps holds room for its exit, so
/// every span it kept closes.
pub struct TraceBuffer {
    origin: Instant,
    started_at: SystemTime,
    capacity: usize,
    instant_capacity: usize,
    content: bool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    events: Vec<Event>,
    /// The spans still open, outermost first, each with its name.
    open_spans: Vec<(SpanId, &'static str)>,
    /// The spans still open that no entry opens under, each with its name
    /// and the span it ends with.
    detached_spans: Vec<(SpanId, &'static str, Option<SpanId>)>,
    /// What each open span recorded for its exit.
    recorded_payloads: HashMap<SpanId, Vec<(Key, Value)>>,
    /// How many entries of each span name `events` holds, each with room for
    /// its exit.
    entry_counts: HashMap<&'static str, usize>,
    instant_count: usize,
    next_id: u32,
    dropped_events: usize,
    finished: bool,
}

impl TraceBuffer {
    /// A buffer keeping `MAX_EVENTS` of each span name and `MAX_INSTANTS`, its
    /// times counting from now.
    pub fn new() -> Self {
        Self {
            instant_capacity: MAX_INSTANTS,
            ..Self::with_capacity(MAX_EVENTS)
        }
    }

    /// A buffer keeping `capacity` events of each span name, and as many
    /// instants.
    fn with_capacity(capacity: usize) -> Self {
        Self {
            origin: Instant::now(),
            started_at: SystemTime::now(),
            capacity,
            instant_capacity: capacity,
            content: false,
            state: Mutex::default(),
        }
    }

    /// The buffer, recording the run's content when `content` holds.
    pub fn with_content(self, content: bool) -> Self {
        Self { content, ..self }
    }

    /// Close every span still open as forced, innermost first, and hand the
    /// trace over. Writes after this are counted as dropped.
    pub fn finish(&self) -> Trace {
        let time = self.origin.elapsed();
        let mut state = self.state();
        state.force_close_from(0, time);
        state.force_close_under(None, time);
        state.finished = true;
        Trace {
            events: std::mem::take(&mut state.events),
            dropped_events: state.dropped_events,
            started_at: self.started_at,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Merge `payload` into `base`, each key it gives replacing the value
/// `base` had for it, as Ruby's `Hash#merge!` does.
fn merge(base: &mut Vec<(Key, Value)>, payload: &Payload) {
    base.retain(|(key, _)| payload.iter().all(|(other, _)| other != key));
    base.extend_from_slice(payload);
}

impl State {
    fn is_open(&self, id: SpanId) -> bool {
        self.open_spans.iter().any(|&(open, _)| open == id)
            || self.detached_spans.iter().any(|&(open, _, _)| open == id)
    }

    /// Write the exit closing `id`, carrying what it recorded under what
    /// `payload` gives.
    fn close(&mut self, id: SpanId, name: &'static str, time: Duration, payload: &Payload) {
        let mut exit_payload = self.recorded_payloads.remove(&id).unwrap_or_default();
        merge(&mut exit_payload, payload);
        self.events.push(exit_event(id, name, time, &exit_payload));
    }

    /// Close as forced every span open from `at` up, innermost first, each
    /// after the detached spans that end with it.
    fn force_close_from(&mut self, at: usize, time: Duration) {
        while self.open_spans.len() > at {
            let (id, name) = self.open_spans.pop().expect("a span open from `at` up");
            self.force_close_under(Some(id), time);
            self.close(id, name, time, &FORCED_EXIT);
        }
    }

    /// Close as forced every detached span that ends with `parent`.
    fn force_close_under(&mut self, parent: Option<SpanId>, time: Duration) {
        let (to_close, to_keep) = std::mem::take(&mut self.detached_spans)
            .into_iter()
            .partition(|&(_, _, under)| under == parent || parent.is_none());
        self.detached_spans = to_keep;
        for (id, name, _) in to_close {
            self.close(id, name, time, &FORCED_EXIT);
        }
    }
}

impl Default for TraceBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder for TraceBuffer {
    fn enter(
        &self,
        name: &'static str,
        parent: Option<SpanId>,
        payload: &Payload,
    ) -> Option<SpanId> {
        let time = self.origin.elapsed();
        let mut state = self.state();
        // Each recorded entry holds room for itself and its exit, so the
        // entry fits while its name's room has two events left.
        let state = &mut *state;
        let entry_count = state.entry_counts.entry(name).or_default();
        if state.finished || 2 * (*entry_count + 1) > self.capacity {
            state.dropped_events += 1;
            return None;
        }
        *entry_count += 1;
        let id = SpanId(state.next_id);
        state.next_id += 1;
        let parent = parent.or_else(|| state.open_spans.last().map(|&(open, _)| open));
        state.events.push(Event {
            name,
            phase: Phase::Entry,
            id,
            parent,
            time,
            payload: payload.to_vec(),
        });
        state.open_spans.push((id, name));
        Some(id)
    }

    /// A span still open inside the one closing ends with it, closed as
    /// forced first, innermost first, as `finish` closes what the run left.
    fn exit(&self, id: SpanId, payload: &Payload) {
        let time = self.origin.elapsed();
        let mut state = self.state();
        if let Some(at) = state
            .detached_spans
            .iter()
            .position(|&(open, _, _)| open == id)
        {
            let (_, name, _) = state.detached_spans.remove(at);
            state.close(id, name, time, payload);
            return;
        }
        let Some(at) = state.open_spans.iter().rposition(|&(open, _)| open == id) else {
            return;
        };
        state.force_close_from(at + 1, time);
        state.force_close_under(Some(id), time);
        let (_, name) = state.open_spans.remove(at);
        state.close(id, name, time, payload);
    }

    fn detach(&self, id: SpanId) {
        let mut state = self.state();
        let Some(at) = state.open_spans.iter().rposition(|&(open, _)| open == id) else {
            return;
        };
        let (_, name) = state.open_spans.remove(at);
        let parent = at.checked_sub(1).map(|below| state.open_spans[below].0);
        state.detached_spans.push((id, name, parent));
    }

    fn record(&self, id: SpanId, payload: &Payload) {
        let mut state = self.state();
        if !state.is_open(id) {
            return;
        }
        merge(state.recorded_payloads.entry(id).or_default(), payload);
    }

    fn write_instant(&self, name: &'static str, parent: Option<SpanId>, payload: &Payload) {
        let time = self.origin.elapsed();
        let mut state = self.state();
        if state.finished || state.instant_count == self.instant_capacity {
            state.dropped_events += 1;
            return;
        }
        state.instant_count += 1;
        let id = SpanId(state.next_id);
        state.next_id += 1;
        let parent = parent
            .filter(|&id| state.is_open(id))
            .or_else(|| state.open_spans.last().map(|&(open, _)| open));
        state.events.push(Event {
            name,
            phase: Phase::Instant,
            id,
            parent,
            time,
            payload: payload.to_vec(),
        });
    }

    fn count_dropped(&self) {
        self.state().dropped_events += 1;
    }

    fn records_content(&self) -> bool {
        self.content
    }
}

/// What an exit carries when its span closes as forced: the trace closing
/// it for it, or its holder letting it go.
pub(crate) const FORCED_EXIT: [(Key, Value); 1] =
    [(Key::Borrowed(span::FORCED_KEY), Value::Bool(true))];

/// The exit closing `id`, named as its entry so a reader needs no lookup.
fn exit_event(id: SpanId, name: &'static str, time: Duration, payload: &Payload) -> Event {
    Event {
        name,
        phase: Phase::Exit,
        id,
        parent: None,
        time,
        payload: payload.to_vec(),
    }
}

/// What the crate's tests read a recorded trace through.
#[cfg(test)]
pub(crate) mod testing {
    use super::{Event, Phase};

    /// The first exit of the span `name` among `events`, where a test reads
    /// how that span ended.
    pub(crate) fn first_exit<'a>(
        events: impl IntoIterator<Item = &'a Event>,
        name: &str,
    ) -> Option<&'a Event> {
        events
            .into_iter()
            .find(|event| event.name == name && event.phase == Phase::Exit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(trace: &Trace) -> Vec<(&'static str, Phase)> {
        trace.events.iter().map(|e| (e.name, e.phase)).collect()
    }

    // @behavior OB-024
    #[test]
    fn a_full_buffer_keeps_its_first_events_and_counts_the_rest() {
        let buffer = TraceBuffer::with_capacity(4);
        let method = |name| [(Key::Borrowed("method"), Value::text(name))];
        for name in ["first", "second", "third"] {
            if let Some(id) = buffer.enter("service:call", None, &method(name)) {
                buffer.exit(id, &[]);
            }
        }
        let trace = buffer.finish();
        assert_eq!(
            trace
                .events
                .iter()
                .filter(|e| e.phase == Phase::Entry)
                .map(|e| e.payload.clone())
                .collect::<Vec<_>>(),
            [method("first"), method("second")],
            "a trace buffer with room for four events must keep the first two spans written into it"
        );
        assert_eq!(
            trace.dropped_events, 1,
            "a trace buffer with room for four events must count the third span as dropped"
        );
    }

    // @behavior OB-025
    #[test]
    fn an_entry_is_kept_only_with_room_for_its_exit() {
        let buffer = TraceBuffer::with_capacity(3);
        let outer = buffer.enter("service:call", None, &[]);
        let inner = buffer.enter("service:call", None, &[]);
        assert!(
            outer.is_some(),
            "the first entry fits with its exit in room for three events"
        );
        assert!(
            inner.is_none(),
            "an entry must be refused when the room left holds it but not its exit"
        );
        let trace = buffer.finish();
        assert_eq!(
            trace.dropped_events, 1,
            "a refused entry must be counted as dropped"
        );
    }

    // @behavior OB-052
    #[test]
    fn a_full_guest_room_leaves_kobakos_room_free() {
        let buffer = TraceBuffer::with_capacity(2);
        let guest = buffer.enter(INSTRUMENT_SPAN, None, &[]);
        let second = buffer.enter(INSTRUMENT_SPAN, None, &[]);
        let kobako = buffer.enter("service:call", None, &[]);
        assert_eq!(
            (guest.is_some(), second.is_none()),
            (true, true),
            "a trace buffer with room for two guest events must keep one guest span and refuse the next"
        );
        assert!(
            kobako.is_some(),
            "a kobako entry written after the guest's room filled must still be kept"
        );
    }

    // @behavior OB-158
    #[test]
    fn a_full_room_of_one_span_name_leaves_the_others_free() {
        let buffer = TraceBuffer::with_capacity(2);
        for _ in 0..2 {
            if let Some(id) = buffer.enter("net:connect", None, &[]) {
                buffer.exit(id, &[]);
            }
        }
        let call = buffer.enter("service:call", None, &[]);
        assert!(
            call.is_some(),
            "a service:call entry written after net:connect filled its room must still be kept"
        );
        let trace = buffer.finish();
        let connects = trace
            .events
            .iter()
            .filter(|e| (e.name, e.phase) == ("net:connect", Phase::Entry));
        assert_eq!(
            (connects.count(), trace.dropped_events),
            (1, 1),
            "a trace buffer with room for two events of a name must keep its first span and count the second as dropped"
        );
    }

    // @behavior OB-159
    #[test]
    fn a_span_inside_a_dropped_one_stands_under_the_span_around_it() {
        let buffer = TraceBuffer::with_capacity(2);
        let guest = buffer.enter(GUEST_SPAN, None, &[]);
        let first_call = buffer.enter("service:call", None, &[]).expect("room");
        buffer.exit(first_call, &[]);
        let second_call = buffer.enter("service:call", None, &[]);
        buffer.enter("service:yield", None, &[]);
        let trace = buffer.finish();
        let event = trace.events.iter().find(|e| e.name == "service:yield");
        assert_eq!(
            (second_call, event.map(|e| e.parent)),
            (None, Some(guest)),
            "a service:yield inside a service:call the trace dropped must name the sandbox:guest around it as its parent"
        );
    }

    // @behavior OB-145
    #[test]
    fn a_full_room_of_instants_leaves_the_spans_room_free() {
        let buffer = TraceBuffer::with_capacity(2);
        for _ in 0..3 {
            buffer.write_instant("net:deny_access", None, &[]);
        }
        let span = buffer.enter("service:call", None, &[]);
        assert!(
            span.is_some(),
            "an entry written after the instants' room filled must still be kept"
        );
        let trace = buffer.finish();
        let instants = trace.events.iter().filter(|e| e.phase == Phase::Instant);
        assert_eq!(
            (instants.count(), trace.dropped_events),
            (2, 1),
            "a trace buffer with room for two instants must keep the first two and count the third as dropped"
        );
    }

    // @behavior OB-146
    #[test]
    fn an_instant_stands_under_the_innermost_open_span() {
        let buffer = TraceBuffer::new();
        let outer = buffer.enter("outer", None, &[]).expect("room");
        let inner = buffer.enter("inner", None, &[]).expect("room");
        buffer.write_instant("inside", None, &[]);
        buffer.detach(inner);
        buffer.write_instant("beside", None, &[]);
        buffer.write_instant("named", Some(inner), &[]);
        buffer.exit(inner, &[]);
        buffer.write_instant("closed", Some(inner), &[]);
        let trace = buffer.finish();
        let parents: Vec<_> = trace
            .events
            .iter()
            .filter(|e| e.phase == Phase::Instant)
            .map(|e| (e.name, e.parent))
            .collect();
        assert_eq!(
            parents,
            [
                ("inside", Some(inner)),
                ("beside", Some(outer)),
                ("named", Some(inner)),
                ("closed", Some(outer)),
            ],
            "an instant must stand under the span it names while that is open, detached or not, and \
             otherwise under the innermost span open as it was written"
        );
    }

    // @behavior OB-026
    #[test]
    fn finishing_closes_each_open_event_as_forced() {
        let buffer = TraceBuffer::new();
        let outer = buffer.enter("outer", None, &[]).expect("room");
        let inner = buffer.enter("inner", None, &[]).expect("room");
        let trace = buffer.finish();
        let exits: Vec<_> = trace
            .events
            .iter()
            .filter(|e| e.phase == Phase::Exit)
            .collect();
        assert_eq!(
            exits.iter().map(|e| e.id).collect::<Vec<_>>(),
            [inner, outer],
            "finishing must close the open spans innermost first"
        );
        assert!(
            exits.iter().all(|e| e.payload == FORCED_EXIT),
            "an exit that finishing writes must be marked forced: true"
        );
    }

    // @behavior OB-043
    #[test]
    fn an_exit_closes_each_span_still_open_inside_it_as_forced() {
        let buffer = TraceBuffer::new();
        let outer = buffer.enter("outer", None, &[]).expect("room");
        let inner = buffer.enter("inner", None, &[]).expect("room");
        buffer.exit(outer, &[(Key::Borrowed("aborted"), Value::text("throw"))]);
        let trace = buffer.finish();
        let exits: Vec<_> = trace
            .events
            .iter()
            .filter(|e| e.phase == Phase::Exit)
            .map(|e| (e.id, e.payload.clone()))
            .collect();
        assert_eq!(
            exits,
            [
                (inner, FORCED_EXIT.to_vec()),
                (
                    outer,
                    vec![(Key::Borrowed("aborted"), Value::text("throw"))]
                ),
            ],
            "closing a span must first close the span still open inside it as forced, then itself \
             with its own payload"
        );
    }

    // @behavior OB-063
    #[test]
    fn an_errno_is_recorded_under_the_class_of_the_name_it_is_answered_as() {
        assert_eq!(
            (
                Value::errno_exception(&crate::Errno::ConnectionRefused),
                Value::errno_exception(&crate::Errno::Other("odd".into())),
            ),
            (
                Value::exception("Errno::ECONNREFUSED", "ConnectionRefused"),
                Value::exception("Errno::EIO", "odd"),
            ),
            "a refused connect must be recorded as Errno::ECONNREFUSED, and a failure with no \
             POSIX name as the Errno::EIO it is answered as, with what it knows of the failure"
        );
    }

    // @behavior OB-070
    #[test]
    fn a_span_opened_while_a_detached_one_is_open_stands_beside_it() {
        let buffer = TraceBuffer::new();
        let guest = buffer.enter("sandbox:guest", None, &[]).expect("room");
        let request = buffer.enter("net:http_request", None, &[]).expect("room");
        buffer.detach(request);
        let call = buffer.enter("service:call", None, &[]).expect("room");
        buffer.exit(request, &[]);
        buffer.exit(call, &[]);
        let trace = buffer.finish();
        let exits: Vec<_> = trace
            .events
            .iter()
            .filter(|e| e.phase == Phase::Exit)
            .map(|e| (e.name, e.payload.clone()))
            .collect();
        assert_eq!(
            (trace.events[2].parent, exits),
            (
                Some(guest),
                vec![
                    ("net:http_request", vec![]),
                    ("service:call", vec![]),
                    ("sandbox:guest", FORCED_EXIT.to_vec()),
                ]
            ),
            "a span opened while a detached one is open must name the span around both as its \
             parent, and the detached one's exit must leave it open"
        );
    }

    // @behavior OB-057
    #[test]
    fn a_detached_span_ends_with_the_span_it_opened_under() {
        let buffer = TraceBuffer::new();
        let guest = buffer.enter("sandbox:guest", None, &[]).expect("room");
        let block = buffer.enter(INSTRUMENT_SPAN, None, &[]).expect("room");
        let request = buffer.enter("net:http_request", None, &[]).expect("room");
        buffer.detach(request);
        buffer.exit(block, &[]);
        buffer.exit(request, &[]);
        buffer.exit(guest, &[]);
        let exits: Vec<_> = buffer
            .finish()
            .events
            .into_iter()
            .filter(|e| e.phase == Phase::Exit)
            .map(|e| (e.id, e.payload))
            .collect();
        assert_eq!(
            exits,
            [
                (request, FORCED_EXIT.to_vec()),
                (block, vec![]),
                (guest, vec![])
            ],
            "a detached span still open as the span it opened under closes must close as forced \
             before it, and its own exit must write nothing more"
        );
    }

    #[test]
    fn an_exit_carries_what_its_span_recorded_under_what_it_gives() {
        let buffer = TraceBuffer::new();
        let span = buffer.enter("call", None, &[]).expect("room");
        buffer.record(span, &[(Key::Borrowed("status"), Value::Integer(100))]);
        buffer.record(
            span,
            &[
                (Key::Borrowed("status"), Value::Integer(200)),
                (Key::Borrowed("bytes"), Value::Integer(5)),
            ],
        );
        buffer.exit(span, &[(Key::Borrowed("bytes"), Value::Integer(9))]);
        let exit = buffer.finish().events.pop().map(|e| e.payload);
        assert_eq!(
            exit,
            Some(vec![
                (Key::Borrowed("status"), Value::Integer(200)),
                (Key::Borrowed("bytes"), Value::Integer(9)),
            ]),
            "an exit must carry each key its span recorded at its latest value, and the exit's \
             own value where it gives the same key"
        );
    }

    #[test]
    fn an_entry_without_a_parent_opens_under_the_innermost_open_span() {
        let buffer = TraceBuffer::new();
        let root = buffer.enter("root", None, &[]).expect("room");
        let child = buffer.enter("child", None, &[]).expect("room");
        buffer.exit(child, &[]);
        buffer.exit(root, &[]);
        let trace = buffer.finish();
        assert_eq!(trace.events[0].parent, None, "the first span is the root");
        assert_eq!(
            trace.events[1].parent,
            Some(root),
            "an entry written while another span is open must name it as its parent"
        );
        assert_eq!(names(&trace).len(), 4);
    }

    #[test]
    fn a_text_value_is_cut_on_a_character_boundary() {
        let Value::Text(text) = Value::text("é".repeat(MAX_TEXT_BYTES)) else {
            unreachable!()
        };
        assert!(
            text.len() <= MAX_TEXT_BYTES,
            "a text value must keep at most MAX_TEXT_BYTES bytes"
        );
        assert!(
            text.chars().all(|c| c == 'é'),
            "cutting must not split a character"
        );
    }
}
