//! An HTTP request the guest sends, as a userspace proxy forwards one: the
//! L7 proxy judges what the guest named, then hands the request to the
//! outbound seam, whose only dialer is kobako's connector and whose send the
//! guest's thread polls as it waits for the response. The request's body
//! streams through a buffer the guest writes into, and the response's body
//! fills a buffer the guest reads through the wait queue, so a full buffer
//! either way stops its side and the TCP window pushes back.

use std::future::{Future, poll_fn};
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::task::{Context, Poll, Waker, ready};
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use http_body::Body;
use http_body_util::BodyExt;
use http_body_util::combinators::UnsyncBoxBody;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use super::connections::{ConnectionCharge, OpenConnections, try_charge};
use super::skbuff::SkBuffHead;
use super::task::Task;
use super::tls::tls_through;
use super::transport::Connector;
use super::{MAX_SOCKET_BUFFER, Stack};
use crate::Errno;
use crate::cred::Cred;
use crate::egress::{Scheme, Secret};
use crate::errno::CarriedErrno;
use crate::filesystem::anon_inode_getfile;
use crate::trace::{EXCEPTION, Key, Span, Value as TraceValue};
use crate::vfs::{FMode, File, FileOperations, Kiocb, OpenHow, PollMask};
use crate::wait::{PollTable, WaitQueueHead, poll_wait};

/// The headers no guest sets: wasmtime's `DEFAULT_FORBIDDEN_HEADERS`, and
/// `content-length` and `te`, since the seam frames the body and its encoding
/// itself.
const FORBIDDEN_HEADERS: [&str; 11] = [
    "connection",
    "content-length",
    "host",
    "http2-settings",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "transfer-encoding",
    "upgrade",
];

/// Why a header the guest names is not one it may set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FieldError {
    InvalidSyntax,
    Forbidden,
    /// The list would outgrow `MAX_FIELD_SIZE`.
    TooLarge,
}

/// The most room one header list the guest builds may take, as wasmtime's
/// `DEFAULT_FIELD_SIZE_LIMIT`; each entry counts its name, its value, and its
/// own place, so even an empty value counts.
pub const MAX_FIELD_SIZE: usize = 128 * 1024;

/// The most a response's head, or one read of its body, takes in the seam's
/// read buffer, as hyper's `max_buf_size` bounds it, so a head the guest could
/// read as a header list fits and a longer one answers a protocol error.
const MAX_READ_BUFFER: usize = MAX_FIELD_SIZE;

/// A header list the guest builds or reads. What the guest appends stays
/// within `MAX_FIELD_SIZE`, and a response's head within the read buffer, so
/// a list holds a fixed most.
pub struct Fields {
    list: Mutex<List>,
}

/// A list's entries and the room they take.
struct List {
    entries: Vec<(String, Vec<u8>)>,
    room: usize,
}

/// The room `name` and `value` take in a list.
fn room_of(name: &str, value: &[u8]) -> usize {
    name.len() + value.len() + std::mem::size_of::<(String, Vec<u8>)>()
}

/// The room every entry of `entries` takes in a list.
fn total_room_of(entries: &[(String, Vec<u8>)]) -> usize {
    entries
        .iter()
        .map(|(name, value)| room_of(name, value))
        .sum()
}

impl Fields {
    /// An empty list.
    pub fn new() -> Arc<Self> {
        Self::with_entries(Vec::new())
    }

    /// A list holding `entries`, as a response's headers are handed out; it
    /// may outgrow `MAX_FIELD_SIZE`, which only bounds what the guest appends.
    pub fn with_entries(entries: Vec<(String, Vec<u8>)>) -> Arc<Self> {
        let room = total_room_of(&entries);
        Arc::new(Self {
            list: Mutex::new(List { entries, room }),
        })
    }

    fn list(&self) -> MutexGuard<'_, List> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The room the entries take, as a request's own parts share it.
    pub fn room(&self) -> usize {
        self.list().room
    }

    /// Append the header `name` with `value`, once `to_field_name` and
    /// `to_field_value` take them and the list keeps within `MAX_FIELD_SIZE`.
    pub fn append(&self, name: &str, value: Vec<u8>) -> Result<(), FieldError> {
        let name = to_field_name(name)?;
        let value = to_field_value(value)?;
        let mut list = self.list();
        let room = list.room + room_of(&name, &value);
        if room > MAX_FIELD_SIZE {
            return Err(FieldError::TooLarge);
        }
        list.room = room;
        list.entries.push((name, value));
        Ok(())
    }

    /// Every entry, in the order appended.
    pub fn entries(&self) -> Vec<(String, Vec<u8>)> {
        self.list().entries.clone()
    }

    /// The value of each entry named `name`, case aside, in the order
    /// appended; none for a name no entry has.
    pub fn get(&self, name: &str) -> Vec<Vec<u8>> {
        let name = name.to_ascii_lowercase();
        self.list()
            .entries
            .iter()
            .filter(|(entry, _)| *entry == name)
            .map(|(_, value)| value.clone())
            .collect()
    }

    /// Replace the entries named `name` with one for each of `values`, at the
    /// end of the list, once `to_field_name` and `to_field_value` take them
    /// and the list keeps within `MAX_FIELD_SIZE`; no values removes them.
    pub fn set(&self, name: &str, values: Vec<Vec<u8>>) -> Result<(), FieldError> {
        let name = to_field_name(name)?;
        let added = values
            .into_iter()
            .map(|value| Ok((name.clone(), to_field_value(value)?)))
            .collect::<Result<Vec<_>, FieldError>>()?;
        let mut list = self.list();
        let mut entries = list
            .entries
            .iter()
            .filter(|(entry, _)| *entry != name)
            .cloned()
            .collect::<Vec<_>>();
        entries.extend(added);
        let room = total_room_of(&entries);
        if room > MAX_FIELD_SIZE {
            return Err(FieldError::TooLarge);
        }
        *list = List { entries, room };
        Ok(())
    }

    /// Remove the entries named `name`, once `to_field_name` takes it.
    pub fn delete(&self, name: &str) -> Result<(), FieldError> {
        let name = to_field_name(name)?;
        let mut list = self.list();
        list.entries.retain(|(entry, _)| *entry != name);
        list.room = total_room_of(&list.entries);
        Ok(())
    }
}

/// Whether `text` is an HTTP token, as a method or a header name must be.
pub fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
}

/// Whether `text` is a URI scheme, as hyper's `Scheme` parses one.
pub fn is_scheme(text: &str) -> bool {
    text.parse::<hyper::http::uri::Scheme>().is_ok()
}

/// The header name a guest may set, lowercase: a token, and none the seam
/// writes itself.
pub fn to_field_name(name: &str) -> Result<String, FieldError> {
    if !is_token(name) {
        return Err(FieldError::InvalidSyntax);
    }
    let name = name.to_ascii_lowercase();
    if FORBIDDEN_HEADERS.contains(&name.as_str()) {
        Err(FieldError::Forbidden)
    } else {
        Ok(name)
    }
}

/// The header value a guest may set: one an HTTP field value holds, with no
/// control byte but a tab, as hyper's `HeaderValue` and wasmtime take one.
pub fn to_field_value(value: Vec<u8>) -> Result<Vec<u8>, FieldError> {
    match hyper::header::HeaderValue::from_bytes(&value) {
        Ok(_) => Ok(value),
        Err(_) => Err(FieldError::InvalidSyntax),
    }
}

/// Whether `authority` names a host alone, with no path or user part, and a
/// port, when it names one, as a number that fits, as wasmtime's
/// `parse_authority` asks.
pub fn is_authority(authority: &str) -> bool {
    if authority.contains('@') {
        return false;
    }
    let has_port = match authority.rfind(']') {
        Some(at) => authority[at..].contains(':'),
        None => authority.contains(':'),
    };
    hyper::http::uri::Authority::try_from(authority)
        .is_ok_and(|authority| !has_port || authority.port_u16().is_some())
}

/// The host and port an authority names, the port defaulting by `scheme`;
/// `None` for one `is_authority` refuses. One parser reads every authority,
/// so the authority a request is judged by is the one it reaches.
pub(crate) fn split_authority(authority: &str, scheme: Scheme) -> Option<(String, u16)> {
    if !is_authority(authority) {
        return None;
    }
    let authority = hyper::http::uri::Authority::try_from(authority).ok()?;
    let host = authority
        .host()
        .trim_start_matches('[')
        .trim_end_matches(']');
    (!host.is_empty()).then(|| {
        (
            host.to_ascii_lowercase(),
            authority.port_u16().unwrap_or(default_port(scheme)),
        )
    })
}

/// The authority a request names its server by, from the `host` and `port`
/// it was judged for: the port only when it is not `scheme`'s default, as
/// RFC 9110's `Host` field writes one.
pub(crate) fn join_authority(host: &str, port: u16, scheme: Scheme) -> String {
    if port == default_port(scheme) {
        host.to_string()
    } else {
        format!("{host}:{port}")
    }
}

/// The port `scheme` reaches when an authority names none.
fn default_port(scheme: Scheme) -> u16 {
    match scheme {
        Scheme::Http => 80,
        Scheme::Https => 443,
    }
}

/// `path` as the request target sent in origin form, as wasmtime takes one:
/// `""` is `/` and a query alone sits on `/`; anything else not starting with
/// `/`, or no URI path holds, is none. A fragment is cut, as the target sent
/// carries none, so every rule judges what the server reads.
pub fn to_origin_form(path: &str) -> Option<String> {
    let target = match path.chars().next() {
        None => "/".to_string(),
        Some('?') => format!("/{path}"),
        Some('/') => path.to_string(),
        Some(_) => return None,
    };
    hyper::http::uri::PathAndQuery::try_from(target)
        .ok()
        .map(|target| target.as_str().to_string())
}

/// One request the guest sends: its method, scheme, authority, path with its
/// query, headers, and body.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct OutgoingRequest {
    pub method: String,
    pub scheme: Scheme,
    pub authority: String,
    pub path_with_query: String,
    pub headers: Vec<(String, Vec<u8>)>,
    pub body: Arc<RequestBody>,
    pub timeouts: Timeouts,
    /// The headers the credentials bound to this request set, each lowercase
    /// and in place of every value the guest sent under its name. Only the
    /// default outbound seam sets them, and only on the way out, so no other
    /// seam reads a secret.
    pub(crate) credentials: Vec<(String, Secret)>,
}

/// How long a request waits at each step, as `wasi:http`'s `request-options`
/// names them; `None` waits `DEFAULT_TIMEOUT`. Each bounds its own wait, as
/// wasmtime-wasi-http's does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Timeouts {
    /// For the connect to the server, TLS over it included, answered as
    /// `ConnectionTimeout`.
    pub connect: Option<Duration>,
    /// For the response's head once connected, answered as
    /// `ConnectionReadTimeout`.
    pub first_byte: Option<Duration>,
    /// For each wait for the body's next part, failing the body's read as
    /// `ETIMEDOUT`.
    pub between_bytes: Option<Duration>,
}

/// How long a wait the request sets no timeout for lasts, as
/// wasmtime-wasi-http's `default_send_request` bounds each, so a server that
/// never answers ends the wait even where the run itself has no deadline.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);

/// The bound a wait takes from its timeout, `DEFAULT_TIMEOUT` where none is
/// set.
fn bound(timeout: Option<Duration>) -> Duration {
    timeout.unwrap_or(DEFAULT_TIMEOUT)
}

impl OutgoingRequest {
    pub fn new(method: impl Into<String>, scheme: Scheme, authority: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            scheme,
            authority: authority.into(),
            path_with_query: "/".to_string(),
            headers: Vec::new(),
            body: RequestBody::from_bytes(&[]),
            timeouts: Timeouts::default(),
            credentials: Vec::new(),
        }
    }
}

/// The body a guest writes for a request, streamed to the seam as it is
/// written, as a pipe holds what its reader has not taken. The host holds at
/// most one socket buffer of it, so a server slow to take the body stops the
/// guest's writes and the TCP window pushes back, as wasi-http's
/// backpressure does.
pub struct RequestBody {
    pipe: Mutex<Pipe>,
    /// Writers waiting for room, as a pipe's `wr_wait`.
    wait: Arc<WaitQueueHead>,
    /// The exchange sending the body, which only the guest moves, so its
    /// writes and polls move it too.
    exchange: OnceLock<Weak<Exchange>>,
}

struct Pipe {
    buffer: BytesMut,
    /// The finished body, frozen once for the request policy to read and
    /// then sent as it is, so the policy and the send share one copy.
    frozen: Option<Bytes>,
    end: BodyEnd,
    /// The seam's task waiting for what is written next.
    reader: Option<Waker>,
    /// A TRACE carries no content, so a write with any is refused.
    refuses_content: bool,
}

impl Pipe {
    /// What the seam has not taken yet, frozen or not.
    fn buffered(&self) -> usize {
        self.buffer.len() + self.frozen.as_ref().map_or(0, Bytes::len)
    }
}

/// How far a request body got.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyEnd {
    Open,
    Finished,
    /// It ended without finishing, which fails its request as the code names.
    Failed(HttpError),
    /// The seam stopped taking it, as a pipe whose reader closed.
    Closed,
}

impl RequestBody {
    /// A body the guest has written nothing to yet.
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            pipe: Mutex::new(Pipe {
                buffer: BytesMut::new(),
                frozen: None,
                end: BodyEnd::Open,
                reader: None,
                refuses_content: false,
            }),
            wait: Arc::default(),
            exchange: OnceLock::new(),
        })
    }

    /// The exchange sending the body, while something holds it.
    fn exchange(&self) -> Option<Arc<Exchange>> {
        self.exchange.get()?.upgrade()
    }

    /// When a wait to write the body ends by itself, as its request's connect
    /// or head is due.
    pub fn deadline(&self) -> Option<Instant> {
        self.exchange()?.sending_deadline()
    }

    /// A body already finished with `bytes`, as a request built whole sends.
    pub(crate) fn from_bytes(bytes: &[u8]) -> Arc<Self> {
        let body = Self::new();
        {
            let mut pipe = body.pipe();
            pipe.buffer.extend_from_slice(bytes);
            pipe.end = BodyEnd::Finished;
        }
        body
    }

    fn pipe(&self) -> MutexGuard<'_, Pipe> {
        self.pipe.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Allocate the file the guest writes the body through as `cred`, as
    /// `anon_inode_getfile` does; it polls writable while the buffer has room.
    pub fn alloc_file(self: &Arc<Self>, cred: &Arc<Cred>) -> File {
        let how = OpenHow {
            write: true,
            ..OpenHow::default()
        };
        anon_inode_getfile(Box::new(RequestBodyFile(self.clone())), &how, cred)
    }

    /// How many bytes a write takes now: what the buffer has left.
    pub fn room(&self) -> usize {
        MAX_SOCKET_BUFFER.saturating_sub(self.pipe().buffered())
    }

    /// Whether everything written has left for the host, so a flush is done,
    /// or its request is over and nothing takes the rest.
    pub fn is_drained(&self) -> bool {
        self.pipe().buffered() == 0
            && self
                .exchange()
                .is_none_or(|exchange| !exchange.is_sending())
    }

    /// Append what of `buf` the buffer has room for: `EAGAIN` while it has
    /// none, and `EPIPE` once the body ended or for a TRACE's content.
    fn write(&self, buf: &[u8]) -> Result<usize, Errno> {
        let mut pipe = self.pipe();
        if pipe.end != BodyEnd::Open || (pipe.refuses_content && !buf.is_empty()) {
            return Err(Errno::BrokenPipe);
        }
        let take = buf.len().min(MAX_SOCKET_BUFFER - pipe.buffered());
        if take == 0 && !buf.is_empty() {
            return Err(Errno::WouldBlock);
        }
        pipe.buffer.extend_from_slice(&buf[..take]);
        let reader = pipe.reader.take();
        drop(pipe);
        if let Some(reader) = reader {
            reader.wake();
        }
        if let Some(exchange) = self.exchange() {
            exchange.poll_sending();
        }
        Ok(take)
    }

    /// End the body, so the seam sends what is left and finishes the request.
    pub fn finish(&self) {
        self.end(BodyEnd::Finished);
    }

    /// End the body unfinished, which fails its request with `code`.
    pub fn fail(&self, code: HttpError) {
        self.end(BodyEnd::Failed(code));
    }

    /// Let go of a body nothing will send any more: what the guest wrote is
    /// freed, a flush waiting on it is done, and a later write answers
    /// `EPIPE`.
    pub fn close(&self) {
        self.end(BodyEnd::Closed);
    }

    fn end(&self, end: BodyEnd) {
        let mut pipe = self.pipe();
        if end == BodyEnd::Closed {
            pipe.buffer = BytesMut::new();
            pipe.frozen = None;
        }
        if pipe.end != BodyEnd::Open {
            return;
        }
        pipe.end = end;
        let reader = pipe.reader.take();
        drop(pipe);
        if let Some(reader) = reader {
            reader.wake();
        }
        self.wait.wake_up();
    }

    /// Whether the guest finished the body before it was sent.
    fn is_finished(&self) -> bool {
        self.pipe().end == BodyEnd::Finished
    }

    /// The whole body, when the guest finished it and the seam took none of
    /// it yet, so it is at most one socket buffer. It is frozen once and
    /// shared, so a policy reads it after the lock is let go and the seam
    /// sends the same bytes.
    pub(crate) fn finished_bytes(&self) -> Option<Bytes> {
        let mut pipe = self.pipe();
        if pipe.end != BodyEnd::Finished {
            return None;
        }
        if pipe.frozen.is_none() {
            pipe.frozen = Some(pipe.buffer.split().freeze());
        }
        pipe.frozen.clone()
    }

    /// Whether the guest wrote content the seam has not taken, as a request
    /// policy judges before anything is sent.
    pub(crate) fn has_content(&self) -> bool {
        self.pipe().buffered() != 0
    }

    /// Refuse any content written from now on, as a TRACE carries none.
    pub(crate) fn refuse_content(&self) {
        self.pipe().refuses_content = true;
    }

    /// The next part of the body for the seam, waking writers the room it
    /// frees.
    fn poll_part(&self, cx: &mut Context<'_>) -> Poll<Option<Result<Bytes, BodyFailure>>> {
        let mut pipe = self.pipe();
        let frozen = pipe.frozen.take().filter(|part| !part.is_empty());
        if let Some(part) =
            frozen.or_else(|| (!pipe.buffer.is_empty()).then(|| pipe.buffer.split().freeze()))
        {
            drop(pipe);
            self.wait.wake_up();
            return Poll::Ready(Some(Ok(part)));
        }
        match pipe.end {
            BodyEnd::Finished | BodyEnd::Closed => Poll::Ready(None),
            BodyEnd::Failed(code) => Poll::Ready(Some(Err(BodyFailure(code)))),
            BodyEnd::Open => {
                pipe.reader = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl std::fmt::Debug for RequestBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestBody")
            .field("buffered", &self.pipe().buffered())
            .finish_non_exhaustive()
    }
}

/// A body is one stream, the same only as itself.
impl PartialEq for RequestBody {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for RequestBody {}

/// Why a request body ended unfinished, carried through hyper to the
/// exchange it fails.
#[derive(Debug)]
struct BodyFailure(HttpError);

impl std::fmt::Display for BodyFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the request body ended unfinished")
    }
}

impl std::error::Error for BodyFailure {}

/// A request body as hyper sends it, one part at a time.
struct StreamedBody(Arc<RequestBody>);

/// A request that ends before its body does leaves nothing to take the rest,
/// so a writer waiting for room wakes to `EPIPE`.
impl Drop for StreamedBody {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl Body for StreamedBody {
    type Data = Bytes;
    type Error = BodyFailure;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, BodyFailure>>> {
        self.0
            .poll_part(cx)
            .map(|part| part.map(|part| part.map(http_body::Frame::data)))
    }

    fn is_end_stream(&self) -> bool {
        let pipe = self.0.pipe();
        pipe.end == BodyEnd::Finished && pipe.buffered() == 0
    }

    /// Exact once the guest finished the body, so hyper frames it by its
    /// length, as CRuby's Net::HTTP does; chunked while it still streams.
    fn size_hint(&self) -> http_body::SizeHint {
        let pipe = self.0.pipe();
        match pipe.end {
            BodyEnd::Finished => http_body::SizeHint::with_exact(pipe.buffered() as u64),
            BodyEnd::Open | BodyEnd::Failed(_) | BodyEnd::Closed => http_body::SizeHint::default(),
        }
    }
}

/// What answers for a request body's file.
struct RequestBodyFile(Arc<RequestBody>);

impl FileOperations for RequestBodyFile {
    fn write_iter(&mut self, _iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        self.0.write(buf)
    }

    /// A wait on the body sleeps on the exchange too, whose socket's wake
    /// moves the seam on to take what is written. It stands on the queue
    /// before it moves the exchange, as the response's file does, so a wake
    /// the move leaves for later reaches it.
    fn poll(&self, _mode: FMode, mut table: Option<&mut PollTable>) -> PollMask {
        if let Some(exchange) = self.0.exchange() {
            poll_wait(&exchange.wait, table.as_deref_mut());
            exchange.poll_sending();
        }
        poll_wait(&self.0.wait, table);
        let pipe = self.0.pipe();
        if pipe.end != BodyEnd::Open || pipe.buffered() < MAX_SOCKET_BUFFER {
            PollMask::OUT
        } else {
            PollMask::default()
        }
    }

    fn is_stream(&self) -> bool {
        true
    }
}

/// Why a request has no response, as WASI's `wasi:http` error codes name each
/// a client may meet; none carries host text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HttpError {
    /// No entry lets the guest send it.
    Denied,
    /// The authority's name has no address, or no local address could be
    /// assigned to reach it, as wasmtime-wasi-http reads EADDRNOTAVAIL.
    DnsError,
    /// No route reaches the authority's address.
    DestinationUnavailable,
    /// The authority refused the connection.
    ConnectionRefused,
    /// The connection did not open in time.
    ConnectionTimeout,
    /// The response's head did not arrive in time.
    ConnectionReadTimeout,
    /// The connection was cut before the response ended, or closed before it
    /// began.
    ConnectionTerminated,
    /// The response's body ended short of what it said it holds.
    ResponseIncomplete,
    /// The response was not one HTTP can read.
    ProtocolError,
    /// The request cannot start now, as a full cap leaves it.
    ConnectionLimitReached,
    /// The server's certificate is not one the host's store trusts.
    TlsCertificate,
    /// The server ended TLS with the alert of this id.
    TlsAlertReceived(u8),
    /// TLS could not be agreed with the server, or failed once it was.
    TlsProtocol,
    /// The seam failed in a way no other code names.
    Internal,
}

/// A response's head: its status and headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResponseHead {
    pub status: u16,
    pub headers: Vec<(String, Vec<u8>)>,
}

/// A response's body as the seam streams it.
pub type ResponseBody = UnsyncBoxBody<Bytes, HttpError>;

/// What the outbound seam answers: the head, the body to read, and the
/// connection both the body and what is left of the request need driven, as
/// wasmtime-wasi-http keeps its worker beside the response.
pub struct Response {
    pub head: ResponseHead,
    pub body: ResponseBody,
    connection: Connection,
}

/// What the outbound seam's send runs as, polled by the thread that waits
/// for the response.
pub type ResponseFuture = Pin<Box<dyn Future<Output = Result<Response, HttpError>> + Send>>;

/// The HTTP sender, as wasmtime's `send_request`. It dials only through the
/// connector it is handed, so every rule judges where it goes; one dialing
/// any other way would skip them, so no Host App hands one in. The guest's
/// thread polls the future between its other waits, so it must never block.
pub(crate) trait Outbound: Send + Sync {
    /// Send `request` through `connector`.
    fn send_request(&self, request: OutgoingRequest, connector: Connector) -> ResponseFuture;
}

/// What a timeout ends: the request, failed as the error names, or the body's
/// next read.
#[derive(Clone, Copy)]
enum Expiry {
    Fail(HttpError),
    Body,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Sending,
    Answered(ResponseHead),
    Failed(HttpError),
}

struct State {
    phase: Phase,
    /// The body the guest reads, never past one socket buffer.
    body: SkBuffHead,
    /// The frame read from the seam that waits for room in the body, copied
    /// out so the seam's own buffer goes free at once.
    frame: Option<Vec<u8>>,
    body_ended: bool,
    /// How the body was cut short.
    body_failed: Option<HttpError>,
    /// The body waited past its timeout for its next part.
    body_timed_out: bool,
    /// When a read or a wait first found the body holding nothing, `None`
    /// while no guest waits for its next part.
    awaiting_since: Option<Instant>,
    /// The task waiting for room in the body's buffer.
    filler: Option<Waker>,
    /// The `net:http_request` span a recorded run traces it in, closed as
    /// the guest lets the exchange go.
    span: Option<Span>,
}

impl State {
    /// Move to `phase`, recording on the span what it settled, so a span
    /// the run closes first still carries the status or the failure.
    fn settle(&mut self, phase: Phase) {
        self.phase = phase;
        if let (Some(span), Some(outcome)) = (&self.span, outcome_of(&self.phase)) {
            span.record(&[outcome]);
        }
    }

    /// Whether the body holds nothing yet and may still bring a part: it
    /// neither ended, failed, nor waited past its timeout.
    fn is_awaiting_body(&self) -> bool {
        self.body.is_empty()
            && !self.body_ended
            && self.body_failed.is_none()
            && !self.body_timed_out
    }

    /// Start the wait for the body's next part, unless it holds one or a wait
    /// began already. The timeout between parts bounds a guest that waits, as
    /// CRuby's `read_timeout` bounds each read, never one busy elsewhere.
    fn start_body_wait(&mut self) {
        if matches!(self.phase, Phase::Answered(_)) && self.is_awaiting_body() {
            self.awaiting_since.get_or_insert_with(Instant::now);
        }
    }
}

/// One request in flight, then its response: the head once it arrives, and
/// the body as the task reads it.
pub struct Exchange {
    state: Arc<Mutex<State>>,
    wait: Arc<WaitQueueHead>,
    task: Mutex<Option<Arc<Task>>>,
    /// The request's charge to its Sandbox's cap and the process's.
    charge: Mutex<Option<Arc<ConnectionCharge>>>,
    timeouts: Timeouts,
    started_at: Instant,
    /// When the connector's connect opened, which starts the wait for the
    /// head.
    connected_at: Arc<OnceLock<Instant>>,
    /// Whether the connection holds bytes the host has not taken.
    unsent: Arc<AtomicBool>,
}

impl Exchange {
    /// Send `request` through `seam` on the asking thread, dialing through the
    /// connector `connector_for` makes with the request's charge; it counts
    /// against `open_connections` and the process until
    /// released and its connection closed, and a full count answers
    /// `ConnectionLimitReached`.
    pub(crate) fn start(
        seam: &dyn Outbound,
        request: OutgoingRequest,
        connector_for: impl FnOnce(Arc<ConnectionCharge>) -> Result<Connector, HttpError>,
        open_connections: &Arc<OpenConnections>,
    ) -> Result<Arc<Self>, HttpError> {
        let charge =
            Arc::new(try_charge(open_connections).ok_or(HttpError::ConnectionLimitReached)?);
        let mut connector = connector_for(charge.clone())?;
        let charge = Some(charge);
        let exchange = Arc::new(Self {
            state: Arc::new(Mutex::new(State {
                phase: Phase::Sending,
                body: SkBuffHead::default(),
                frame: None,
                body_ended: false,
                body_failed: None,
                body_timed_out: false,
                awaiting_since: None,
                filler: None,
                span: None,
            })),
            wait: Arc::default(),
            task: Mutex::new(None),
            charge: Mutex::new(charge),
            timeouts: request.timeouts,
            started_at: Instant::now(),
            connected_at: connector.connected_at.clone(),
            unsent: connector.unsent.clone(),
        });
        // The task holds what it answers into, never the exchange, so the
        // exchange's last hold, which cancels the task, is never the task's.
        let (state, wait) = (exchange.state.clone(), exchange.wait.clone());
        connector.wait = Some(wait.clone());
        let budget = connector.poll_budget.clone();
        let _ = request.body.exchange.set(Arc::downgrade(&exchange));
        // The body closes with the task however it ends, since a request that
        // failed before its connection opened never streamed it.
        let streamed = StreamedBody(request.body.clone());
        let response = seam.send_request(request, connector);
        let work = async move {
            let _streamed = streamed;
            match response.await {
                Ok(response) => {
                    {
                        let mut state = lock(&state);
                        // A head arriving past its timeout finds the exchange
                        // failed already.
                        if state.phase != Phase::Sending {
                            return;
                        }
                        state.settle(Phase::Answered(response.head));
                    }
                    wait.wake_up();
                    let mut connection = response.connection;
                    fill_body(&state, &wait, response.body, &mut connection).await;
                    // A response may end before its request does, whose rest
                    // the connection still sends.
                    poll_fn(|cx| connection.poll_closed(cx)).await;
                }
                Err(err) => {
                    lock(&state).settle(Phase::Failed(err));
                    wait.wake_up();
                }
            }
        };
        let task = Arc::new(Task::spending(work, exchange.wait.clone(), budget));
        *exchange.task.lock().unwrap_or_else(PoisonError::into_inner) = Some(task);
        exchange.poll_task();
        Ok(exchange)
    }

    /// The exchange's state, its request moved as far as it goes and any
    /// timeout that passed having ended its wait, as a timeout read on its
    /// next look rather than by a timer.
    fn state(&self) -> MutexGuard<'_, State> {
        self.poll_task();
        self.cancel_expired(lock(&self.state))
    }

    /// The exchange's state as a guest looks for its body's next part, which
    /// it waits for from its first look that finds none.
    fn body_state(&self) -> MutexGuard<'_, State> {
        self.poll_task();
        let mut state = lock(&self.state);
        state.start_body_wait();
        self.cancel_expired(state)
    }

    /// End a wait past its timeout and let go of the task with it, handing
    /// `state` back.
    fn cancel_expired<'a>(&'a self, mut state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        if self.expire(&mut state) {
            drop(state);
            self.cancel_task();
            state = lock(&self.state);
        }
        state
    }

    /// Move the request on, on the thread that looks at the exchange, as its
    /// guest waits on or reads it; the task is let go of before it is polled,
    /// so a cancel never waits on this lock.
    fn poll_task(&self) {
        let task = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(task) = task {
            task.poll();
        }
    }

    /// Move the request on for a guest writing its body, whose connect or head
    /// may be past its timeout. The timeout between the response's parts is
    /// left to a guest reading them, as wasmtime-wasi-http's is.
    fn poll_sending(&self) {
        self.poll_task();
        let expired = {
            let mut state = lock(&self.state);
            state.phase == Phase::Sending && self.expire(&mut state)
        };
        if expired {
            self.cancel_task();
        }
    }

    /// Whether the task still has the connection send what it holds.
    fn is_sending(&self) -> bool {
        let running = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|task| !task.is_ended());
        running && self.unsent.load(Ordering::Acquire)
    }

    /// The deadline of the connect or the head, `None` once the head arrived.
    fn sending_deadline(&self) -> Option<Instant> {
        let state = lock(&self.state);
        if state.phase != Phase::Sending {
            return None;
        }
        self.deadline_of(&state).map(|(at, _)| at)
    }

    /// Drop the task sending the request, with the connection it holds.
    fn cancel_task(&self) {
        let task = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(task) = task {
            task.cancel();
        }
    }

    /// The soonest a timeout ends the caller's wait: the connect until it
    /// finishes, then the head, then the body's next part, whose wait starts
    /// here unless a read started it; `None` while nothing is awaited.
    pub fn deadline(&self) -> Option<Instant> {
        let mut state = lock(&self.state);
        state.start_body_wait();
        self.deadline_of(&state).map(|(at, _)| at)
    }

    fn deadline_of(&self, state: &State) -> Option<(Instant, Expiry)> {
        match state.phase {
            Phase::Sending => match self.connected_at.get() {
                None => Some((
                    self.started_at + bound(self.timeouts.connect),
                    Expiry::Fail(HttpError::ConnectionTimeout),
                )),
                Some(at) => Some((
                    *at + bound(self.timeouts.first_byte),
                    Expiry::Fail(HttpError::ConnectionReadTimeout),
                )),
            },
            Phase::Answered(_) if state.is_awaiting_body() => {
                let after = bound(self.timeouts.between_bytes);
                state.awaiting_since.map(|at| (at + after, Expiry::Body))
            }
            Phase::Answered(_) | Phase::Failed(_) => None,
        }
    }

    /// End the wait under way once its timeout passed, answering whether it
    /// did, so the task sending the request can be let go.
    fn expire(&self, state: &mut State) -> bool {
        let Some((at, expiry)) = self.deadline_of(state) else {
            return false;
        };
        if Instant::now() < at {
            return false;
        }
        match expiry {
            Expiry::Fail(err) => state.settle(Phase::Failed(err)),
            Expiry::Body => state.body_timed_out = true,
        }
        true
    }

    /// The response's head, or why it has none; `None` while the request is
    /// under way.
    pub fn response(&self) -> Option<Result<ResponseHead, HttpError>> {
        match &self.state().phase {
            Phase::Sending => None,
            Phase::Answered(head) => Some(Ok(head.clone())),
            Phase::Failed(err) => Some(Err(*err)),
        }
    }

    /// Allocate the file a poll finds readable once the response's head
    /// arrives or the request fails, as `anon_inode_getfile` does.
    pub fn alloc_response_file(self: &Arc<Self>, cred: &Arc<Cred>) -> File {
        let how = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        anon_inode_getfile(Box::new(ResponseFile(self.clone())), &how, cred)
    }

    /// Allocate the file the response's body reads from, as
    /// `anon_inode_getfile` does.
    pub fn alloc_body_file(self: &Arc<Self>, cred: &Arc<Cred>) -> File {
        let how = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        anon_inode_getfile(Box::new(BodyFile(self.clone())), &how, cred)
    }

    /// Read what the body holds into `buf`: zero at its end, `WouldBlock`
    /// while it holds nothing yet, `ProtocolError` for a body that ended short,
    /// `IllegalSequence` for one that breaks its own framing,
    /// `BadMessage` for one TLS failed inside, `ConnectionReset` for one whose
    /// connection was cut, and `TimedOut` once its next part waited past its
    /// timeout.
    fn read(&self, buf: &mut [u8]) -> Result<usize, Errno> {
        let mut state = self.body_state();
        if state.body.is_empty() {
            return match (state.body_ended, state.body_failed, state.body_timed_out) {
                (_, Some(HttpError::ResponseIncomplete), _) => Err(Errno::ProtocolError),
                (_, Some(HttpError::ProtocolError), _) => Err(Errno::IllegalSequence),
                (
                    _,
                    Some(
                        HttpError::TlsProtocol
                        | HttpError::TlsAlertReceived(_)
                        | HttpError::TlsCertificate,
                    ),
                    _,
                ) => Err(Errno::BadMessage),
                (_, Some(_), _) => Err(Errno::ConnectionReset),
                (_, _, true) => Err(Errno::TimedOut),
                (true, _, _) => Ok(0),
                _ => Err(Errno::WouldBlock),
            };
        }
        let n = state.body.read_into(buf);
        let filler = state.filler.take();
        drop(state);
        if let Some(filler) = filler {
            filler.wake();
        }
        Ok(n)
    }

    /// Let the exchange go, dropping its task with the connection it holds
    /// and the body's buffer. The head stays readable while the guest keeps
    /// the exchange.
    pub fn release(&self) {
        self.cancel_task();
        let mut state = lock(&self.state);
        state.body.purge();
        state.frame = None;
        let outcome = outcome_of(&state.phase);
        let span = state.span.take();
        drop(state);
        *self.charge.lock().unwrap_or_else(PoisonError::into_inner) = None;
        if let Some(span) = span {
            span.exit(outcome.as_slice());
        }
    }

    /// Have the exchange close `span` as the guest lets it go.
    pub(crate) fn trace(&self, span: Span) {
        let mut state = lock(&self.state);
        if let Some(outcome) = outcome_of(&state.phase) {
            span.record(&[outcome]);
        }
        state.span = Some(span);
    }
}

/// What a span's exit says `phase` settled: the response's status, or the
/// failure as its exception; `None` while the request is being sent.
fn outcome_of(phase: &Phase) -> Option<(Key, TraceValue)> {
    match phase {
        Phase::Answered(head) => Some((
            Key::Borrowed("status"),
            TraceValue::Integer(head.status.into()),
        )),
        Phase::Failed(error) => Some((EXCEPTION, TraceValue::http_exception(*error))),
        Phase::Sending => None,
    }
}

/// The last hold on an exchange lets it go, as the last `fput` of a socket's
/// file releases it, so no exchange outlives what the guest holds of it.
impl Drop for Exchange {
    fn drop(&mut self) {
        self.release();
    }
}

/// What answers for the file an exchange's response is awaited on.
struct ResponseFile(Arc<Exchange>);

impl FileOperations for ResponseFile {
    fn poll(&self, _mode: FMode, table: Option<&mut PollTable>) -> PollMask {
        poll_wait(&self.0.wait, table);
        match self.0.state().phase {
            Phase::Sending => PollMask::default(),
            Phase::Answered(_) | Phase::Failed(_) => PollMask::IN,
        }
    }

    fn is_stream(&self) -> bool {
        true
    }
}

/// What answers for the file an exchange's body is read from.
struct BodyFile(Arc<Exchange>);

impl FileOperations for BodyFile {
    fn read_iter(&mut self, _iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        self.0.read(buf)
    }

    fn poll(&self, _mode: FMode, table: Option<&mut PollTable>) -> PollMask {
        poll_wait(&self.0.wait, table);
        let state = self.0.body_state();
        let settled = !matches!(state.phase, Phase::Sending);
        if settled && !state.is_awaiting_body() {
            PollMask::IN
        } else {
            PollMask::default()
        }
    }

    fn is_stream(&self) -> bool {
        true
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Move `body` into the exchange's buffer frame by frame, never past one
/// socket buffer, until the body ends or fails, or the exchange lets the task
/// go. A frame is copied out of the seam as it is read, then waits until the
/// body has room for it whole, or goes in at once while the body is empty;
/// the task takes no further frame while one waits. `connection` is driven
/// through either wait, so a request still being sent goes on.
async fn fill_body(
    state: &Mutex<State>,
    wait: &WaitQueueHead,
    mut body: ResponseBody,
    connection: &mut Connection,
) {
    loop {
        let moved = poll_fn(|cx| {
            {
                let mut state = lock(state);
                let Some(frame) = state.frame.take() else {
                    return Poll::Ready(false);
                };
                if state.body.len() + frame.len() <= MAX_SOCKET_BUFFER || state.body.is_empty() {
                    state.body.push_buffer(frame);
                    state.awaiting_since = None;
                    return Poll::Ready(true);
                }
                state.frame = Some(frame);
                state.filler = Some(cx.waker().clone());
            }
            connection.drive(cx);
            Poll::Pending
        })
        .await;
        if moved {
            wait.wake_up();
            continue;
        }
        let part = poll_fn(|cx| connection.poll_until(cx, |cx| Pin::new(&mut body).poll_frame(cx)));
        match part.await {
            Some(Ok(frame)) => {
                let Ok(data) = frame.into_data() else {
                    continue;
                };
                let mut state = lock(state);
                state.frame = Some(data.to_vec()).filter(|frame| !frame.is_empty());
                continue;
            }
            Some(Err(err)) => lock(state).body_failed = Some(err),
            None => lock(state).body_ended = true,
        }
        wait.wake_up();
        return;
    }
}

/// The outbound seam: hyper's HTTP/1 client, with no redirect, proxy, or
/// decompression, every connection opened by kobako's connector and TLS ended
/// on the host. It holds its own TLS configuration, so its sessions end with
/// the Invocation that holds it.
pub struct HyperOutbound {
    tls: Option<Arc<rustls::ClientConfig>>,
}

impl HyperOutbound {
    /// The seam for HTTPS dialed through `stack`, trusting the roots of the
    /// host the connection passes.
    pub(crate) fn through(stack: &dyn Stack) -> Self {
        Self {
            tls: tls_through(stack),
        }
    }
}

impl Outbound for HyperOutbound {
    fn send_request(&self, request: OutgoingRequest, connector: Connector) -> ResponseFuture {
        let tls = match request.scheme {
            Scheme::Http => None,
            Scheme::Https => match self.tls.clone() {
                Some(config) => Some(config),
                None => return Box::pin(async { Err(HttpError::TlsProtocol) }),
            },
        };
        let secrets = request
            .credentials
            .iter()
            .map(|(_, secret)| secret.clone())
            .collect::<Vec<_>>();
        Box::pin(async move {
            let http = to_hyper_request(request)?;
            let write_closed = connector.write_closed.clone();
            let connection = connector.dial().await?;
            let response = match tls {
                None => {
                    connector.finish_connect();
                    send_over(connection, http, write_closed).await
                }
                Some(config) => {
                    let name = rustls::pki_types::ServerName::try_from(connector.authority().0)
                        .map_err(|_| HttpError::ProtocolError)?;
                    let session = tokio_rustls::TlsConnector::from(config)
                        .connect(name, connection)
                        .await
                        .map_err(|err| HttpError::from_tls(&err))?;
                    connector.finish_connect();
                    send_over(session, http, write_closed).await
                }
            };
            response.map(|response| without_secrets(response, &secrets))
        })
    }
}

/// `response` with every header whose value holds one of `secrets` whole
/// removed, so a server echoing a request's headers hands the guest none. A
/// header holding only part of one passes, and the body goes as sent.
fn without_secrets(mut response: Response, secrets: &[Secret]) -> Response {
    let holds = |value: &[u8], secret: &[u8]| {
        !secret.is_empty() && value.windows(secret.len()).any(|window| window == secret)
    };
    response
        .head
        .headers
        .retain(|(_, value)| !secrets.iter().any(|secret| holds(value, secret.expose())));
    response
}

/// `request` as hyper sends it: the path with its query as the target, a
/// `host` header naming the authority, the `close` option, each header the
/// guest sent under a name no credential sets, and each credential's header.
/// The seam reuses no connection, and says so as RFC 9112 § 9.3 asks, so a
/// server runs nothing a body hid behind the request the rules judged.
fn to_hyper_request(request: OutgoingRequest) -> Result<hyper::Request<StreamedBody>, HttpError> {
    let mut builder = hyper::Request::builder()
        .method(request.method.as_str())
        .uri(request.path_with_query.as_str())
        .header("host", request.authority.as_str())
        .header("connection", "close");
    let set_by_credential = |name: &str| {
        request
            .credentials
            .iter()
            .any(|(set, _)| set.eq_ignore_ascii_case(name))
    };
    for (name, value) in &request.headers {
        if !set_by_credential(name) {
            builder = builder.header(name.as_str(), value.as_slice());
        }
    }
    for (name, secret) in &request.credentials {
        builder = builder.header(name.as_str(), secret.expose());
    }
    let body = StreamedBody(request.body);
    if !body.0.is_finished() {
        // A body still streaming is chunked whatever the method, so hyper never
        // takes a GET's for empty and leaves what the guest writes unsent.
        builder = builder.header("transfer-encoding", "chunked");
    } else if body.is_end_stream() && gives_content_meaning(&request.method) {
        // hyper declares no length for an empty body, and a server may answer
        // 411 to a request that leaves it out.
        builder = builder.header("content-length", "0");
    }
    builder.body(body).map_err(|_| HttpError::ProtocolError)
}

/// Whether `method` defines a meaning for a request's content, so RFC 9110
/// § 8.6 has the length declared even when it is 0, as CRuby's Net::HTTP does.
fn gives_content_meaning(method: &str) -> bool {
    matches!(method, "POST" | "PUT" | "PATCH")
}

/// Send `request` over `stream` as HTTP/1, driving the connection beside it,
/// and answer its response with the connection, which sends what is left of
/// the request and reads the body as it is driven on. `write_closed` tells
/// once `stream` takes no more writes.
async fn send_over<T, B>(
    stream: T,
    request: hyper::Request<B>,
    write_closed: Arc<AtomicBool>,
) -> Result<Response, HttpError>
where
    T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let eof = Arc::new(Eof::default());
    let io = HyperIo {
        stream,
        eof: eof.clone(),
        pending_eof: None,
        write_closed,
    };
    let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
        .max_buf_size(MAX_READ_BUFFER)
        // RFC 9112 § 5.2 has a user agent read a folded value, and CRuby's
        // Net::HTTP reads both. One connection carries one exchange, so no
        // other response is framed by how these are read.
        .allow_obsolete_multiline_headers_in_responses(true)
        .allow_spaces_after_header_name_in_responses(true)
        .handshake(io)
        .await
        .map_err(|err| HttpError::from_hyper(&err))?;
    let failure = Arc::new(OnceLock::new());
    let failed = failure.clone();
    let mut connection = Connection {
        task: Some(Box::pin(async move {
            if let Err(err) = connection.await
                && let Some(code) = HttpError::from_connection_under(&err)
            {
                let _ = failed.set(code);
            }
        })),
        eof,
    };
    let mut response = Box::pin(sender.send_request(request));
    let response = poll_fn(|cx| connection.poll_until(cx, |cx| response.as_mut().poll(cx)))
        .await
        .map_err(|err| HttpError::from_hyper(&err))?;
    let head = ResponseHead {
        status: response.status().as_u16(),
        headers: response
            .headers()
            .iter()
            .map(|(name, value)| (name.as_str().to_string(), value.as_bytes().to_vec()))
            .collect(),
    };
    let body = response
        .into_body()
        .map_err(move |err| HttpError::from_body(&err, failure.get()))
        .boxed_unsync();
    Ok(Response {
        head,
        body,
        connection,
    })
}

/// The connection an exchange runs over, driven by whoever waits on a part of
/// the response.
#[derive(Default)]
struct Connection {
    /// The connection's own future, until it ends.
    task: Option<Pin<Box<dyn Future<Output = ()> + Send>>>,
    eof: Arc<Eof>,
}

/// The end of what the server sends. hyper gives the rest of a request up at
/// it, where RFC 9112 § 9.6 lets a server close its own side and read on, so
/// hyper is told of it only once the response needs it.
#[derive(Default)]
struct Eof {
    /// The server's side ended.
    seen: AtomicBool,
    /// A part of the response is missing without it.
    needed: AtomicBool,
}

impl Connection {
    fn drive(&mut self, cx: &mut Context<'_>) {
        if let Some(task) = self.task.as_mut()
            && task.as_mut().poll(cx).is_ready()
        {
            self.task = None;
        }
    }

    /// Ready once the connection closed, driven on until it does.
    fn poll_closed(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        self.drive(cx);
        match self.task {
            Some(_) => Poll::Pending,
            None => Poll::Ready(()),
        }
    }

    /// The part of the response `poll` waits for, the connection driven
    /// beside it until that is ready. One still missing once all the server
    /// sent was read is bounded or cut short by the server's end, so hyper is
    /// told of it.
    fn poll_until<P>(
        &mut self,
        cx: &mut Context<'_>,
        mut poll: impl FnMut(&mut Context<'_>) -> Poll<P>,
    ) -> Poll<P> {
        self.drive(cx);
        let part = poll(cx);
        if part.is_ready() || !self.eof.seen.load(Ordering::Acquire) {
            return part;
        }
        // hyper hands over what it buffered only once a poll asked for it.
        self.drive(cx);
        let part = poll(cx);
        if part.is_ready() || self.eof.needed.swap(true, Ordering::AcqRel) {
            return part;
        }
        self.drive(cx);
        poll(cx)
    }
}

/// TLS whose server closed with no closure alert before it, carried through
/// hyper, whose own error for a response cut short has the same kind.
#[derive(Debug)]
struct MissingCloseNotify;

impl std::fmt::Display for MissingCloseNotify {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the server closed TLS without a closure alert")
    }
}

impl std::error::Error for MissingCloseNotify {}

/// A connection, plain or under TLS, as hyper reads and writes it.
struct HyperIo<T: AsyncWrite + Unpin> {
    stream: T,
    eof: Arc<Eof>,
    /// How the server's side ended, until hyper is told: TLS answers a close
    /// with no closure alert before it as an `UnexpectedEof`.
    pending_eof: Option<io::Result<()>>,
    /// Whether `stream` takes no more writes, so its end ends the request
    /// too.
    write_closed: Arc<AtomicBool>,
}

impl<T: AsyncWrite + Unpin> HyperIo<T> {
    /// Whether hyper is to be told the server's side ended.
    fn should_report_eof(&self) -> bool {
        self.eof.needed.load(Ordering::Acquire) || self.write_closed.load(Ordering::Acquire)
    }
}

/// A connection let go shuts down first, however far its exchange got, so TLS
/// sends the closure alert RFC 8446 § 6.1 asks before a close. It waits for
/// no answer, as CRuby's `SSLSocket#sysclose` waits for none.
impl<T: AsyncWrite + Unpin> Drop for HyperIo<T> {
    fn drop(&mut self) {
        let mut cx = Context::from_waker(Waker::noop());
        let _ = Pin::new(&mut self.stream).poll_shutdown(&mut cx);
    }
}

impl<T: AsyncRead + AsyncWrite + Unpin> hyper::rt::Read for HyperIo<T> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut buf: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.pending_eof.is_none() {
            // SAFETY: `ReadBuf` only writes initialized bytes into the cursor's
            // spare capacity, and `advance` counts no more than it wrote.
            let filled = unsafe {
                let mut read = ReadBuf::uninit(buf.as_mut());
                let answer = ready!(Pin::new(&mut this.stream).poll_read(cx, &mut read));
                answer.map(|()| read.filled().len())
            };
            match filled {
                Ok(0) => this.pending_eof = Some(Ok(())),
                Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
                    this.pending_eof = Some(Err(io::Error::new(err.kind(), MissingCloseNotify)));
                }
                Ok(filled) => {
                    unsafe { buf.advance(filled) };
                    return Poll::Ready(Ok(()));
                }
                Err(err) => return Poll::Ready(Err(err)),
            }
            this.eof.seen.store(true, Ordering::Release);
        }
        if !this.should_report_eof() {
            return Poll::Pending;
        }
        Poll::Ready(this.pending_eof.take().unwrap_or(Ok(())))
    }
}

impl<T: AsyncWrite + Unpin> hyper::rt::Write for HyperIo<T> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().stream).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_shutdown(cx)
    }
}

impl HttpError {
    /// The code a failed TLS handshake answers, as wasmtime-wasi-http's
    /// `p2_error_from_tls` names each: the rustls error it carries, a
    /// connection the server ended as `connection-terminated`, and any other
    /// as `TLS-protocol-error`; a failure for want of memory is the seam's own
    /// failure.
    pub(crate) fn from_tls(err: &io::Error) -> Self {
        match err
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<rustls::Error>())
        {
            Some(rustls::Error::InvalidCertificate(_)) => return Self::TlsCertificate,
            Some(rustls::Error::AlertReceived(alert)) => {
                return Self::TlsAlertReceived(u8::from(*alert));
            }
            Some(_) => return Self::TlsProtocol,
            None => {}
        }
        if err.kind() == io::ErrorKind::UnexpectedEof {
            return Self::ConnectionTerminated;
        }
        Self::from_open_connection(&Errno::from_io_error(err)).unwrap_or(Self::TlsProtocol)
    }

    /// The code an open connection failing with `err` answers: one the peer or
    /// the Invocation's end cut as `connection-terminated`, and a failure for
    /// want of memory as the seam's own; `None` for a
    /// failure the protocol over it names.
    fn from_open_connection(err: &Errno) -> Option<Self> {
        match err {
            Errno::ConnectionReset | Errno::ConnectionAborted | Errno::BrokenPipe => {
                Some(Self::ConnectionTerminated)
            }
            Errno::OutOfMemory => Some(Self::Internal),
            _ => None,
        }
    }

    /// The code a body's stream failing with `err` answers: a part that waited
    /// past its timeout as `connection-read-timeout`, a body that ended short
    /// as `HTTP-response-incomplete`, one that breaks its own framing as
    /// `HTTP-protocol-error`, TLS failing inside it as
    /// `TLS-protocol-error`, and a connection cut under it as an open
    /// connection's failure; `None` for a failure no exchange makes.
    pub fn from_stream_failure(err: &Errno) -> Option<Self> {
        match err {
            Errno::TimedOut => Some(Self::ConnectionReadTimeout),
            Errno::ProtocolError => Some(Self::ResponseIncomplete),
            Errno::IllegalSequence => Some(Self::ProtocolError),
            Errno::BadMessage => Some(Self::TlsProtocol),
            err => Self::from_open_connection(err),
        }
    }

    /// The code a connection failing with `err` answers, as wasmtime-wasi-http
    /// names each; a failure for want of memory is the seam's own failure.
    pub(crate) fn from_errno(err: &Errno) -> Self {
        match err {
            Errno::OutOfMemory => Self::Internal,
            Errno::TimedOut => Self::ConnectionTimeout,
            Errno::HostUnreachable
            | Errno::NetworkUnreachable
            | Errno::NetworkDown
            | Errno::AddressFamilyNotSupported => Self::DestinationUnavailable,
            Errno::ConnectionReset | Errno::ConnectionAborted => Self::ConnectionTerminated,
            Errno::AddressNotAvailable => Self::DnsError,
            _ => Self::ConnectionRefused,
        }
    }

    /// The code a response's body failing with `err` answers: its connection's
    /// own failure, one that breaks its own framing as a head HTTP cannot read
    /// answers, and otherwise a body that ended short, as a server closing
    /// inside one leaves it. hyper tells a body whose connection failed as it
    /// wrote the request only that it did, so `failure` is what ended the
    /// connection.
    fn from_body(err: &hyper::Error, failure: Option<&Self>) -> Self {
        Self::from_connection_under(err)
            .or_else(|| is_malformed_body(err).then_some(Self::ProtocolError))
            .or(failure.copied())
            .unwrap_or(Self::ResponseIncomplete)
    }

    /// The code of the connection's failure `err` carries, `None` where the
    /// connection did not fail. TLS failing over it is its own failure: an end
    /// no closure alert came before may be anyone's, as RFC 8446 § 6.1 has it,
    /// so what arrived is not all the server sent.
    fn from_connection_under(err: &hyper::Error) -> Option<Self> {
        let err = std::error::Error::source(err)?.downcast_ref::<io::Error>()?;
        let carried = err.get_ref()?;
        if carried.is::<MissingCloseNotify>() {
            return Some(Self::TlsProtocol);
        }
        if carried.is::<rustls::Error>() {
            return Some(Self::from_tls(err));
        }
        let CarriedErrno(errno) = carried.downcast_ref()?;
        Self::from_open_connection(errno)
    }

    /// The code a failed exchange answers. Its connection failing under it
    /// answers as an open connection's failure does, as the TLS handshake's
    /// does, so a failure answers one code wherever in the exchange it lands.
    fn from_hyper(err: &hyper::Error) -> Self {
        if let Some(BodyFailure(code)) =
            std::error::Error::source(err).and_then(|source| source.downcast_ref::<BodyFailure>())
        {
            return *code;
        }
        if let Some(code) = Self::from_connection_under(err) {
            return code;
        }
        if err.is_parse() || err.is_parse_status() {
            Self::ProtocolError
        } else if err.is_timeout() {
            Self::ConnectionTimeout
        } else if err.is_incomplete_message() || err.is_closed() || err.is_canceled() {
            Self::ConnectionTerminated
        } else {
            Self::Internal
        }
    }
}

/// Whether `err` is a body's chunks not being what HTTP frames one in, which
/// hyper tells from a body its server cut only by the kind of `io::Error`.
fn is_malformed_body(err: &hyper::Error) -> bool {
    std::error::Error::source(err)
        .and_then(|source| source.downcast_ref::<io::Error>())
        .is_some_and(|err| {
            matches!(
                err.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData
            )
        })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;
    use std::thread;
    use std::time::Duration;

    use std::net::SocketAddr;

    use super::super::stack::testing::{CountsDials, StallsLookups};
    use super::*;
    use crate::egress::Protocol;
    use crate::egress::{Builder, Egress, Endpoint};
    use crate::net::testing::Invocation;
    use crate::net::{HostInet, Stack};
    use crate::security::prepare_creds;

    // @behavior NW-225
    #[test]
    fn a_failed_dial_answers_the_code_its_host_error_names() {
        let dials = [
            io::ErrorKind::TimedOut,
            io::ErrorKind::ConnectionRefused,
            io::ErrorKind::ConnectionReset,
            io::ErrorKind::ConnectionAborted,
            io::ErrorKind::HostUnreachable,
            io::ErrorKind::NetworkUnreachable,
            io::ErrorKind::NetworkDown,
            io::ErrorKind::AddrNotAvailable,
        ]
        .map(|kind| HttpError::from_errno(&Errno::from_io_error(&io::Error::from(kind))));
        assert_eq!(
            dials,
            [
                HttpError::ConnectionTimeout,
                HttpError::ConnectionRefused,
                HttpError::ConnectionTerminated,
                HttpError::ConnectionTerminated,
                HttpError::DestinationUnavailable,
                HttpError::DestinationUnavailable,
                HttpError::DestinationUnavailable,
                HttpError::DnsError,
            ],
            "a dial that timed out, was refused, reset, aborted, found no route to its host or \
             network, or had no local address must answer connection-timeout, \
             connection-refused, connection-terminated twice, destination-unavailable three \
             times, and DNS-error, as wasmtime-wasi-http names each"
        );
    }

    // @behavior NW-225
    #[test]
    fn a_dial_to_a_host_down_answers_connection_refused() {
        use rustix::io::Errno as HostErrno;
        #[cfg(target_os = "linux")]
        let downs = [
            ("EHOSTDOWN", HostErrno::HOSTDOWN),
            ("ENONET", HostErrno::NONET),
        ];
        #[cfg(not(target_os = "linux"))]
        let downs = [("EHOSTDOWN", HostErrno::HOSTDOWN)];
        for (name, errno) in downs {
            let err = io::Error::from_raw_os_error(errno.raw_os_error());
            assert_eq!(
                HttpError::from_errno(&Errno::from_io_error(&err)),
                HttpError::ConnectionRefused,
                "a dial failing with {name} must answer connection-refused, as \
                 wasmtime-wasi-http answers an errno std names no kind for"
            );
        }
    }

    // @behavior NW-225
    #[test]
    fn a_failed_tls_handshake_answers_the_code_wasmtime_wasi_http_gives_it() {
        let alert = io::Error::new(
            io::ErrorKind::InvalidData,
            rustls::Error::AlertReceived(rustls::AlertDescription::HandshakeFailure),
        );
        let handshakes = [
            io::ErrorKind::UnexpectedEof,
            io::ErrorKind::ConnectionReset,
            io::ErrorKind::BrokenPipe,
            io::ErrorKind::InvalidData,
            io::ErrorKind::TimedOut,
        ]
        .map(|kind| HttpError::from_tls(&io::Error::from(kind)));
        assert_eq!(
            (handshakes, HttpError::from_tls(&alert)),
            (
                [
                    HttpError::ConnectionTerminated,
                    HttpError::ConnectionTerminated,
                    HttpError::ConnectionTerminated,
                    HttpError::TlsProtocol,
                    HttpError::TlsProtocol,
                ],
                HttpError::TlsAlertReceived(40)
            ),
            "a TLS handshake the server ended by EOF, reset, or a broken pipe must answer \
             connection-terminated, bytes TLS could not read or any other failure \
             TLS-protocol-error, and a handshake_failure alert TLS-alert-received with its id, as \
             wasmtime-wasi-http's p2_error_from_tls names each"
        );
    }

    /// A loopback server answering one request with `hello`, handing back the
    /// request line and headers it read.
    fn serve_once() -> (u16, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim_end().is_empty() {
                    break;
                }
                head.push(line.trim_end().to_string());
            }
            (&stream)
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\nx-kind: test\r\n\r\nhello")
                .unwrap();
            head
        });
        (port, server)
    }

    /// A network whose one entry holds `endpoints`.
    fn network(endpoints: Vec<Endpoint>) -> Invocation {
        let mut entry = Builder::default();
        for endpoint in endpoints {
            entry.endpoint(endpoint);
        }
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        Invocation::for_egress(
            &egress,
            Arc::new(HostInet),
            Arc::new(HyperOutbound::through(&HostInet)),
        )
    }

    /// A network whose one entry holds `endpoints`, over a host that counts
    /// each dial it is asked for, so a request sending nothing dials nothing.
    fn counting_network(endpoints: Vec<Endpoint>) -> (Invocation, Arc<CountsDials>) {
        let mut entry = Builder::default();
        for endpoint in endpoints {
            entry.endpoint(endpoint);
        }
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let stack = Arc::new(CountsDials::default());
        let outbound = Arc::new(HyperOutbound::through(&HostInet));
        (
            Invocation::for_egress(&egress, stack.clone(), outbound),
            stack,
        )
    }

    fn greeting_request(authority: &str) -> OutgoingRequest {
        let mut request = OutgoingRequest::new("GET", Scheme::Http, authority);
        request.path_with_query = "/greeting?lang=en".to_string();
        request
    }

    /// The exchange's head, then its whole body.
    fn read_response(exchange: &Exchange) -> Result<(ResponseHead, Vec<u8>), HttpError> {
        let head = settled(exchange)?;
        let mut body = Vec::new();
        let mut buf = [0; 64];
        let mut ended = None;
        crate::sched::testing::wait_until(
            "the response's body ending, so its server never closed it or its read never woke",
            || match exchange.read(&mut buf) {
                Ok(0) => {
                    ended = Some(Ok(()));
                    true
                }
                Ok(n) => {
                    body.extend_from_slice(&buf[..n]);
                    false
                }
                Err(Errno::WouldBlock) => false,
                Err(_) => {
                    ended = Some(Err(HttpError::ConnectionTerminated));
                    true
                }
            },
        );
        ended.expect("the body ended").map(|()| (head, body))
    }

    // @behavior NW-225
    #[test]
    fn a_request_to_a_name_with_no_address_answers_dns_error_undialed() {
        let mut entry = Builder::default();
        entry.endpoint(Endpoint::new("missing.test", 80).unwrap());
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        // A Mock answers a name it holds no route for with no address.
        let mock = Arc::new(crate::net::Mock::default());
        let net =
            Invocation::for_egress(&egress, mock.clone(), Arc::new(HyperOutbound { tls: None }));
        let exchange = net
            .send(&prepare_creds(&[], None), greeting_request("missing.test"))
            .expect("the endpoint admits it");
        assert_eq!(
            (read_response(&exchange).err(), mock.dialed_addresses()),
            (Some(HttpError::DnsError), Vec::new()),
            "a request to a name its resolver finds no address for must answer DNS-error, as \
             wasmtime-wasi-http answers a failed lookup, and dial nothing"
        );
    }

    #[test]
    fn an_https_request_without_trust_roots_dials_nothing() {
        let mut entry = Builder::default();
        entry.endpoint(Endpoint::new("127.0.0.1", 443).unwrap());
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let stack = Arc::new(CountsDials::default());
        let net = Invocation::for_egress(
            &egress,
            stack.clone(),
            Arc::new(HyperOutbound { tls: None }),
        );
        let cred = prepare_creds(&[], None);
        let mut request = OutgoingRequest::new("GET", Scheme::Https, "127.0.0.1:443");
        request.path_with_query = "/".to_string();
        let exchange = net.send(&cred, request).expect("the endpoint admits it");
        let answer = settled(&exchange);
        assert_eq!(
            (answer.err(), stack.dials()),
            (Some(HttpError::TlsProtocol), 0),
            "an https request through a seam with no trust roots must answer TlsProtocol before \
             dialing the host"
        );
    }

    // @behavior NW-022
    #[test]
    fn a_released_requests_upstream_still_sending_holds_its_charge() {
        // A released connection's queue only shrinks, so one still holding
        // bytes after the second request was sent held them while it was
        // sent. A try whose queue drained first proves nothing and goes again.
        let attempt = || {
            // TCP fixes a connection's window scale in its handshake and never
            // shrinks a window it offered, so only a receive buffer set before
            // listening keeps what the peer takes to a few kilobytes.
            let listener = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)
                .expect("a loopback socket");
            listener.set_recv_buffer_size(4096).unwrap();
            listener
                .bind(&SocketAddr::from(([127, 0, 0, 1], 0)).into())
                .expect("a loopback listener");
            listener.listen(1).unwrap();
            let listener = std::net::TcpListener::from(listener);
            let port = listener.local_addr().unwrap().port();
            let mut entry = Builder::default();
            entry.endpoint(Endpoint::new("127.0.0.1", port).unwrap());
            let egress = Egress::new("web", Arc::new(entry)).unwrap();
            let net = Invocation::new(
                &[&egress],
                Arc::new(HostInet),
                Arc::new(HostInet),
                Some(1),
                None,
            )
            .expect("the endpoints compile");
            let cred = prepare_creds(&[], None);
            let authority = format!("127.0.0.1:{port}");
            let mut request = OutgoingRequest::new("POST", Scheme::Http, &authority);
            request.path_with_query = "/".to_string();
            // Linux sizes a send buffer as the connection opens, from its
            // MSS, up to `tcp_wmem`'s default most of 4 MiB, so a body past
            // that always leaves bytes in the upstream's queue.
            request.body = RequestBody::from_bytes(&vec![b'b'; 8 * 1024 * 1024]);
            let exchange = net.send(&cred, request).expect("the endpoint admits it");
            // The peer accepts and never reads, so the request's bytes stay queued.
            let (peer, _) = listener.accept().expect("the listener accepts");
            // A send buffer set by hand stops growing, so once the peer's
            // window is full the host takes no more of the body.
            let upstreams = net.tcp_sockets().to_vec();
            for upstream in &upstreams {
                upstream.lock_host_send_buffer(4096);
            }
            // Each look moves the request on, as its guest's poll does.
            crate::sched::testing::wait_until(
                "the request's body queueing on its upstream",
                || {
                    exchange.response().is_some()
                        || upstreams.iter().any(|upstream| !upstream.is_drained())
                },
            );
            exchange.release();
            let while_sending = net.send(&cred, greeting_request(&authority)).err();
            let still_sending = upstreams.iter().any(|upstream| !upstream.is_drained());
            drop(peer);
            let once_closed = crate::sched::testing::holds_within_max_wait(|| {
                net.send(&cred, greeting_request(&authority)).is_ok()
            });
            still_sending.then_some((while_sending, once_closed))
        };
        assert_eq!(
            (0..5).find_map(|_| attempt()),
            Some((Some(HttpError::ConnectionLimitReached), true)),
            "a request past an open_connection_limit of 1 must answer ConnectionLimitReached \
             while a released request's connection still sends its queued body, and send once \
             that connection closed"
        );
    }

    /// A host refusing every dial, whose resolver records the thread each
    /// query starts on and never answers.
    #[derive(Default)]
    struct RecordsResolveThread(Mutex<Vec<thread::ThreadId>>);

    impl Stack for RecordsResolveThread {
        fn connect(&self, _addr: SocketAddr) -> io::Result<std::net::TcpStream> {
            Err(io::ErrorKind::ConnectionRefused.into())
        }
    }

    impl crate::net::Resolver for RecordsResolveThread {
        fn resolve(&self, _name: &str) -> crate::net::Resolving {
            self.0.lock().unwrap().push(thread::current().id());
            Box::pin(std::future::pending())
        }
    }

    // The reactor never makes the call a Resolver may block on: a request's
    // lookup starts on the thread that sends it.
    #[test]
    fn a_requests_lookup_starts_on_the_thread_that_sends_it() {
        let mut entry = Builder::default();
        entry.endpoint(Endpoint::new("api.example.com", 80).unwrap());
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let stack = Arc::new(RecordsResolveThread::default());
        let net = Invocation::new(&[&egress], stack.clone(), stack.clone(), None, None)
            .expect("the endpoints compile");
        let cred = prepare_creds(&[], None);
        let exchange = net
            .send(&cred, greeting_request("api.example.com"))
            .expect("the endpoint admits it");
        // The send polls its request once before it answers, so a lookup that
        // starts on its thread is recorded by now.
        let started_on = stack.0.lock().unwrap().clone();
        exchange.release();
        assert_eq!(
            started_on,
            vec![thread::current().id()],
            "a request's lookup must start once, on the thread that sends the request, never \
             on the reactor"
        );
    }

    // @behavior NW-085
    #[test]
    fn a_released_requests_lookup_is_cancelled_and_uncharged_at_once() {
        let (started, resolving) = std::sync::mpsc::channel();
        let mut entry = Builder::default();
        entry.endpoint(Endpoint::new("api.example.com", 80).unwrap());
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let stack = Arc::new(StallsLookups::new(started));
        let net = Invocation::new(&[&egress], stack.clone(), stack.clone(), Some(1), None)
            .expect("the endpoints compile");
        let cred = prepare_creds(&[], None);
        let first = net
            .send(&cred, greeting_request("api.example.com"))
            .expect("the count has room for the first request");
        resolving
            .recv_timeout(Duration::from_secs(5))
            .expect("the request's lookup starts");
        first.release();
        let next = net.send(&cred, greeting_request("api.example.com"));
        assert_eq!(
            (next.is_ok(), stack.cancelled()),
            (true, 1),
            "with an open_connection_limit of 1, a request sent after one released while its \
             authority still resolves must find room at once, the released request's query \
             cancelled though the resolver never answered"
        );
    }

    // @behavior NW-022
    #[test]
    fn a_lookup_or_a_request_charged_up_to_the_limit_makes_a_connect_answer_eagain() {
        let (started, resolving) = std::sync::mpsc::channel();
        let mut entry = Builder::default();
        entry.endpoint(Endpoint::new("api.example.com", 80).unwrap());
        entry.endpoint(
            Endpoint::new("127.0.0.1", 4567)
                .unwrap()
                .with_protocol(Protocol::Tcp),
        );
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let stack = Arc::new(StallsLookups::new(started));
        let net = Invocation::new(&[&egress], stack.clone(), stack, Some(1), None)
            .expect("the endpoints compile");
        let cred = prepare_creds(&[], None);
        let connect = || {
            let sock = crate::net::TcpSock::create(&net, crate::net::AddressFamily::Inet)?;
            let addr = "127.0.0.1:4567".parse().ok();
            net.connect(&cred, sock.as_ref(), addr)
        };
        let lookup = net.resolve("api.example.com").expect("a lookup starts");
        resolving
            .recv_timeout(Duration::from_secs(5))
            .expect("the guest's lookup reaches the resolver");
        let past_lookup = connect().err();
        drop(lookup);
        let mut request = None;
        crate::sched::testing::wait_until("the lookup's charge coming back", || {
            request = net.send(&cred, greeting_request("api.example.com")).ok();
            request.is_some()
        });
        resolving
            .recv_timeout(Duration::from_secs(5))
            .expect("the request's lookup reaches the resolver");
        let past_request = connect().err();
        drop(request);
        assert_eq!(
            (past_lookup, past_request),
            (Some(Errno::WouldBlock), Some(Errno::WouldBlock)),
            "a socket's connect must answer EAGAIN while a guest's lookup, or a request's, fills \
             an open_connection_limit of 1"
        );
    }

    // @behavior NW-196
    #[test]
    fn a_request_dials_through_a_socket_of_the_invocations_own() {
        let (port, server) = serve_once();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut entry = Builder::default();
        entry.endpoint(
            Endpoint::new("localhost", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        );
        let recorded = seen.clone();
        entry.connect_policy(move |connection: &crate::egress::Connection<'_>| {
            recorded.lock().unwrap().push(connection.host.to_string());
            true
        });
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let net = Invocation::for_egress(
            &egress,
            Arc::new(HostInet),
            Arc::new(HyperOutbound::through(&HostInet)),
        );
        let cred = crate::security::restrict_self(
            &prepare_creds(&[], None),
            [&crate::grant::Grant::Egress(egress)],
        )
        .expect("every Mount stands");
        let exchange = net
            .send(&cred, greeting_request(&format!("localhost:{port}")))
            .expect("an endpoint names the authority");
        let status = read_response(&exchange).map(|(head, _)| head.status);
        assert_eq!(
            (status, seen.lock().unwrap().clone()),
            (Ok(200), vec!["localhost".to_string()]),
            "a guest's request must reach the server, and show the connect policy only the host \
             the guest named, never an address it resolved to"
        );
        server.join().unwrap();
    }

    // @behavior NW-037
    #[test]
    fn a_request_to_an_http_endpoint_reads_back_the_response() {
        let (port, server) = serve_once();
        let net = network(vec![
            Endpoint::new("localhost", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        ]);
        let cred = prepare_creds(&[], None);
        let exchange = net
            .send(&cred, greeting_request(&format!("LocalHost:{port}")))
            .expect("the endpoint names the authority");
        let (head, body) = read_response(&exchange).expect("the server answers");
        let seen = server.join().unwrap();
        assert!(
            head.status == 200
                && head
                    .headers
                    .contains(&("x-kind".to_string(), b"test".to_vec()))
                && body == b"hello"
                && seen[0] == "GET /greeting?lang=en HTTP/1.1",
            "a guest's request to an http endpoint must send the request line and read back the \
             status, headers, and body, got {head:?} {body:?} after {seen:?}"
        );
    }

    // @behavior OB-041
    #[test]
    fn a_request_the_guest_never_lets_go_closes_as_forced_with_the_guest_keeping_its_status() {
        use crate::trace::{Phase as TracePhase, Recorder, TraceBuffer};

        let (port, server) = serve_once();
        let net = network(vec![
            Endpoint::new("localhost", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        ]);
        let cred = prepare_creds(&[], None);
        let buffer = Arc::new(TraceBuffer::new());
        let guest = buffer.enter("sandbox:guest", None, &[]).expect("room");
        let recorder: Arc<dyn Recorder> = buffer.clone();
        let (exchange, _) = crate::sched::run_task(None, None, Some(recorder), || {
            let exchange = net
                .send(&cred, greeting_request(&format!("localhost:{port}")))
                .expect("the endpoint names the authority");
            read_response(&exchange).expect("the server answers");
            exchange
        });
        server.join().unwrap();
        buffer.exit(guest, &[]);
        drop(exchange);
        let exits: Vec<_> = buffer
            .finish()
            .events
            .into_iter()
            .filter(|e| e.phase == TracePhase::Exit)
            .map(|e| (e.name, e.payload))
            .collect();
        assert_eq!(
            exits,
            [
                (
                    "net:http_request",
                    vec![
                        (Key::Borrowed("status"), TraceValue::Integer(200)),
                        (Key::Borrowed("forced"), TraceValue::Bool(true))
                    ]
                ),
                ("sandbox:guest", vec![]),
            ],
            "a request answered 200 that the guest still holds as its span ends must close as \
             forced with its status before the `sandbox:guest` span, and its later release must write \
             nothing more"
        );
    }

    /// A loopback server that reads no request body, answering each head it
    /// reads with `hello` until one asks it to close, which it honours in
    /// stages as RFC 9112 § 9.6 has a server close; it hands back the heads.
    fn serve_ignoring_bodies() -> (u16, thread::JoinHandle<Vec<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut heads = Vec::new();
            loop {
                let mut head = Vec::new();
                let mut line = String::new();
                while matches!(reader.read_line(&mut line), Ok(read) if read > 0) {
                    if line.trim_end().is_empty() {
                        break;
                    }
                    head.push(line.trim_end().to_string());
                    line.clear();
                }
                if head.is_empty() {
                    return heads;
                }
                let closes = head
                    .iter()
                    .any(|line| line.eq_ignore_ascii_case("connection: close"));
                heads.push(head);
                let _ = (&stream).write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhello");
                if closes {
                    let _ = stream.shutdown(std::net::Shutdown::Write);
                    let _ = io::copy(&mut reader, &mut io::sink());
                    return heads;
                }
            }
        });
        (port, server)
    }

    // @behavior NW-241
    #[test]
    fn a_request_declares_that_its_connection_carries_no_other() {
        let bodies = [
            b"GET /behind HTTP/1.1\r\nhost: api.example.com\r\n\r\n".to_vec(),
            vec![b'b'; 1 << 20],
        ];
        let answers = bodies.map(|body| {
            let (port, server) = serve_ignoring_bodies();
            let net = network(vec![
                Endpoint::new("127.0.0.1", port)
                    .unwrap()
                    .with_addresses(vec![crate::egress::Addresses::Local]),
            ]);
            let mut request = greeting_request(&format!("127.0.0.1:{port}"));
            request.body = RequestBody::from_bytes(&body);
            let exchange = net
                .send(&prepare_creds(&[], None), request)
                .expect("the endpoint names the authority");
            let read = read_response(&exchange).map(|(head, body)| (head.status, body));
            exchange.release();
            let heads = server.join().unwrap();
            let declarations = heads[0]
                .iter()
                .filter(|line| line.eq_ignore_ascii_case("connection: close"))
                .count();
            (read, declarations, heads.len())
        });
        let expected = (Ok((200, b"hello".to_vec())), 1, 1);
        assert_eq!(
            answers,
            [expected.clone(), expected],
            "a request to a server reading no body must carry connection: close once, have \
             nothing behind it run, and read the response whole, its body spelling another \
             request or past the socket's buffers alike"
        );
    }

    /// A server that answers `response` once a request's head was written, then
    /// closes its own side and reads on, a page each time it is asked.
    struct ClosesItsSide {
        response: &'static [u8],
        /// How the client reads the close: TLS tells one sent with no closure
        /// alert from a plain connection's end.
        end: Option<io::ErrorKind>,
        received: Arc<Mutex<Vec<u8>>>,
        /// Whether the last write was taken, as every other one waits.
        takes: bool,
    }

    impl AsyncRead for ClosesItsSide {
        fn poll_read(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            let this = self.get_mut();
            if this.received.lock().unwrap().is_empty() {
                return Poll::Pending;
            }
            if this.response.is_empty() {
                return Poll::Ready(this.end.map_or(Ok(()), |kind| Err(kind.into())));
            }
            let n = this.response.len().min(buf.remaining());
            buf.put_slice(&this.response[..n]);
            this.response = &this.response[n..];
            Poll::Ready(Ok(()))
        }
    }

    impl AsyncWrite for ClosesItsSide {
        fn poll_write(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            let this = self.get_mut();
            this.takes = !this.takes;
            if !this.takes {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            let n = buf.len().min(4096);
            this.received.lock().unwrap().extend_from_slice(&buf[..n]);
            Poll::Ready(Ok(n))
        }

        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    /// A body of this many pages, handed over one at a time, so hyper holds a
    /// part of it as the response ends.
    struct Pages(usize);

    impl Body for Pages {
        type Data = Bytes;
        type Error = std::convert::Infallible;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> {
            let Some(left) = self.0.checked_sub(1) else {
                return Poll::Ready(None);
            };
            self.0 = left;
            Poll::Ready(Some(Ok(http_body::Frame::data(Bytes::from_static(
                &[b'x'; 4096],
            )))))
        }
    }

    /// How the body of `response` ended, and how many pages of a 1 MiB
    /// request reached its server, which closes its own side as `end` says.
    fn post_to_a_closed_side(
        response: &'static [u8],
        end: Option<io::ErrorKind>,
    ) -> (Result<usize, HttpError>, usize) {
        let received = Arc::new(Mutex::new(Vec::new()));
        let server = ClosesItsSide {
            response,
            end,
            received: received.clone(),
            takes: false,
        };
        let request = hyper::Request::post("/").body(Pages(256)).unwrap();
        let mut exchange = Box::pin(async move {
            let Response {
                mut body,
                mut connection,
                ..
            } = send_over(server, request, Arc::default()).await?;
            let mut read = Ok(0);
            while let Some(part) =
                poll_fn(|cx| connection.poll_until(cx, |cx| Pin::new(&mut body).poll_frame(cx)))
                    .await
            {
                read = match (read, part) {
                    (Ok(n), Ok(frame)) => Ok(n + frame.data_ref().map_or(0, Bytes::len)),
                    (_, Err(err)) | (Err(err), _) => Err(err),
                };
            }
            poll_fn(|cx| connection.poll_closed(cx)).await;
            read
        });
        let mut cx = Context::from_waker(Waker::noop());
        let read = (0..1000)
            .find_map(|_| match exchange.as_mut().poll(&mut cx) {
                Poll::Ready(read) => Some(read),
                Poll::Pending => None,
            })
            .expect("an exchange whose server takes a page each time must end");
        let sent = received
            .lock()
            .unwrap()
            .iter()
            .filter(|&&b| b == b'x')
            .count();
        (read, sent / 4096)
    }

    // @behavior NW-300
    #[test]
    fn a_request_is_sent_whole_to_a_server_that_closed_its_side_with_or_without_an_alert() {
        let whole = b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhello";
        assert_eq!(
            [None, Some(io::ErrorKind::UnexpectedEof)].map(|end| post_to_a_closed_side(whole, end)),
            [(Ok(5), 256), (Ok(5), 256)],
            "a server that answered its whole response, closed its own side, and reads on must \
             receive the whole request body, over TLS with no closure alert before the close too"
        );
    }

    // @behavior NW-301
    #[test]
    fn a_response_ended_short_with_no_closure_alert_fails_as_tls() {
        let short = b"HTTP/1.1 200 OK\r\ncontent-length: 50\r\n\r\nhello";
        let unbounded = b"HTTP/1.1 200 OK\r\n\r\nhello";
        let unalerted = Some(io::ErrorKind::UnexpectedEof);
        assert_eq!(
            [
                post_to_a_closed_side(short, None).0,
                post_to_a_closed_side(short, unalerted).0,
                post_to_a_closed_side(unbounded, unalerted).0,
                post_to_a_closed_side(b"", unalerted).0,
            ],
            [
                Err(HttpError::ResponseIncomplete),
                Err(HttpError::TlsProtocol),
                Err(HttpError::TlsProtocol),
                Err(HttpError::TlsProtocol),
            ],
            "a response whose server closed its side inside the body must fail as incomplete, and \
             over TLS with no closure alert before the close as TLS-protocol-error, whether \
             content-length or the close alone bounds the body, or no head came"
        );
    }

    /// A stream answering `response` once a request's head was written, whose
    /// TLS then fails its next write, as a record read beside it that fails
    /// its check has it.
    struct FailsTlsAsItWrites {
        response: &'static [u8],
        written: bool,
    }

    impl AsyncRead for FailsTlsAsItWrites {
        fn poll_read(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            let this = self.get_mut();
            if !this.written || this.response.is_empty() {
                return Poll::Pending;
            }
            buf.put_slice(this.response);
            this.response = &[];
            Poll::Ready(Ok(()))
        }
    }

    impl AsyncWrite for FailsTlsAsItWrites {
        fn poll_write(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            let this = self.get_mut();
            if this.written && this.response.is_empty() {
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    rustls::Error::DecryptError,
                )));
            }
            if this.written {
                return Poll::Pending;
            }
            this.written = true;
            Poll::Ready(Ok(buf.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    // @behavior NW-301
    #[test]
    fn a_response_whose_connection_failed_as_it_wrote_fails_as_the_connection_did() {
        let stream = FailsTlsAsItWrites {
            response: b"HTTP/1.1 200 OK\r\ncontent-length: 50\r\n\r\nhello",
            written: false,
        };
        let request = hyper::Request::post("/").body(Pages(256)).unwrap();
        let mut exchange = Box::pin(async move {
            let Response {
                mut body,
                mut connection,
                ..
            } = send_over(stream, request, Arc::default()).await?;
            loop {
                poll_fn(|cx| connection.poll_until(cx, |cx| Pin::new(&mut body).poll_frame(cx)))
                    .await
                    .expect("a body cut short must fail before it ends")?;
            }
        });
        let mut cx = Context::from_waker(Waker::noop());
        let failure = (0..1000).find_map(|_| match exchange.as_mut().poll(&mut cx) {
            Poll::Ready(Ok::<std::convert::Infallible, HttpError>(never)) => match never {},
            Poll::Ready(Err(err)) => Some(err),
            Poll::Pending => None,
        });
        assert_eq!(
            failure,
            Some(HttpError::TlsProtocol),
            "a response body cut short as TLS failed while the request was still written must fail \
             as TLS-protocol-error, never as a body that merely ended short"
        );
    }

    /// A stream answering `response` once a request's head was written, then
    /// silent as an open connection is, recording whether it was shut down,
    /// which is where TLS sends its closure alert.
    struct RecordsShutdown {
        response: Bytes,
        /// Whether the server closes once its response is read.
        closes: bool,
        written: bool,
        shut_down: Arc<AtomicBool>,
    }

    impl AsyncRead for RecordsShutdown {
        fn poll_read(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            let this = self.get_mut();
            if !this.written || (this.response.is_empty() && !this.closes) {
                return Poll::Pending;
            }
            let n = this.response.len().min(buf.remaining());
            buf.put_slice(&this.response.split_to(n));
            Poll::Ready(Ok(()))
        }
    }

    impl AsyncWrite for RecordsShutdown {
        fn poll_write(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            self.get_mut().written = true;
            Poll::Ready(Ok(buf.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            self.shut_down.store(true, Ordering::SeqCst);
            Poll::Ready(Ok(()))
        }
    }

    // @behavior NW-240
    #[test]
    fn an_exchange_let_go_shuts_its_connection_down() {
        let responses: [&'static [u8]; 3] = [
            b"",
            b"HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\nhello",
            b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhello",
        ];
        let shut_down = responses.map(|response| {
            let shut_down = Arc::new(AtomicBool::new(false));
            let stream = RecordsShutdown {
                response: Bytes::from_static(response),
                closes: false,
                written: false,
                shut_down: shut_down.clone(),
            };
            let request = to_hyper_request(greeting_request("api.example.com"))
                .expect("the request's headers are valid");
            let mut exchange = Box::pin(async move {
                let mut body = send_over(stream, request, Arc::default()).await?.body;
                while poll_fn(|cx| Pin::new(&mut body).poll_frame(cx))
                    .await
                    .is_some()
                {}
                Ok::<_, HttpError>(())
            });
            let mut cx = Context::from_waker(Waker::noop());
            // The stream is ready at once, so a few polls take the exchange as
            // far as its response lets it go.
            for _ in 0..16 {
                if exchange.as_mut().poll(&mut cx).is_ready() {
                    break;
                }
            }
            drop(exchange);
            shut_down.load(Ordering::SeqCst)
        });
        assert_eq!(
            shut_down, [true; 3],
            "an HTTP exchange let go before its response, midway through its body, or after its \
             end must shut its connection down before closing it, so TLS sends its closure alert"
        );
    }

    /// What an exchange answers for a server sending `response` and closing:
    /// its head and its whole body, or the code it failed with.
    fn answer_of(response: String) -> Result<(ResponseHead, Vec<u8>), HttpError> {
        let stream = RecordsShutdown {
            response: response.into(),
            closes: true,
            written: false,
            shut_down: Arc::default(),
        };
        let request = to_hyper_request(greeting_request("api.example.com"))
            .expect("the request's headers are valid");
        let mut exchange = Box::pin(async move {
            let Response {
                head,
                mut body,
                mut connection,
            } = send_over(stream, request, Arc::default()).await?;
            let mut read = Vec::new();
            while let Some(frame) =
                poll_fn(|cx| connection.poll_until(cx, |cx| Pin::new(&mut body).poll_frame(cx)))
                    .await
            {
                if let Ok(data) = frame?.into_data() {
                    read.extend_from_slice(&data);
                }
            }
            Ok((head, read))
        });
        let mut cx = Context::from_waker(Waker::noop());
        // The stream is ready at once, so an exchange still pending after
        // these waits on nothing that will come.
        (0..1024)
            .find_map(|_| match exchange.as_mut().poll(&mut cx) {
                Poll::Ready(answer) => Some(answer),
                Poll::Pending => None,
            })
            .expect("an exchange whose server answered and closed must end")
    }

    /// What `answer_of` gives for each head of `heads` before `body`.
    fn answers_of_heads<const N: usize>(
        heads: [&str; N],
        body: &str,
    ) -> [Result<(ResponseHead, Vec<u8>), HttpError>; N] {
        heads.map(|head| answer_of(format!("HTTP/1.1 200 OK\r\n{head}\r\n\r\n{body}")))
    }

    // @behavior NW-330
    #[test]
    fn a_body_that_breaks_its_chunk_framing_is_told_from_one_cut_short() {
        let chunks = [
            "zz\r\nabc\r\n0\r\n\r\n",
            "fffffffffffffffff\r\nabc",
            "3\r\nabcdef\r\n0\r\n\r\n",
            "3\r\nabc\r\n0\r\nno header\r\n\r\n",
            "3\r\nab",
        ];
        let failures = chunks.map(|chunks| {
            answers_of_heads(["transfer-encoding: chunked"], chunks)[0]
                .as_ref()
                .err()
                .copied()
        });
        assert_eq!(
            failures,
            [
                Some(HttpError::ProtocolError),
                Some(HttpError::ProtocolError),
                Some(HttpError::ProtocolError),
                Some(HttpError::ProtocolError),
                Some(HttpError::ResponseIncomplete),
            ],
            "a chunk size that is no number or too large, bytes past a chunk, and a trailer that \
             is no header must each fail as HTTP-protocol-error, and only a body cut short as \
             HTTP-response-incomplete"
        );
    }

    // @behavior NW-331
    #[test]
    fn a_folded_header_and_a_space_before_the_colon_are_read() {
        let values = answers_of_heads(
            [
                "x-a: a\r\n b",
                "x-a: a\r\n\tb\r\n   c",
                "x-a:\r\n b",
                "x-a : b",
                "x-a\t: b",
            ],
            "",
        )
        .map(|answer| {
            let (head, _) = answer.expect("the response is read");
            let (name, value) = &head.headers[0];
            (name.clone(), String::from_utf8_lossy(value).into_owned())
        });
        assert_eq!(
            values,
            ["a b", "a b c", "b", "b", "b"].map(|value| ("x-a".to_string(), value.to_string())),
            "each fold of a response header must read as one space, and its name without the \
             spaces or the tab before the colon"
        );
    }

    // @behavior NW-331
    #[test]
    fn a_length_or_a_coding_folded_or_spaced_frames_the_body() {
        let body = |answer: Result<(ResponseHead, Vec<u8>), HttpError>| {
            answer.map(|(_, body)| String::from_utf8_lossy(&body).into_owned())
        };
        let sized =
            answers_of_heads(["content-length : 2", "content-length:\r\n 2"], "hi!").map(body);
        let chunked = answers_of_heads(
            [
                "transfer-encoding : chunked",
                "transfer-encoding:\r\n chunked",
                "content-length: 2\r\ntransfer-encoding : chunked",
            ],
            "3\r\nabc\r\n0\r\n\r\n",
        )
        .map(body);
        assert_eq!(
            (sized, chunked),
            (
                [Ok("hi".to_string()), Ok("hi".to_string())],
                [
                    Ok("abc".to_string()),
                    Ok("abc".to_string()),
                    Ok("abc".to_string())
                ]
            ),
            "a content-length or a transfer-encoding folded, or with a space before its colon, \
             must bound the body as the plain header does"
        );
    }

    // @behavior NW-332
    #[test]
    fn a_response_read_leniently_is_refused_where_a_plain_one_is() {
        // hyper asks how much it holds only between reads, so a head is refused
        // for certain past twice the buffer.
        let past_the_buffer = format!("x-a: a{}", "\r\n b".repeat(MAX_READ_BUFFER));
        let refused = answers_of_heads(
            [
                "content-length : 2\r\ncontent-length: 3",
                "content-length: 2\r\n 3",
                "x a: b",
                " : b",
                ": b",
                "x-a: a\r b",
                "x-a: a\r\n \0b",
                &past_the_buffer,
            ],
            "hi!",
        )
        .map(|answer| answer.err());
        assert!(
            refused.iter().all(Option::is_some),
            "two lengths that differ, a space inside a name, no name, a CR or a NUL in a fold, \
             and a fold longer than a head may be must each be refused; got {refused:?}"
        );
    }

    /// A seam recording the authority each request it is handed names, and
    /// answering none.
    #[derive(Default)]
    struct RecordsAuthority(Mutex<Vec<String>>);

    impl Outbound for RecordsAuthority {
        fn send_request(&self, request: OutgoingRequest, _connector: Connector) -> ResponseFuture {
            self.0.lock().unwrap().push(request.authority);
            Box::pin(async { Err(HttpError::Internal) })
        }
    }

    // @behavior NW-199
    #[test]
    fn a_request_names_its_server_as_the_endpoint_judged_it() {
        let (port, server) = serve_once();
        let net = network(vec![
            Endpoint::new("localhost", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        ]);
        let cred = prepare_creds(&[], None);
        let exchange = net
            .send(&cred, greeting_request(&format!("LocalHost.:{port}")))
            .expect("the endpoint names the authority");
        read_response(&exchange).expect("the server answers");
        let seen = server.join().unwrap();
        let mut entry = Builder::default();
        entry.endpoint(
            Endpoint::new("localhost", 80)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        );
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let recorded = Arc::new(RecordsAuthority::default());
        let at_default = Invocation::for_egress(&egress, Arc::new(HostInet), recorded.clone());
        let _ = at_default.send(&cred, greeting_request("LOCALHOST:80"));
        assert_eq!(
            (
                seen.iter()
                    .find(|line| line.to_ascii_lowercase().starts_with("host:"))
                    .cloned(),
                recorded.0.lock().unwrap().clone()
            ),
            (
                Some(format!("host: localhost:{port}")),
                vec!["localhost".to_string()]
            ),
            "a guest's request to an authority spelled in another case, with a trailing dot, or \
             with its scheme's default port must name its server as the endpoint judged it: \
             lowercase, no trailing dot, and no default port"
        );
    }

    // @behavior NW-204
    #[test]
    fn a_response_head_past_the_read_buffer_answers_a_protocol_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            let long = "v".repeat(MAX_FIELD_SIZE * 2);
            let _ =
                (&stream).write_all(format!("HTTP/1.1 200 OK\r\nx-long: {long}\r\n").as_bytes());
        });
        let net = network(vec![
            Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        ]);
        let cred = prepare_creds(&[], None);
        let answer = net
            .send(&cred, greeting_request(&format!("127.0.0.1:{port}")))
            .expect("the endpoint names the authority");
        assert_eq!(
            read_response(&answer).err(),
            Some(HttpError::ProtocolError),
            "a response whose head runs past 128 KiB must answer a protocol error"
        );
        server.join().unwrap();
    }

    // @behavior NW-203
    #[test]
    fn a_requests_method_is_judged_as_it_is_sent() {
        use crate::egress::{Action, HttpRule};
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = seen.clone();
        let mut entry = Builder::default();
        entry
            .endpoint(
                Endpoint::new("127.0.0.1", 80)
                    .unwrap()
                    .with_addresses(vec![crate::egress::Addresses::Local])
                    .with_rules(vec![
                        HttpRule::new(Action::Allow, Some("GET"), "/greeting"),
                        HttpRule::new(Action::Deny, Some("DELETE"), "/greeting"),
                        HttpRule::new(Action::Allow, Some("delete"), "/greeting"),
                    ]),
            )
            .endpoint(
                Endpoint::new("127.0.0.1", 81)
                    .unwrap()
                    .with_addresses(vec![crate::egress::Addresses::Local]),
            )
            .request_policy(move |sent: &crate::egress::Request<'_>| {
                recorded.lock().unwrap().push(sent.method.to_string());
                true
            });
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let net = Invocation::for_egress(
            &egress,
            Arc::new(HostInet),
            Arc::new(RecordsAuthority::default()),
        );
        let cred = prepare_creds(&[], None);
        let send = |method: &str, authority: &str| {
            let mut request = greeting_request(authority);
            request.method = method.to_string();
            net.send(&cred, request).is_ok()
        };
        let sent = [
            send("GET", "127.0.0.1"),
            send("get", "127.0.0.1"),
            send("delete", "127.0.0.1"),
            send("get", "127.0.0.1:81"),
        ];
        assert_eq!(
            (sent, seen.lock().unwrap().clone()),
            (
                [true, false, false, true],
                vec!["GET".to_string(), "get".to_string()]
            ),
            "a request by get must match no rule allowing GET, a request by delete must stay \
             refused by a rule denying DELETE, and the request policy must see get as sent"
        );
    }

    // @behavior NW-201
    #[test]
    fn an_authority_spelling_an_address_short_is_judged_and_named_as_that_address() {
        let mut entry = Builder::default();
        entry.endpoint(
            Endpoint::new("127.0.0.1", 80)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        );
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let recorded = Arc::new(RecordsAuthority::default());
        let net = Invocation::for_egress(&egress, Arc::new(HostInet), recorded.clone());
        let cred = prepare_creds(&[], None);
        let sent = net.send(&cred, greeting_request("127.1")).is_ok();
        assert_eq!(
            (sent, recorded.0.lock().unwrap().clone()),
            (true, vec!["127.0.0.1".to_string()]),
            "a guest's request to the authority 127.1 must pass an endpoint naming 127.0.0.1, \
             and name its server as that address"
        );
    }

    // @behavior NW-122
    #[test]
    fn an_http_connection_sends_without_nagles_delay() {
        /// The host's network, keeping a handle on each stream it dials.
        #[derive(Default)]
        struct KeepsStreams(Mutex<Vec<std::net::TcpStream>>);
        impl Stack for KeepsStreams {
            fn connect(&self, addr: SocketAddr) -> io::Result<std::net::TcpStream> {
                let stream = HostInet.connect(addr)?;
                self.0.lock().unwrap().push(stream.try_clone()?);
                Ok(stream)
            }
        }
        impl crate::net::Resolver for KeepsStreams {
            fn resolve(&self, name: &str) -> crate::net::Resolving {
                crate::net::Resolver::resolve(&HostInet, name)
            }
        }
        let (port, server) = serve_once();
        let mut entry = Builder::default();
        entry.endpoint(
            Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        );
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let stack = Arc::new(KeepsStreams::default());
        let net = Invocation::for_egress(
            &egress,
            stack.clone(),
            Arc::new(HyperOutbound::through(&HostInet)),
        );
        let cred = prepare_creds(&[], None);
        let exchange = net
            .send(&cred, greeting_request(&format!("127.0.0.1:{port}")))
            .expect("the endpoint names the authority");
        read_response(&exchange).expect("the server answers");
        server.join().unwrap();
        let nodelay = stack
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|stream| stream.nodelay().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            nodelay,
            [true],
            "an HTTP request sent through the network stack must turn TCP_NODELAY on for the \
             stream it dialed, as an HTTP client writes each request whole"
        );
    }

    // @behavior NW-058
    #[test]
    fn a_body_past_the_buffer_streams_as_it_is_read() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let size = MAX_SOCKET_BUFFER * 4;
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = [0; 1024];
            let _ = stream.read(&mut head);
            let header = format!("HTTP/1.1 200 OK\r\ncontent-length: {size}\r\n\r\n");
            stream.write_all(header.as_bytes()).unwrap();
            let body = (0..=250u8).cycle().take(size).collect::<Vec<_>>();
            stream.write_all(&body).unwrap();
        });
        let net = network(vec![Endpoint::new("127.0.0.1", port).unwrap()]);
        let cred = prepare_creds(&[], None);
        let exchange = net
            .send(&cred, greeting_request(&format!("127.0.0.1:{port}")))
            .expect("an endpoint names the authority");
        let mut held = 0;
        let mut body = Vec::new();
        let mut buf = [0; 4096];
        let started = std::time::Instant::now();
        while body.len() < size && started.elapsed() < Duration::from_secs(10) {
            held = held.max(exchange.state().body.len());
            match exchange.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => body.extend_from_slice(&buf[..n]),
                Err(_) => thread::sleep(Duration::from_millis(1)),
            }
        }
        server.join().unwrap();
        let expected = (0..=250u8).cycle().take(size).collect::<Vec<_>>();
        assert!(
            body == expected && held <= MAX_SOCKET_BUFFER,
            "a response body four buffers long must reach the guest whole and in order, the body \
             waiting for it never past one buffer, got {} bytes, holding up to {held}",
            body.len()
        );
    }

    // @behavior NW-038
    #[test]
    fn a_request_no_http_endpoint_names_is_denied_unsent() {
        let port = 8080;
        let raw = Endpoint::new("127.0.0.1", port)
            .unwrap()
            .with_protocol(Protocol::Tcp);
        let (net, stack) = counting_network(vec![raw]);
        let cred = prepare_creds(&[], None);
        let answers = [
            format!("127.0.0.1:{port}"),
            format!("elsewhere.example:{port}"),
            format!("198.18.0.0:{port}"),
        ]
        .map(|authority| net.send(&cred, greeting_request(&authority)).err());
        assert!(
            answers
                .iter()
                .all(|answer| *answer == Some(HttpError::Denied))
                && stack.dials() == 0,
            "a guest's request to an authority only a tcp endpoint names, one no endpoint names, \
             or a virtual address must answer Denied, sending nothing, got {answers:?}"
        );
    }

    // @behavior NW-041
    #[test]
    fn a_request_carrying_a_header_the_seam_frames_is_refused_unsent() {
        let port = 8080;
        let (net, stack) = counting_network(vec![Endpoint::new("127.0.0.1", port).unwrap()]);
        let cred = prepare_creds(&[], None);
        let answers = ["Host", "content-length", "bad name"].map(|name| {
            let mut request = greeting_request(&format!("127.0.0.1:{port}"));
            request.headers.push((name.to_string(), b"x".to_vec()));
            net.send(&cred, request).err()
        });
        assert!(
            answers
                .iter()
                .all(|answer| *answer == Some(HttpError::Denied))
                && stack.dials() == 0,
            "a guest's request carrying host, content-length, or a name that is no \
             token must answer Denied, sending nothing, got {answers:?}"
        );
    }

    // @behavior NW-184
    #[test]
    fn a_request_whose_target_is_not_in_origin_form_is_refused_unsent() {
        let port = 8080;
        let (net, stack) = counting_network(vec![Endpoint::new("127.0.0.1", port).unwrap()]);
        let cred = prepare_creds(&[], None);
        let answers = ["http://other.example/x", "*", "", "/a#b"].map(|target| {
            let mut request = greeting_request(&format!("127.0.0.1:{port}"));
            request.path_with_query = target.to_string();
            net.send(&cred, request).err()
        });
        assert!(
            answers
                .iter()
                .all(|answer| *answer == Some(HttpError::Denied))
                && stack.dials() == 0,
            "a guest's request whose target is absolute-form, asterisk-form, empty, or \
             carries a fragment must answer Denied, sending nothing, got {answers:?}"
        );
    }

    // @behavior NW-219
    #[test]
    fn a_request_whose_method_is_not_a_token_is_refused_unsent() {
        let port = 8080;
        let (net, stack) = counting_network(vec![Endpoint::new("127.0.0.1", port).unwrap()]);
        let cred = prepare_creds(&[], None);
        let answers = ["", "GET X"].map(|method| {
            let mut request = greeting_request(&format!("127.0.0.1:{port}"));
            request.method = method.to_string();
            net.send(&cred, request).err()
        });
        assert!(
            answers
                .iter()
                .all(|answer| *answer == Some(HttpError::Denied))
                && stack.dials() == 0,
            "a guest's request whose method is empty or holds a space must answer Denied, \
             sending nothing, got {answers:?}"
        );
    }

    /// A bearer credential replacing `kobako-token` with `s3cret`, its source
    /// counting into `asked` each time it is asked.
    fn bearer_credential(asked: &Arc<AtomicUsize>) -> Arc<dyn crate::egress::Credential> {
        let asked = asked.clone();
        let credential = crate::egress::replace(
            crate::egress::Placement::Bearer,
            "kobako-token",
            move |_: &crate::egress::Request<'_>| {
                asked.fetch_add(1, Ordering::SeqCst);
                Ok(Some(crate::egress::Secret::new("s3cret")))
            },
        );
        Arc::new(credential.expect("a guest may set the header"))
    }

    /// A header rewrite answering `edits` whatever the request.
    fn rewrite(edits: &[(&str, Option<&str>)]) -> Arc<dyn crate::egress::HeaderRewrite> {
        let edits = edits
            .iter()
            .map(|(name, value)| {
                let edit = value.map_or(crate::egress::HeaderEdit::Remove, |value| {
                    crate::egress::HeaderEdit::Set(value.to_string())
                });
                (name.to_string(), edit)
            })
            .collect::<Vec<_>>();
        Arc::new(move |_: &crate::egress::Request<'_>| Ok(edits.clone()))
    }

    /// A credential setting `headers` whatever the request.
    fn sets(headers: &[(&str, &str)]) -> Arc<dyn crate::egress::Credential> {
        let headers = headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect::<Vec<_>>();
        Arc::new(move |_: &crate::egress::Request<'_>| {
            Ok(Some(
                headers
                    .iter()
                    .map(|(name, value)| (name.clone(), crate::egress::Secret::new(value.clone())))
                    .collect(),
            ))
        })
    }

    /// A network whose one endpoint, `api.example.com` at 443 with no
    /// rules, binds a bearer credential and a rewrite setting `x-trace`,
    /// beside how often its source was asked, the requests its seam was
    /// handed, and the dials its host saw.
    struct BoundEndpoint {
        net: Invocation,
        asked: Arc<AtomicUsize>,
        seam: Arc<RecordsSent>,
        stack: Arc<CountsDials>,
    }

    impl BoundEndpoint {
        fn new() -> Self {
            let asked = Arc::new(AtomicUsize::new(0));
            let mut entry = Builder::default();
            entry
                .endpoint(Endpoint::new("api.example.com", 443).unwrap())
                .rewrite(rewrite(&[("x-trace", Some("1"))]))
                .credential(bearer_credential(&asked));
            let egress = Egress::new("api", Arc::new(entry)).unwrap();
            let seam = Arc::new(RecordsSent::default());
            let stack = Arc::new(CountsDials::default());
            let net = Invocation::for_egress(&egress, stack.clone(), seam.clone());
            Self {
                net,
                asked,
                seam,
                stack,
            }
        }

        /// What `send` answers `method` carrying the placeholder and `body`.
        fn send(&self, method: &str, body: &[u8]) -> Option<HttpError> {
            let mut request = OutgoingRequest::new(method, Scheme::Https, "api.example.com:443");
            request.headers = vec![("authorization".to_string(), b"Bearer kobako-token".to_vec())];
            request.body = RequestBody::from_bytes(body);
            match self.net.send(&prepare_creds(&[], None), request) {
                Ok(exchange) => {
                    let _ = read_response(&exchange);
                    None
                }
                Err(err) => Some(err),
            }
        }

        /// How often the source was asked, how many credential headers each
        /// request the seam was handed carried, and the dials the host saw.
        fn seen(&self) -> (usize, Vec<usize>, usize) {
            (
                self.asked.load(Ordering::SeqCst),
                self.seam
                    .0
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|sent| sent.credentials.len())
                    .collect(),
                self.stack.dials(),
            )
        }
    }

    // @behavior NW-242
    #[test]
    fn a_connect_request_is_refused_unsent() {
        let endpoint = BoundEndpoint::new();
        let answers = ["CONNECT", "connect"].map(|method| endpoint.send(method, b""));
        assert_eq!(
            (answers, endpoint.seen()),
            ([Some(HttpError::Denied); 2], (0, Vec::new(), 0)),
            "a request whose method is CONNECT, in any case, must answer Denied with no \
             credential asked and nothing sent, its target never being authority-form"
        );
    }

    // @behavior NW-243
    // @behavior NW-274
    #[test]
    fn a_trace_request_takes_the_rewrites_but_no_credential() {
        let endpoint = BoundEndpoint::new();
        let answers = ["TRACE", "trace", "GET"].map(|method| endpoint.send(method, b""));
        let (asked, credentials, _) = endpoint.seen();
        let traced = endpoint
            .seam
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|sent| sent.headers.clone())
            .collect::<Vec<_>>();
        let trace = vec![
            ("authorization".to_string(), b"Bearer kobako-token".to_vec()),
            ("x-trace".to_string(), b"1".to_vec()),
        ];
        assert_eq!(
            (answers, asked, credentials, traced),
            (
                [None; 3],
                1,
                vec![0, 0, 1],
                vec![trace.clone(), trace.clone(), trace]
            ),
            "a TRACE request over HTTPS, in any case, must go with its rewrites and the \
             placeholder unchanged and never ask the credential its value, where a GET beside it \
             carries the secret"
        );
    }

    // @behavior NW-244
    #[test]
    fn a_trace_request_carrying_content_is_refused_unsent() {
        let endpoint = BoundEndpoint::new();
        let answers = ["TRACE", "trace"].map(|method| endpoint.send(method, b"content"));
        assert_eq!(
            (answers, endpoint.seen()),
            ([Some(HttpError::Denied); 2], (0, Vec::new(), 0)),
            "a TRACE request carrying a body, in any case, must answer Denied with no \
             credential asked and nothing sent"
        );
    }

    // @behavior NW-048
    #[test]
    fn an_https_request_opens_tls_before_any_byte_of_http() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // The server reads the whole first record before it answers in clear,
        // and drains the client before it closes: a close with bytes unread
        // resets the connection on Windows before the client parses a byte.
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut header = [0; 5];
            stream.read_exact(&mut header).unwrap();
            let length = u16::from_be_bytes([header[3], header[4]]);
            stream
                .read_exact(&mut vec![0; usize::from(length)])
                .unwrap();
            stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
            stream.shutdown(std::net::Shutdown::Write).unwrap();
            let _ = stream.read_to_end(&mut Vec::new());
            header[0]
        });
        let net = network(vec![Endpoint::new("127.0.0.1", port).unwrap()]);
        let cred = prepare_creds(&[], None);
        let mut request = greeting_request(&format!("127.0.0.1:{port}"));
        request.scheme = Scheme::Https;
        let exchange = net
            .send(&cred, request)
            .expect("an endpoint names the authority");
        let answer = read_response(&exchange).map(|(head, _)| head.status);
        assert_eq!(
            (server.join().unwrap(), answer),
            (0x16, Err(HttpError::TlsProtocol)),
            "an https request must open TLS with a handshake record before any HTTP, and a server \
             answering in clear must fail it as a TLS protocol error"
        );
    }

    // @behavior NW-045
    #[test]
    fn a_request_policy_sees_the_request_and_refuses_it_unsent() {
        let port = 8080;
        type Seen = (
            String,
            String,
            String,
            String,
            Option<String>,
            Vec<(String, Vec<u8>)>,
            Option<Vec<u8>>,
        );
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let recorded = seen.clone();
        let mut entry = Builder::default();
        entry
            .endpoint(Endpoint::new("127.0.0.1", port).unwrap())
            .request_policy(move |sent: &crate::egress::Request<'_>| {
                recorded.lock().unwrap().push((
                    sent.authority.0.to_string(),
                    sent.method.to_string(),
                    sent.scheme.to_string(),
                    sent.path.to_string(),
                    sent.query.map(str::to_string),
                    sent.headers
                        .iter()
                        .map(|(name, value)| (name.to_string(), value.to_vec()))
                        .collect(),
                    sent.body.map(<[u8]>::to_vec),
                ));
                false
            });
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let stack = Arc::new(CountsDials::default());
        let net = Invocation::for_egress(
            &egress,
            stack.clone(),
            Arc::new(HyperOutbound::through(&HostInet)),
        );
        let cred = prepare_creds(&[], None);
        let send = |body: Arc<RequestBody>| {
            let mut request = greeting_request(&format!("127.0.0.1:{port}"));
            request.method = "POST".to_string();
            request.headers = vec![
                ("X-Probe".to_string(), b"one".to_vec()),
                ("x-probe".to_string(), b"two".to_vec()),
            ];
            request.body = body;
            net.send(&cred, request).err()
        };
        let finished = send(RequestBody::from_bytes(b"{}"));
        let streaming = send(RequestBody::new());
        let probe = vec![
            ("x-probe".to_string(), b"one".to_vec()),
            ("x-probe".to_string(), b"two".to_vec()),
        ];
        let expected = |body: Option<&[u8]>| {
            (
                "127.0.0.1".to_string(),
                "POST".to_string(),
                "http".to_string(),
                "/greeting".to_string(),
                Some("lang=en".to_string()),
                probe.clone(),
                body.map(<[u8]>::to_vec),
            )
        };
        assert_eq!(
            (
                finished,
                streaming,
                seen.lock().unwrap().clone(),
                stack.dials()
            ),
            (
                Some(HttpError::Denied),
                Some(HttpError::Denied),
                vec![expected(Some(b"{}")), expected(None)],
                0
            ),
            "a request policy must see the authority, method, scheme, path with no query, the \
             query, each header in lower case with its value in order, and the body only once \
             the guest finished it, and its refusal must answer Denied, sending nothing"
        );
    }

    /// A seam recording each request it is handed, and answering none.
    #[derive(Default)]
    struct RecordsSent(Mutex<Vec<OutgoingRequest>>);

    impl Outbound for RecordsSent {
        fn send_request(&self, request: OutgoingRequest, _connector: Connector) -> ResponseFuture {
            self.0.lock().unwrap().push(request);
            Box::pin(async { Err(HttpError::Internal) })
        }
    }

    /// The credential headers a request with `header: value` carries once
    /// its entry binds a credential to `exact.example.com` and
    /// `*.example.com` on 443, allowing GET on `/api/**`, each with its
    /// value exposed.
    fn credentials_of(
        scheme: Scheme,
        host: &str,
        path: &str,
        header: &str,
        value: &[u8],
    ) -> Vec<(String, Vec<u8>)> {
        send_bound(scheme, host, path, &[(header, value)])
            .expect("an endpoint names the authority")
            .map(|sent| exposed(&sent))
            .unwrap_or_default()
    }

    /// The credential headers `sent` carries, each with its value exposed.
    fn exposed(sent: &OutgoingRequest) -> Vec<(String, Vec<u8>)> {
        sent.credentials
            .iter()
            .map(|(name, secret)| (name.clone(), secret.expose().to_vec()))
            .collect()
    }

    /// What `send` answers a request with `headers` under the entry
    /// `credentials_of` describes: the request the seam was handed, `None`
    /// when it was handed none.
    fn send_bound(
        scheme: Scheme,
        host: &str,
        path: &str,
        headers: &[(&str, &[u8])],
    ) -> Result<Option<OutgoingRequest>, HttpError> {
        let mut entry = Builder::default();
        entry
            .endpoint(
                Endpoint::new("exact.example.com", 443)
                    .unwrap()
                    .with_rules(vec![crate::egress::HttpRule::new(
                        crate::egress::Action::Allow,
                        Some("GET"),
                        "/api/**",
                    )]),
            )
            .endpoint(Endpoint::new("*.example.com", 443).unwrap())
            .credential(bearer_credential(&Arc::default()));
        send_through(vec![entry], scheme, host, path, headers)
    }

    /// What `send` answers a GET with `headers` to `host` at 443 on `path`
    /// under `entries`: the request the seam was handed, `None` when it was
    /// handed none.
    fn send_through(
        entries: Vec<Builder>,
        scheme: Scheme,
        host: &str,
        path: &str,
        headers: &[(&str, &[u8])],
    ) -> Result<Option<OutgoingRequest>, HttpError> {
        let egresses = entries
            .into_iter()
            .enumerate()
            .map(|(at, entry)| Egress::new(format!("entry-{at}"), Arc::new(entry)).unwrap())
            .collect::<Vec<_>>();
        let seam = Arc::new(RecordsSent::default());
        let stack = Arc::new(CountsDials::default());
        let net = Invocation::new(
            &egresses.iter().collect::<Vec<_>>(),
            stack.clone(),
            stack,
            None,
            None,
        )
        .expect("the endpoints compile")
        .with_outbound(seam.clone());
        let mut request = OutgoingRequest::new("GET", scheme, format!("{host}:443"));
        request.path_with_query = path.to_string();
        request.headers = headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_vec()))
            .collect();
        let sent = net.send(&prepare_creds(&[], None), request);
        if let Ok(exchange) = &sent {
            let _ = read_response(exchange);
        }
        let recorded = seam.0.lock().unwrap().pop();
        sent.map(|_| recorded)
    }

    // @behavior NW-220
    #[test]
    fn a_request_carrying_a_credentials_placeholder_more_than_once_is_refused_unsent() {
        let answer = |scheme, headers: &[(&str, &[u8])]| {
            send_bound(scheme, "exact.example.com", "/api/repos", headers)
                .map(|handed| handed.map(|sent| sent.credentials.len()))
        };
        assert_eq!(
            [
                answer(
                    Scheme::Https,
                    &[("authorization", b"Bearer kobako-token kobako-token")]
                ),
                answer(
                    Scheme::Https,
                    &[
                        ("authorization", b"Bearer kobako-token"),
                        ("Authorization", b"Bearer kobako-token"),
                    ]
                ),
                // `a:kobako-tokenkobako-token`, encoded.
                answer(
                    Scheme::Https,
                    &[(
                        "authorization",
                        b"Basic YTprb2Jha28tdG9rZW5rb2Jha28tdG9rZW4="
                    )]
                ),
                answer(
                    Scheme::Https,
                    &[
                        ("authorization", b"Bearer kobako-token"),
                        ("x-echo", b"kobako-token kobako-token"),
                    ]
                ),
            ],
            [
                Err(HttpError::Denied),
                Err(HttpError::Denied),
                Err(HttpError::Denied),
                Ok(Some(1)),
            ],
            "a request whose credential header carries the placeholder more than once, in one \
             value, across two, or inside a Basic pair, must answer Denied with nothing sent, \
             and one carrying it once must go with its one credential whatever another header \
             holds"
        );
    }

    // @behavior NW-050
    #[test]
    fn a_credential_binds_only_to_https_its_exact_host_and_an_allowed_path() {
        let bound = |scheme, host, path, header| {
            credentials_of(scheme, host, path, header, b"Bearer kobako-token")
                == vec![("authorization".to_string(), b"Bearer s3cret".to_vec())]
        };
        assert_eq!(
            [
                bound(
                    Scheme::Https,
                    "exact.example.com",
                    "/api/repos",
                    "authorization"
                ),
                bound(
                    Scheme::Http,
                    "exact.example.com",
                    "/api/repos",
                    "authorization"
                ),
                bound(
                    Scheme::Https,
                    "other.example.com",
                    "/api/repos",
                    "authorization"
                ),
                bound(
                    Scheme::Https,
                    "exact.example.com",
                    "/admin",
                    "authorization"
                ),
                bound(
                    Scheme::Https,
                    "exact.example.com",
                    "/api/a;b",
                    "authorization"
                ),
                bound(Scheme::Https, "exact.example.com", "/api/repos", "x-other"),
            ],
            [true, false, false, false, false, false],
            "a credential must bind only to https, to its entry's exact host, on a path the \
             endpoint allows and every server reads alike, and only where its header carries the \
             placeholder"
        );
    }

    // @behavior NW-051
    #[test]
    fn a_credentials_header_replaces_every_value_the_guest_sent_in_it() {
        let secret = crate::egress::Secret::new("Bearer s3cret");
        let masked = format!("{secret:?}");
        let mut request = OutgoingRequest::new("GET", Scheme::Https, "api.example.com:443");
        request.path_with_query = "/".to_string();
        request.headers = vec![
            ("authorization".to_string(), b"Bearer kobako-token".to_vec()),
            ("x-echo".to_string(), b"kobako-token".to_vec()),
            ("authorization".to_string(), b"Bearer other".to_vec()),
        ];
        request.credentials = vec![("authorization".to_string(), secret)];
        let sent = to_hyper_request(request).expect("the request's headers are valid");
        let header = |name| {
            sent.headers()
                .get_all(name)
                .iter()
                .map(|value| value.as_bytes().to_vec())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (
                header("authorization"),
                header("x-echo"),
                sent.headers().len(),
                masked
            ),
            (
                vec![b"Bearer s3cret".to_vec()],
                vec![b"kobako-token".to_vec()],
                4,
                "Secret(**)".to_string()
            ),
            "the outbound seam must send a credential's header once in place of every value the \
             guest sent in it, every other header as the guest set it, and the secret must print \
             as a mask"
        );
    }

    // @behavior NW-076
    #[test]
    fn a_request_sends_its_secret_inside_a_basic_pair_carrying_the_placeholder() {
        let sent = |value: &[u8]| {
            credentials_of(
                Scheme::Https,
                "exact.example.com",
                "/api/repos",
                "authorization",
                value,
            )
        };
        assert_eq!(
            [sent(b"Basic dXNlcjprb2Jha28tdG9rZW4="), sent(b"Basic YQ==")],
            [
                vec![(
                    "authorization".to_string(),
                    b"Basic dXNlcjpzM2NyZXQ=".to_vec()
                )],
                Vec::new()
            ],
            "a request whose Basic pair encodes the placeholder must go with the secret in the \
             pair, encoded again, as OpenShell's does, and a pair without it must take no \
             credential"
        );
    }

    /// An entry for `exact.example.com` on 443 and 80, allowing GET on
    /// `/api/**`, with `rewrites` and `credentials` bound to it, beside an
    /// entry for `other.example.com` on 443.
    fn rewriting(
        rewrites: Vec<Arc<dyn crate::egress::HeaderRewrite>>,
        credentials: Vec<Arc<dyn crate::egress::Credential>>,
    ) -> Builder {
        let mut entry = Builder::default();
        for port in [443, 80] {
            entry.endpoint(
                Endpoint::new("exact.example.com", port)
                    .unwrap()
                    .with_rules(vec![crate::egress::HttpRule::new(
                        crate::egress::Action::Allow,
                        Some("GET"),
                        "/api/**",
                    )]),
            );
        }
        for rewrite in rewrites {
            entry.rewrite(rewrite);
        }
        for credential in credentials {
            entry.credential(credential);
        }
        entry
    }

    /// Headers as a test compares them: each name and value.
    type Headers = Vec<(String, Vec<u8>)>;

    /// The headers the seam was handed for a GET with `headers` to `host` on
    /// `/api/repos` under `entries`, and the credential headers it carries.
    fn sent_under(
        entries: Vec<Builder>,
        scheme: Scheme,
        host: &str,
        headers: &[(&str, &[u8])],
    ) -> Result<(Headers, Headers), HttpError> {
        let sent = send_through(entries, scheme, host, "/api/repos", headers)?
            .expect("the seam is handed an admitted request");
        Ok((sent.headers.clone(), exposed(&sent)))
    }

    // @behavior NW-273
    #[test]
    fn a_header_rewrite_sets_and_removes_a_bound_requests_headers() {
        let guest: &[(&str, &[u8])] = &[
            ("X-Request-Id", b"1"),
            ("x-forwarded-for", b"10.0.0.1"),
            ("x-request-id", b"2"),
            ("x-forwarded-for", b"10.0.0.2"),
            ("accept", b"*/*"),
        ];
        let under = |scheme, host| {
            let entry = rewriting(
                vec![rewrite(&[
                    ("X-Request-Id", Some("42")),
                    ("x-forwarded-for", None),
                ])],
                Vec::new(),
            );
            let mut other = Builder::default();
            other.endpoint(Endpoint::new("other.example.com", 443).unwrap());
            sent_under(vec![entry, other], scheme, host, guest).map(|(headers, _)| headers)
        };
        let rewritten = vec![
            ("accept".to_string(), b"*/*".to_vec()),
            ("x-request-id".to_string(), b"42".to_vec()),
        ];
        let untouched = guest
            .iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_vec()))
            .collect::<Vec<_>>();
        assert_eq!(
            [
                under(Scheme::Https, "exact.example.com"),
                under(Scheme::Http, "exact.example.com"),
                under(Scheme::Https, "other.example.com"),
            ],
            [Ok(rewritten.clone()), Ok(rewritten), Ok(untouched)],
            "a header rewrite must set its header once in place of every value the guest sent \
             and remove the one it removes, over HTTP and HTTPS alike, and leave a request to \
             an endpoint its entry does not hold as the guest sent it"
        );
    }

    // @behavior NW-275
    #[test]
    fn a_rewrite_or_credential_writing_a_header_the_guest_may_not_set_refuses_the_request() {
        let answer = |entry| {
            sent_under(
                vec![entry],
                Scheme::Https,
                "exact.example.com",
                &[("authorization", b"Bearer kobako-token")],
            )
            .err()
        };
        let refused = ["host", "Content-Length", "transfer-encoding", "connection"]
            .iter()
            .flat_map(|name| {
                [
                    answer(rewriting(vec![rewrite(&[(name, Some("x"))])], Vec::new())),
                    answer(rewriting(vec![rewrite(&[(name, None)])], Vec::new())),
                    answer(rewriting(Vec::new(), vec![sets(&[(name, "x")])])),
                ]
            })
            .collect::<Vec<_>>();
        assert_eq!(
            refused,
            vec![Some(HttpError::Denied); 12],
            "a header rewrite or credential writing a header the guest may not set must answer \
             Denied with nothing sent"
        );
    }

    // @behavior NW-276
    #[test]
    fn two_writers_of_one_header_refuse_the_request() {
        let answer = |rewrites, credentials| {
            sent_under(
                vec![rewriting(rewrites, credentials)],
                Scheme::Https,
                "exact.example.com",
                &[("authorization", b"Bearer kobako-token")],
            )
            .err()
        };
        assert_eq!(
            [
                answer(
                    vec![
                        rewrite(&[("x-team", Some("a"))]),
                        rewrite(&[("X-Team", Some("b"))])
                    ],
                    Vec::new()
                ),
                answer(
                    vec![rewrite(&[("Authorization", None)])],
                    vec![sets(&[("authorization", "Bearer s3cret")])]
                ),
                answer(
                    Vec::new(),
                    vec![
                        bearer_credential(&Arc::default()),
                        sets(&[("AUTHORIZATION", "Bearer s3cret")])
                    ]
                ),
                answer(
                    vec![rewrite(&[("x-team", Some("a"))])],
                    vec![sets(&[("x-key", "k")])]
                ),
            ],
            [
                Some(HttpError::Denied),
                Some(HttpError::Denied),
                Some(HttpError::Denied),
                None
            ],
            "two header rewrites, a rewrite and a credential, or two credentials writing one \
             header in any case must answer Denied, and writers of different headers must let \
             the request go"
        );
    }

    // @behavior NW-277
    #[test]
    fn a_written_value_goes_without_the_blanks_around_it() {
        let under = |value: &str| {
            sent_under(
                vec![rewriting(
                    vec![rewrite(&[("x-team", Some(value))])],
                    vec![sets(&[("x-key", value)])],
                )],
                Scheme::Https,
                "exact.example.com",
                &[("x-team", b"guest")],
            )
        };
        let set = |value: &[u8]| {
            Ok((
                vec![("x-team".to_string(), value.to_vec())],
                vec![("x-key".to_string(), value.to_vec())],
            ))
        };
        assert_eq!(
            [
                under("k3y\r\n"),
                under("k3y\n\n"),
                under("\t k 3y \r\n"),
                under("k3y\n \t"),
                under(" \r\n"),
                under("k\r\ney"),
                under("\nk3y"),
            ],
            [
                set(b"k3y"),
                set(b"k3y"),
                set(b"k 3y"),
                set(b"k3y"),
                Ok((vec![("x-team".to_string(), b"guest".to_vec())], Vec::new())),
                Err(HttpError::Denied),
                Err(HttpError::Denied),
            ],
            "a rewrite's or credential's value must go without the spaces and tabs around it and \
             the line breaks it ends in, set nothing when only those, and refuse the request when \
             it holds a line break before other bytes"
        );
    }

    // @behavior NW-278
    #[test]
    fn a_credential_is_handed_the_request_as_the_rewrites_left_it() {
        let credential: Arc<dyn crate::egress::Credential> =
            Arc::new(|request: &crate::egress::Request<'_>| {
                let tenant = request
                    .headers
                    .iter()
                    .filter(|(name, _)| *name == "x-tenant")
                    .map(|(_, value)| value.to_vec())
                    .collect::<Vec<_>>();
                Ok(Some(vec![(
                    "authorization".to_string(),
                    crate::egress::Secret::new([b"Bearer ".as_slice(), &tenant.concat()].concat()),
                )]))
            });
        let sent = sent_under(
            vec![rewriting(
                vec![rewrite(&[("x-tenant", Some("acme"))])],
                vec![credential],
            )],
            Scheme::Https,
            "exact.example.com",
            &[("x-tenant", b"guest"), ("x-tenant", b"other")],
        );
        assert_eq!(
            sent.map(|(_, credentials)| credentials),
            Ok(vec![("authorization".to_string(), b"Bearer acme".to_vec())]),
            "a credential must read the request as the header rewrites left it, not as the              guest sent it"
        );
    }

    // @behavior NW-279
    #[test]
    fn a_response_header_carrying_a_credentials_value_never_reaches_the_guest() {
        let response = Response {
            head: ResponseHead {
                status: 200,
                headers: vec![
                    ("x-echo".to_string(), b"seen Bearer s3cret here".to_vec()),
                    ("x-echo".to_string(), b"kobako-token".to_vec()),
                    ("content-type".to_string(), b"text/plain".to_vec()),
                    ("x-part".to_string(), b"s3cret".to_vec()),
                ],
            },
            body: http_body_util::Empty::new()
                .map_err(|never| match never {})
                .boxed_unsync(),
            connection: Connection::default(),
        };
        let filtered = without_secrets(
            response,
            &[
                crate::egress::Secret::new("Bearer s3cret"),
                crate::egress::Secret::new(""),
            ],
        );
        assert_eq!(
            filtered.head.headers,
            vec![
                ("x-echo".to_string(), b"kobako-token".to_vec()),
                ("content-type".to_string(), b"text/plain".to_vec()),
                ("x-part".to_string(), b"s3cret".to_vec()),
            ],
            "a response header whose value holds a value a credential set must be removed, and              every other header must reach the guest"
        );
    }

    // @behavior NW-294
    #[test]
    fn a_request_that_fails_before_its_body_streams_lets_the_body_go() {
        let mut entry = Builder::default();
        entry.endpoint(Endpoint::new("api.example.com", 443).unwrap());
        let egress = Egress::new("api", Arc::new(entry)).unwrap();
        // The seam keeps the request, as one asking for TLS with none to use
        // never makes its body a stream.
        let net =
            Invocation::for_egress(&egress, Arc::new(HostInet), Arc::<RecordsSent>::default());
        let body = RequestBody::new();
        let mut request = OutgoingRequest::new("POST", Scheme::Https, "api.example.com:443");
        request.body = body.clone();
        let wrote = body.write(b"hello");
        let exchange = net
            .send(&prepare_creds(&[], None), request)
            .expect("an endpoint names the authority");
        let failed = settled(&exchange).err();
        assert_eq!(
            (wrote, failed, body.is_drained(), body.write(b"more")),
            (
                Ok(5),
                Some(HttpError::Internal),
                true,
                Err(Errno::BrokenPipe)
            ),
            "a request failing before anything streams its body must free the 5 bytes written, \
             so a flush is done, and answer EPIPE to a later write"
        );
    }

    #[test]
    fn a_finished_body_a_policy_read_is_sent_as_the_same_bytes() {
        let body = RequestBody::from_bytes(b"{}");
        let read = body
            .finished_bytes()
            .expect("a body built whole is finished");
        let mut streamed = Box::pin(StreamedBody(body.clone()));
        let (hint, ended) = (streamed.size_hint().exact(), streamed.is_end_stream());
        let mut cx = Context::from_waker(Waker::noop());
        let sent = match streamed.as_mut().poll_frame(&mut cx) {
            Poll::Ready(Some(Ok(frame))) => frame.into_data().ok(),
            _ => None,
        };
        assert_eq!(
            (
                sent.as_ref().map(|sent| sent.as_ptr()),
                sent,
                hint,
                ended,
                body.finished_bytes().map(|left| left.len()),
            ),
            (Some(read.as_ptr()), Some(read), Some(2), false, Some(0)),
            "a finished request body a policy read must be sent as those same bytes, its \
             length known before it is sent and nothing left after"
        );
    }

    // @behavior NW-116
    #[test]
    fn a_body_holds_one_socket_buffer_until_the_guest_reads() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let size = 1 << 20;
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = [0; 1024];
            let _ = stream.read(&mut head);
            let header = format!("HTTP/1.1 200 OK\r\ncontent-length: {size}\r\n\r\n");
            stream.write_all(header.as_bytes()).unwrap();
            let body = (0..=250u8).cycle().take(size).collect::<Vec<_>>();
            let _ = stream.write_all(&body);
        });
        let net = network(vec![Endpoint::new("127.0.0.1", port).unwrap()]);
        let exchange = net
            .send(
                &prepare_creds(&[], Some(16 * 1024)),
                greeting_request(&format!("127.0.0.1:{port}")),
            )
            .expect("an endpoint names the authority");
        // Each look moves the exchange on, as its guest's poll does, until a
        // frame waits for room in the body's full buffer.
        crate::sched::testing::wait_until("a frame waiting for room in the body's buffer", || {
            exchange.state().frame.is_some()
        });
        let held = {
            let state = exchange.state();
            state.body.len() + state.frame.as_ref().map_or(0, Vec::len)
        };
        let mut body = Vec::new();
        let mut buf = [0; 4096];
        let started = std::time::Instant::now();
        while body.len() < size && started.elapsed() < Duration::from_secs(10) {
            match exchange.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => body.extend_from_slice(&buf[..n]),
                Err(_) => thread::sleep(Duration::from_millis(1)),
            }
        }
        server.join().unwrap();
        let expected = (0..=250u8).cycle().take(size).collect::<Vec<_>>();
        assert!(
            held <= MAX_SOCKET_BUFFER + MAX_READ_BUFFER && body == expected,
            "a 1 MiB body the guest has not read, under a 16 KiB memory_limit, must hold no \
             more than one socket buffer and one read, then reach the guest whole and in \
             order; held {held}, got {} bytes",
            body.len()
        );
    }

    /// A seam that never answers, holding each request it is handed.
    struct NeverAnswers;

    impl Outbound for NeverAnswers {
        fn send_request(&self, request: OutgoingRequest, _: Connector) -> ResponseFuture {
            Box::pin(async move {
                let _held = request;
                std::future::pending().await
            })
        }
    }

    /// A seam that dials the request's authority, then never answers.
    struct DialsThenWaits;

    impl Outbound for DialsThenWaits {
        fn send_request(&self, request: OutgoingRequest, connector: Connector) -> ResponseFuture {
            Box::pin(async move {
                let _held = request;
                let _connection = connector.dial().await?;
                connector.finish_connect();
                std::future::pending().await
            })
        }
    }

    /// A seam that dials the request's authority, then reads the connection a
    /// byte at a time, counting each, and never answers.
    struct ReadsEachByte(Arc<AtomicUsize>);

    impl Outbound for ReadsEachByte {
        fn send_request(&self, request: OutgoingRequest, connector: Connector) -> ResponseFuture {
            let reads = self.0.clone();
            Box::pin(async move {
                let _held = request;
                let mut connection = connector.dial().await?;
                connector.finish_connect();
                let mut byte = [0; 1];
                loop {
                    let mut buf = tokio::io::ReadBuf::new(&mut byte);
                    poll_fn(|cx| {
                        tokio::io::AsyncRead::poll_read(Pin::new(&mut connection), cx, &mut buf)
                    })
                    .await
                    .map_err(|_| HttpError::Internal)?;
                    if buf.filled().is_empty() {
                        std::future::pending::<()>().await;
                    }
                    reads.fetch_add(1, Ordering::SeqCst);
                }
            })
        }
    }

    // A peer that keeps the connection readable, as one sending endless
    // informational responses, must not hold one look at the request: the
    // look returns after its budget, and the request wakes its own wait.
    // @behavior NW-256
    #[test]
    fn one_look_at_a_request_reads_its_connection_at_most_128_times() {
        const SENT: usize = 16 * 1024;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (go, gone) = std::sync::mpsc::channel::<()>();
        let (done, finished) = std::sync::mpsc::channel::<()>();
        let peer = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let informational = b"HTTP/1.1 102 Processing\r\n\r\n".repeat(SENT);
            // Sent once the request connected, so no look before the
            // measured ones reads it.
            let _ = gone.recv_timeout(Duration::from_secs(10));
            stream.write_all(&informational[..SENT]).unwrap();
            let _ = finished.recv_timeout(Duration::from_secs(10));
        });
        let mut entry = Builder::default();
        entry.endpoint(
            Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        );
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let seam = Arc::new(ReadsEachByte(reads.clone()));
        let net = Invocation::for_egress(&egress, Arc::new(HostInet), seam);
        let exchange = net
            .send(
                &prepare_creds(&[], None),
                greeting_request(&format!("127.0.0.1:{port}")),
            )
            .expect("the endpoint names the authority");
        // Each look moves the request on, as its guest's poll does.
        crate::sched::testing::wait_until("the request connecting to the peer", || {
            let _ = exchange.response();
            exchange.connected_at.get().is_some()
        });
        let _ = go.send(());
        // Once the reactor queued every byte the peer sent, the connection
        // stays readable for each look that follows.
        let upstreams = net.tcp_sockets().to_vec();
        crate::sched::testing::wait_until("the reactor queueing every byte the peer sent", || {
            upstreams.iter().any(|upstream| upstream.unread() == SENT)
        });
        let (mut most, mut last) = (0, reads.load(Ordering::SeqCst));
        let give_up = Instant::now() + crate::sched::testing::MAX_WAIT;
        let answer = crate::wait::do_poll(
            || Some(give_up),
            |table| {
                crate::wait::poll_wait(&exchange.wait, table);
                let _ = exchange.response();
                let now = reads.load(Ordering::SeqCst);
                most = most.max(now - last);
                last = now;
                (now >= SENT).then_some(())
            },
        );
        let _ = done.send(());
        peer.join().unwrap();
        assert_eq!(
            (answer, most),
            (Ok(Some(())), 128),
            "a request whose connection holds 16 KiB read a byte at a time must read at most 128 \
             times in each look, and wake its own wait until every byte is read, got {} of \
             {SENT} bytes",
            reads.load(Ordering::SeqCst)
        );
    }

    /// A seam that dials the request's authority, reads its first `0` bytes a
    /// byte at a time, then takes what the body holds, and never answers.
    struct ReadsThenTakesTheBody(usize);

    impl Outbound for ReadsThenTakesTheBody {
        fn send_request(&self, request: OutgoingRequest, connector: Connector) -> ResponseFuture {
            let first = self.0;
            Box::pin(async move {
                let mut connection = connector.dial().await?;
                connector.finish_connect();
                let mut byte = [0; 1];
                for _ in 0..first {
                    let mut buf = tokio::io::ReadBuf::new(&mut byte);
                    poll_fn(|cx| {
                        tokio::io::AsyncRead::poll_read(Pin::new(&mut connection), cx, &mut buf)
                    })
                    .await
                    .map_err(|_| HttpError::Internal)?;
                }
                let _part = poll_fn(|cx| request.body.poll_part(cx)).await;
                std::future::pending().await
            })
        }
    }

    // A wait for room in a request body is a wait on the request: its first
    // look spends the budget and leaves a wake, which must reach the wait.
    // @behavior NW-256
    #[test]
    fn a_wait_for_room_in_a_request_body_wakes_to_the_look_its_budget_cut_short() {
        const SENT: usize = 1024;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (go, gone) = std::sync::mpsc::channel::<()>();
        let (done, finished) = std::sync::mpsc::channel::<()>();
        let peer = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            // Sent once the body is full, so no look before the wait reads it.
            let _ = gone.recv_timeout(Duration::from_secs(10));
            stream.write_all(&[b'x'; SENT]).unwrap();
            let _ = finished.recv_timeout(Duration::from_secs(10));
        });
        let mut entry = Builder::default();
        entry.endpoint(
            Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        );
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let seam = Arc::new(ReadsThenTakesTheBody(SENT));
        let net = Invocation::for_egress(&egress, Arc::new(HostInet), seam);
        let body = RequestBody::new();
        let mut request = greeting_request(&format!("127.0.0.1:{port}"));
        request.body = body.clone();
        let creds = prepare_creds(&[], None);
        let exchange = net
            .send(&creds, request)
            .expect("the endpoint names the authority");
        crate::sched::testing::wait_until("the request connecting to the peer", || {
            let _ = exchange.response();
            exchange.connected_at.get().is_some()
        });
        assert_eq!(
            body.write(&vec![0; MAX_SOCKET_BUFFER]),
            Ok(MAX_SOCKET_BUFFER),
            "a request body the seam has not touched must take one whole socket buffer"
        );
        let _ = go.send(());
        let upstreams = net.tcp_sockets().to_vec();
        crate::sched::testing::wait_until("the reactor queueing every byte the peer sent", || {
            upstreams.iter().any(|upstream| upstream.unread() == SENT)
        });
        let file = body.alloc_file(&creds);
        let give_up = Instant::now() + crate::sched::testing::MAX_WAIT;
        let room = crate::wait::do_poll(
            || Some(give_up),
            |table| file.poll(table).is_ready_for(PollMask::OUT).then_some(()),
        );
        let _ = done.send(());
        peer.join().unwrap();
        assert_eq!(
            room,
            Ok(Some(())),
            "a guest waiting for room in a full request body, whose seam reads {SENT} queued \
             bytes a byte at a time before it takes the body, must wake to each look its \
             budget cut short until the seam takes the body"
        );
    }

    /// The answer `exchange` settles on, once it settles. Ten seconds is far
    /// past any timeout these tests set, so an exchange still unsettled then
    /// is one no timeout was left to end.
    fn settled(exchange: &Exchange) -> Result<ResponseHead, HttpError> {
        let give_up = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            match exchange.response() {
                Some(answer) => break answer,
                None if std::time::Instant::now() < give_up => {
                    thread::sleep(Duration::from_millis(1))
                }
                None => panic!(
                    "the exchange never settled in ten seconds; its dial {}, so a connected one \
                     lost its first-byte timeout and an unconnected one its socket's wake",
                    match exchange.connected_at.get() {
                        Some(_) => "connected",
                        None => "never connected",
                    }
                ),
            }
        }
    }

    // @behavior NW-205
    #[test]
    fn a_request_past_its_connect_or_first_byte_timeout_answers_that_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // Each request's network lives as long as the test: the Invocation's
        // end aborts what it still holds.
        let nets = std::cell::RefCell::new(Vec::new());
        let timed = |seam: Arc<dyn Outbound>, timeouts: Timeouts| {
            let mut entry = Builder::default();
            entry.endpoint(
                Endpoint::new("127.0.0.1", port)
                    .unwrap()
                    .with_addresses(vec![crate::egress::Addresses::Local]),
            );
            let egress = Egress::new("web", Arc::new(entry)).unwrap();
            let net = Invocation::for_egress(&egress, Arc::new(HostInet), seam);
            let mut request = greeting_request(&format!("127.0.0.1:{port}"));
            request.timeouts = timeouts;
            let exchange = net
                .send(&prepare_creds(&[], None), request)
                .expect("the endpoint names the authority");
            nets.borrow_mut().push(net);
            exchange
        };
        let at_once = Some(Duration::ZERO);
        let unconnected = timed(
            Arc::new(NeverAnswers),
            Timeouts {
                connect: at_once,
                ..Timeouts::default()
            },
        );
        let unanswered = timed(
            Arc::new(DialsThenWaits),
            Timeouts {
                first_byte: at_once,
                ..Timeouts::default()
            },
        );
        let sent = Instant::now();
        let unset = timed(Arc::new(NeverAnswers), Timeouts::default());
        let unset_bound = unset
            .deadline()
            .map(|at| at.saturating_duration_since(sent).as_secs());
        let unset_head = timed(Arc::new(DialsThenWaits), Timeouts::default());
        let give_up = Instant::now() + Duration::from_secs(10);
        let connected = loop {
            // Each look moves the request on, as its guest's poll does.
            let _ = unset_head.response();
            match unset_head.connected_at.get() {
                Some(at) => break *at,
                None if Instant::now() < give_up => thread::sleep(Duration::from_millis(1)),
                None => panic!(
                    "the request never connected to the loopback listener in ten seconds and \
                     answered {:?}: an answer names why its dial failed, none that its socket \
                     was never woken",
                    unset_head.response()
                ),
            }
        };
        let unset_head_bound = unset_head
            .deadline()
            .map(|at| at.saturating_duration_since(connected).as_secs());
        assert_eq!(
            (
                settled(&unconnected).err(),
                settled(&unanswered).err(),
                unset_bound,
                unset.response(),
                unset_head_bound,
                unset_head.response()
            ),
            (
                Some(HttpError::ConnectionTimeout),
                Some(HttpError::ConnectionReadTimeout),
                Some(600),
                None,
                Some(600),
                None
            ),
            "a request whose connect outlasts its connect timeout must answer connection-timeout, \
             one connected whose head outlasts its first-byte timeout connection-read-timeout, \
             and one setting no timeout must wait on, its connect bounded 600 seconds after it \
             was sent and its head 600 seconds after it connected"
        );
    }

    // @behavior NW-295
    #[test]
    fn a_body_written_past_its_response_head_meets_no_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            (&stream)
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\n")
                .unwrap();
            // Hold the connection open until the client lets it go.
            let _ = reader.read_to_end(&mut Vec::new());
        });
        let net = network(vec![
            Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        ]);
        let body = RequestBody::new();
        let mut request = OutgoingRequest::new("POST", Scheme::Http, format!("127.0.0.1:{port}"));
        request.body = body.clone();
        request.timeouts.between_bytes = Some(Duration::ZERO);
        let exchange = net
            .send(&prepare_creds(&[], None), request)
            .expect("the endpoint names the authority");
        let give_up = Instant::now() + Duration::from_secs(10);
        // Only the body is looked at, as a guest still writing it does.
        while lock(&exchange.state).phase == Phase::Sending {
            assert!(Instant::now() < give_up, "a loopback server's head arrives");
            body.write(b"").expect("the body is open");
            thread::sleep(Duration::from_millis(1));
        }
        let answered = matches!(lock(&exchange.state).phase, Phase::Answered(_));
        let wrote = [body.write(b"late"), body.write(b"more")];
        let due = body.deadline();
        exchange.release();
        server.join().unwrap();
        assert_eq!(
            (answered, wrote, due),
            (true, [Ok(4), Ok(4)], None),
            "a request body still written once its response's head arrived must take each write \
             past a between-bytes timeout of zero, which bounds only a read of the response"
        );
    }

    /// A request whose body streams to a server played by the test's own
    /// thread, which reads a page only as the client can send no more.
    struct Upload {
        exchange: Arc<Exchange>,
        body: Arc<RequestBody>,
        peer: std::net::TcpStream,
        received: Vec<u8>,
        net: Invocation,
    }

    /// The host's network, with a send buffer too small for a whole upload:
    /// a host that sizes one by itself, as Linux does, may take it all.
    struct SmallSendBuffer;

    impl Stack for SmallSendBuffer {
        fn connect(&self, addr: SocketAddr) -> io::Result<std::net::TcpStream> {
            let stream = HostInet.connect(addr)?;
            socket2::SockRef::from(&stream).set_send_buffer_size(8 * 1024)?;
            Ok(stream)
        }
    }

    impl crate::net::Resolver for SmallSendBuffer {
        fn resolve(&self, name: &str) -> crate::net::Resolving {
            crate::net::Resolver::resolve(&HostInet, name)
        }
    }

    impl Upload {
        const SIZE: usize = 1 << 20;

        /// One whose server read its head, and answered nothing yet.
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            socket2::SockRef::from(&listener)
                .set_recv_buffer_size(8 * 1024)
                .unwrap();
            let port = listener.local_addr().unwrap().port();
            let mut entry = Builder::default();
            entry.endpoint(
                Endpoint::new("127.0.0.1", port)
                    .unwrap()
                    .with_addresses(vec![crate::egress::Addresses::Local]),
            );
            let egress = Egress::new("web", Arc::new(entry)).unwrap();
            let net = Invocation::for_egress(
                &egress,
                Arc::new(SmallSendBuffer),
                Arc::new(HyperOutbound::through(&HostInet)),
            );
            let body = RequestBody::new();
            let mut request =
                OutgoingRequest::new("POST", Scheme::Http, format!("127.0.0.1:{port}"));
            request.body = body.clone();
            let exchange = net
                .send(&prepare_creds(&[], None), request)
                .expect("the endpoint names the authority");
            let (mut peer, _) = listener.accept().unwrap();
            peer.set_nonblocking(true).unwrap();
            crate::sched::testing::wait_until("the request's head sent", || {
                exchange.poll_sending();
                peer.read(&mut [0; 1024]).is_ok()
            });
            Self {
                exchange,
                body,
                peer,
                received: Vec::new(),
                net,
            }
        }

        /// Have the server read a page, if one arrived.
        fn read_a_page(&mut self) {
            let mut page = [0; 4096];
            if let Ok(n) = self.peer.read(&mut page) {
                self.received.extend_from_slice(&page[..n]);
            }
        }

        /// Write until the body takes no more, its server reading none.
        #[cfg(not(windows))]
        fn write_some(&self) {
            crate::sched::testing::wait_until("the body full", || {
                self.exchange.poll_sending();
                self.body.write(&[b'x'; 4096]) == Err(Errno::WouldBlock)
            });
        }

        /// Write the whole body, answering whether the host still holds some.
        fn write_whole(&mut self) -> bool {
            let mut left = Self::SIZE;
            crate::sched::testing::wait_until("the whole body written", || {
                self.exchange.poll_sending();
                match self.body.write(&vec![b'x'; left.min(MAX_SOCKET_BUFFER)]) {
                    Ok(n) => left -= n,
                    Err(err) => {
                        assert_eq!(err, Errno::WouldBlock, "a write to an open request body");
                        self.read_a_page();
                    }
                }
                left == 0
            });
            !self.body.is_drained()
        }

        /// Flush the body, end the Invocation, and answer how much of the body
        /// its server read by the connection's end.
        fn flush_and_end(mut self) -> usize {
            crate::sched::testing::wait_until("the flush done", || {
                self.exchange.poll_sending();
                let drained = self.body.is_drained();
                if !drained {
                    self.read_a_page();
                }
                drained
            });
            self.exchange.release();
            drop(self.net);
            self.peer.set_nonblocking(false).unwrap();
            let _ = self.peer.read_to_end(&mut self.received);
            self.received.iter().filter(|&&byte| byte == b'x').count()
        }
    }

    // Whatever the client still holds as its flush ends is lost with the
    // Invocation, so the server reads the whole only from a flush that waited.
    // @behavior NW-297
    #[test]
    fn a_flushed_request_body_reaches_its_server_though_the_invocation_ends() {
        let mut upload = Upload::start();
        upload
            .peer
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
            .unwrap();
        let held = upload.write_whole();
        assert_eq!(
            (held, upload.flush_and_end()),
            (true, Upload::SIZE),
            "a flush of a 1 MiB request body its server has not read must wait while kobako \
             holds any of it, and the server must read every byte though the invocation ends \
             once the flush is done"
        );
    }

    // The response fits what the host holds of one, so the connection meets its
    // reset with a write still waiting and the response not handed over.
    // @behavior NW-298
    #[cfg(not(windows))]
    #[test]
    fn a_flush_ends_once_the_connection_did_though_its_response_waits_to_be_read() {
        let mut upload = Upload::start();
        upload.write_some();
        let head = b"HTTP/1.1 200 OK\r\ncontent-length: 100000\r\n\r\n";
        let mut left = [&head[..], &[b'y'; 100_000]].concat();
        crate::sched::testing::wait_until("the whole response read off the connection", || {
            let sent = upload.peer.write(&left).unwrap_or(0);
            left.drain(..sent);
            upload.exchange.poll_sending();
            let state = lock(&upload.exchange.state);
            let held = state.body.len() + state.frame.as_ref().map_or(0, Vec::len);
            left.is_empty() && held == 100_000
        });
        drop(upload.peer);
        crate::sched::testing::wait_until(
            "a flush of a request body to end once its server reset the connection, its response \
             not read yet",
            || {
                upload.exchange.poll_sending();
                upload.body.is_drained()
            },
        );
    }

    // @behavior NW-296
    #[test]
    fn a_request_body_is_sent_on_while_its_response_waits_to_be_read() {
        let mut upload = Upload::start();
        let _ = upload
            .peer
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 10000000\r\n\r\n");
        crate::sched::testing::wait_until("a frame waiting for room in the body's buffer", || {
            let _ = upload.peer.write(&[b'y'; 4096]);
            upload.exchange.poll_sending();
            lock(&upload.exchange.state).frame.is_some()
        });
        upload.write_whole();
        assert_eq!(
            upload.flush_and_end(),
            Upload::SIZE,
            "a 1 MiB request body must reach its server whole while the response, past what the \
             host holds of it, waits for the guest to read any"
        );
    }

    /// What a guest still writing its body reads of `response`, whose server
    /// resets the connection behind it: the bytes, and how they ended; then
    /// how its writes ended.
    #[cfg(not(windows))]
    fn read_past_a_reset(response: &[u8]) -> (Vec<u8>, Result<usize, Errno>, Errno) {
        let mut upload = Upload::start();
        upload.write_some();
        upload.peer.write_all(response).unwrap();
        socket2::SockRef::from(&upload.peer)
            .set_linger(Some(Duration::ZERO))
            .unwrap();
        let Upload {
            exchange,
            body,
            peer,
            net: _net,
            ..
        } = upload;
        drop(peer);
        let mut wrote = Errno::WouldBlock;
        crate::sched::testing::wait_until("the writes refused", || {
            exchange.poll_sending();
            wrote = body.write(&[b'x'; 4096]).err().unwrap_or(wrote.clone());
            wrote != Errno::WouldBlock
        });
        let (mut read, mut buf) = (Vec::new(), [0; 64]);
        loop {
            match exchange.read(&mut buf) {
                Ok(n) if n > 0 => read.extend_from_slice(&buf[..n]),
                ended => return (read, ended, wrote),
            }
        }
    }

    // Windows discards what arrived once the peer resets.
    // @behavior NW-298
    #[cfg(not(windows))]
    #[test]
    fn a_response_ahead_of_a_reset_is_read_and_one_it_cut_short_fails() {
        assert_eq!(
            [
                read_past_a_reset(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok"),
                read_past_a_reset(b"HTTP/1.1 200 OK\r\n\r\nok"),
            ],
            [
                (b"ok".to_vec(), Ok(0), Errno::BrokenPipe),
                (
                    b"ok".to_vec(),
                    Err(Errno::ConnectionReset),
                    Errno::BrokenPipe
                ),
            ],
            "a server that answers, then resets the connection with the request's body unread, \
             must leave a sized response whole, end one no length bounds with ECONNRESET rather \
             than as if whole, and refuse the rest of the body with EPIPE"
        );
    }

    // @behavior NW-205
    #[test]
    fn a_body_whose_next_part_outlasts_its_timeout_fails_its_read() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            for _ in 0..2 {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 2 {
                    line.clear();
                }
                (&stream)
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\n")
                    .unwrap();
                // Hold the connection open with the body unsent until the
                // client lets it go.
                let _ = reader.read_line(&mut line);
            }
        });
        let net = network(vec![
            Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        ]);
        let mut request = greeting_request(&format!("127.0.0.1:{port}"));
        request.timeouts.between_bytes = Some(Duration::ZERO);
        let cred = prepare_creds(&[], None);
        let exchange = net
            .send(&cred, request)
            .expect("the endpoint names the authority");
        let head = settled(&exchange).map(|head| head.status);
        let mut buf = [0; 8];
        let read = exchange.read(&mut buf);
        let readable = exchange.alloc_body_file(&cred).poll(None) == PollMask::IN;
        exchange.release();
        let sent = Instant::now();
        let unset = net
            .send(&cred, greeting_request(&format!("127.0.0.1:{port}")))
            .expect("the endpoint names the authority");
        let unset_head = settled(&unset).map(|head| head.status);
        let unset_bound = unset
            .deadline()
            .map(|at| at.saturating_duration_since(sent).as_secs());
        unset.release();
        server.join().unwrap();
        assert_eq!(
            (head, read, readable, unset_head, unset_bound),
            (Ok(200), Err(Errno::TimedOut), true, Ok(200), Some(600)),
            "a body whose next part outlasts its between-bytes timeout must fail its read as \
             ETIMEDOUT once its head arrived, and its file must poll readable so a waiting \
             reader meets that failure; a body setting no timeout must bound its wait 600 \
             seconds after its head"
        );
    }

    // @behavior NW-302
    #[test]
    fn a_wait_for_the_bodys_next_part_starts_as_its_guest_waits() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            (&stream)
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nhello")
                .unwrap();
            // Hold the connection open with the rest unsent until the client
            // lets it go.
            let _ = reader.read_line(&mut line);
        });
        let net = network(vec![
            Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_addresses(vec![crate::egress::Addresses::Local]),
        ]);
        let exchange = net
            .send(
                &prepare_creds(&[], None),
                greeting_request(&format!("127.0.0.1:{port}")),
            )
            .expect("the endpoint names the authority");
        let head = settled(&exchange).map(|head| head.status);
        let mut buf = [0; 8];
        let give_up = Instant::now() + Duration::from_secs(10);
        let part = loop {
            match exchange.read(&mut buf) {
                Err(Errno::WouldBlock) if Instant::now() < give_up => {
                    thread::sleep(Duration::from_millis(1));
                }
                part => break part,
            }
        };
        // The guest is busy with the part, looking at nothing.
        thread::sleep(Duration::from_millis(5));
        let looked = Instant::now();
        let next = exchange.read(&mut buf);
        let looked_by = Instant::now();
        thread::sleep(Duration::from_millis(5));
        let due = exchange.deadline().expect("the guest waits for a part");
        exchange.release();
        server.join().unwrap();
        assert_eq!(
            (head, part, next),
            (Ok(200), Ok(5), Err(Errno::WouldBlock)),
            "a body whose server holds its rest back must read the part that came, then nothing yet"
        );
        assert!(
            (looked + DEFAULT_TIMEOUT..=looked_by + DEFAULT_TIMEOUT).contains(&due),
            "the timeout between a body's parts must run from the guest's first look that found \
             nothing, neither from the part before it nor from a later look"
        );
    }

    /// A body that never ends, a frame ready at every poll.
    struct NeverEnds;

    impl Body for NeverEnds {
        type Data = Bytes;
        type Error = HttpError;

        fn poll_frame(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Bytes>, HttpError>>> {
            Poll::Ready(Some(Ok(http_body::Frame::data(Bytes::from_static(
                &[0; 1024],
            )))))
        }
    }

    /// A seam answering each request at once with an endless body.
    struct StreamsEndlessly;

    impl Outbound for StreamsEndlessly {
        fn send_request(&self, _: OutgoingRequest, _: Connector) -> ResponseFuture {
            Box::pin(async {
                Ok(Response {
                    head: ResponseHead {
                        status: 200,
                        headers: Vec::new(),
                    },
                    body: NeverEnds.boxed_unsync(),
                    connection: Connection::default(),
                })
            })
        }
    }

    // The guest lets the exchange go with a body that never ends still
    // filling. The exchange held the only charge, so the next request is
    // answered only if nothing of the exchange outlived the guest's hold.
    // @behavior NW-082
    #[test]
    fn an_exchange_let_go_while_its_body_fills_leaves_later_requests_answered() {
        let mut entry = Builder::default();
        entry.endpoint(Endpoint::new("api.example.com", 80).unwrap());
        let egress = Egress::new("api", Arc::new(entry)).unwrap();
        let stack = Arc::new(CountsDials::default());
        let net = Invocation::new(&[&egress], stack.clone(), stack, Some(1), None)
            .expect("the endpoints compile")
            .with_outbound(Arc::new(StreamsEndlessly));
        let cred = prepare_creds(&[], None);
        let send = || {
            net.send(
                &cred,
                OutgoingRequest::new("GET", Scheme::Http, "api.example.com:80"),
            )
        };
        let status = |exchange: &Exchange| exchange.response().map(|head| head.map(|h| h.status));
        let exchange =
            send().unwrap_or_else(|_| panic!("the count has room for the first request"));
        let (answered, read) = (status(&exchange), exchange.read(&mut [0; 1]));
        drop(exchange);
        let next = send().map(|next| status(&next));
        assert_eq!(
            (answered, read, next),
            (Some(Ok(200)), Ok(1), Ok(Some(Ok(200)))),
            "with an open_connection_limit of 1, a request sent after the guest dropped an \
             exchange whose endless body was still filling must be admitted and answered, so \
             nothing of the exchange outlives the guest's hold"
        );
    }
}
