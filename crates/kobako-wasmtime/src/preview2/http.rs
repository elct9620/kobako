//! What the Wasm Driver answers each `wasi:http` import a client makes. A
//! request the guest builds is handed to the Invocation's L7 proxy, which
//! judges it on the guest thread and sends it through the outbound seam; until
//! a Grant gives the guest the network, `handle` answers `HTTP-request-denied`,
//! as a host that sends nothing does.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kobako_runtime::net::{self, Exchange, FieldError, RequestBody};
use wasmtime::component::Resource;

use super::bindings::wasi::http::outgoing_handler;
use super::bindings::wasi::http::types::{
    self, DnsErrorPayload, ErrorCode, HeaderError, Method, Scheme, TlsAlertReceivedPayload,
};
use super::error;
use super::io::{self, InputStream, OutputStream, Pollable, SharedFile, Stream};
use super::table;
use super::{to_nanos, unoffered_error};
use crate::invocation::Invocation;

/// A request's body and whether the guest asked for it, shared between the
/// request and the `outgoing-body` its `body` hands out.
pub(crate) struct BodyLink {
    body: Arc<RequestBody>,
    handed: AtomicBool,
}

/// A request the guest is building.
pub(crate) struct Request {
    method: Method,
    scheme: Option<Scheme>,
    authority: Option<String>,
    path_with_query: Option<String>,
    headers: Arc<net::Fields>,
    link: Arc<BodyLink>,
    /// The options `handle` was given.
    timeouts: net::Timeouts,
}

impl Request {
    /// The room its method, authority, path, and headers take together, as
    /// a server's header buffer holds the request line beside the headers.
    fn room(&self) -> usize {
        let method = match &self.method {
            Method::Other(other) => other.len(),
            _ => 0,
        };
        method
            + self.authority.as_ref().map_or(0, String::len)
            + self.path_with_query.as_ref().map_or(0, String::len)
            + self.headers.room()
    }
}

/// Where a `future-incoming-response` stands.
pub(crate) enum FutureState {
    /// Sent, with the file its response's arrival wakes, made as it leaves.
    Sent(Arc<Exchange>, SharedFile),
    /// Its response was taken.
    Taken,
}

/// A header or trailer list, which the guest may change only while it is
/// `mutable`.
pub struct Fields {
    pub(crate) entries: Arc<net::Fields>,
    pub(crate) mutable: bool,
}

pub struct OutgoingRequest(pub(crate) Request);

pub struct OutgoingBody {
    pub(crate) link: Arc<BodyLink>,
    /// Whether its stream was handed out.
    pub(crate) stream_handed: bool,
}

pub struct FutureIncomingResponse(pub(crate) FutureState);

/// The timeouts a request is handled with.
#[derive(Default)]
pub struct RequestOptions(pub(crate) net::Timeouts);

/// A response whose head its exchange holds once.
pub struct IncomingResponse {
    pub(crate) status: u16,
    pub(crate) exchange: Arc<Exchange>,
    /// Whether its body was handed out.
    pub(crate) consumed: bool,
}

pub struct IncomingBody {
    pub(crate) exchange: Arc<Exchange>,
    /// Whether its stream was handed out.
    pub(crate) stream_handed: bool,
}

pub struct FutureTrailers {
    /// Whether `get` answered.
    pub(crate) taken: bool,
}

/// The `header-error` a refused header answers.
impl From<FieldError> for HeaderError {
    fn from(err: FieldError) -> Self {
        match err {
            FieldError::Forbidden => Self::Forbidden,
            _ => Self::InvalidSyntax,
        }
    }
}

/// The error code a request's failure answers, carrying no host text.
impl From<net::HttpError> for ErrorCode {
    fn from(err: net::HttpError) -> Self {
        match err {
            net::HttpError::Denied => Self::HttpRequestDenied,
            // wasmtime-wasi-http answers a lookup that failed this way.
            net::HttpError::DnsError => Self::DnsError(DnsErrorPayload {
                rcode: Some("address not available".to_string()),
                info_code: None,
            }),
            net::HttpError::DestinationUnavailable => Self::DestinationUnavailable,
            net::HttpError::ConnectionRefused => Self::ConnectionRefused,
            net::HttpError::ConnectionTimeout => Self::ConnectionTimeout,
            net::HttpError::ConnectionReadTimeout => Self::ConnectionReadTimeout,
            net::HttpError::ConnectionTerminated => Self::ConnectionTerminated,
            net::HttpError::ResponseIncomplete => Self::HttpResponseIncomplete,
            net::HttpError::ProtocolError => Self::HttpProtocolError,
            net::HttpError::ConnectionLimitReached => Self::ConnectionLimitReached,
            net::HttpError::TlsCertificate => Self::TlsCertificateError,
            net::HttpError::TlsAlertReceived(alert_id) => {
                Self::TlsAlertReceived(TlsAlertReceivedPayload {
                    alert_id: Some(alert_id),
                    alert_message: None,
                })
            }
            net::HttpError::TlsProtocol => Self::TlsProtocolError,
            _ => Self::InternalError(None),
        }
    }
}

/// What `future-incoming-response.get` answers: none yet, taken, or the
/// response or the failure that ended the request.
type ResponseAnswer = Option<Result<Result<Resource<IncomingResponse>, ErrorCode>, ()>>;

/// What `future-trailers.get` answers: none yet, taken, or the trailers or
/// the failure that ended the body.
type TrailersAnswer = Option<Result<Result<Option<Resource<Fields>>, ErrorCode>, ()>>;

/// The `header-error` a refused change answers; a list past `MAX_FIELD_SIZE`
/// traps, as wasmtime's field limit does.
fn to_header_error(err: FieldError) -> error::HeaderError {
    match err {
        FieldError::TooLarge => {
            wasmtime::Error::msg("the guest's headers outgrow the most one list may hold").into()
        }
        err => HeaderError::from(err).into(),
    }
}

/// What a change to an immutable list naming `name` answers: the name's own
/// refusal first, as wasmtime reads the name before it asks whether the list
/// may change.
fn refuse_immutable(name: &str) -> error::HeaderError {
    net::to_field_name(name)
        .map_or_else(HeaderError::from, |_| HeaderError::Immutable)
        .into()
}

fn name_of(method: &Method) -> &str {
    match method {
        Method::Get => "GET",
        Method::Head => "HEAD",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Delete => "DELETE",
        Method::Connect => "CONNECT",
        Method::Options => "OPTIONS",
        Method::Trace => "TRACE",
        Method::Patch => "PATCH",
        Method::Other(other) => other,
    }
}

impl Invocation {
    fn request_mut(
        &mut self,
        request: &Resource<OutgoingRequest>,
    ) -> wasmtime::Result<&mut Request> {
        self.table_mut()
            .get_mut(request)
            .map(|request| &mut request.0)
    }

    /// Change `request` through `change`; past `MAX_FIELD_SIZE` for its
    /// parts and headers together the call traps, as a header list's append
    /// does.
    fn change_request(
        &mut self,
        request: &Resource<OutgoingRequest>,
        change: impl FnOnce(&mut Request),
    ) -> wasmtime::Result<()> {
        let request = self.request_mut(request)?;
        change(request);
        if request.room() > net::MAX_FIELD_SIZE {
            Err(wasmtime::Error::msg(
                "the guest's request outgrows the most one request's head may hold",
            ))
        } else {
            Ok(())
        }
    }

    /// The descriptor a header list or a request the host holds for the guest
    /// takes, as a host-side producer does; none left traps,
    /// since no constructor has an error for it.
    fn reserve_held(&self) -> wasmtime::Result<table::HeldFd> {
        self.wasi().table().reserve_producer().ok_or_else(|| {
            wasmtime::Error::msg("the guest's open files leave no room for what the host holds")
        })
    }

    fn future_mut(
        &mut self,
        future: &Resource<FutureIncomingResponse>,
    ) -> wasmtime::Result<&mut FutureState> {
        self.table_mut().get_mut(future).map(|future| &mut future.0)
    }

    /// Hand `request` to the L7 proxy, which judges it here on the guest
    /// thread before it is sent, answering the future its response arrives
    /// in, which goes on in the request's `fd`. Its body streams as the
    /// guest writes it; one the guest never asked for is empty.
    fn send(
        &mut self,
        request: Request,
        fd: Arc<table::HeldFd>,
    ) -> Result<Resource<FutureIncomingResponse>, ErrorCode> {
        if self.wasi().net_ns().is_none() {
            return Err(ErrorCode::HttpRequestDenied);
        }
        if !request.link.handed.load(Ordering::Acquire) {
            request.link.body.finish();
        }
        let method = name_of(&request.method).to_string();
        let scheme = match request.scheme.as_ref() {
            Some(Scheme::Http) => net::Scheme::Http,
            Some(Scheme::Https) | None => net::Scheme::Https,
            Some(Scheme::Other(other)) => match other.as_str() {
                "http" => net::Scheme::Http,
                "https" => net::Scheme::Https,
                _ => return Err(ErrorCode::HttpProtocolError),
            },
        };
        let Some(authority) = request.authority else {
            return Err(ErrorCode::HttpRequestUriInvalid);
        };
        let mut net_request = net::OutgoingRequest::new(method, scheme, authority);
        if let Some(path) = request.path_with_query {
            net_request.path_with_query = path;
        }
        net_request.headers = request.headers.entries();
        net_request.body = request.link.body.clone();
        net_request.timeouts = request.timeouts;
        let exchange = self.wasi().send(net_request)?;
        let file = exchange.alloc_response_file(self.wasi().cred());
        let state = FutureState::Sent(exchange, Arc::new(Mutex::new(file)));
        Ok(self.table_mut().install(fd, FutureIncomingResponse(state)))
    }
}

impl types::Host for Invocation {
    fn convert_error_code(&mut self, err: error::HttpError) -> wasmtime::Result<ErrorCode> {
        err.downcast()
    }

    fn convert_header_error(&mut self, err: error::HeaderError) -> wasmtime::Result<HeaderError> {
        err.downcast()
    }

    /// The code a stream's failure maps to, as a body's read and write name
    /// each failure; `None` for one no exchange makes. Any stream's failure
    /// is read so, as `network-error-code` reads it.
    fn http_error_code(&mut self, err: Resource<io::Error>) -> wasmtime::Result<Option<ErrorCode>> {
        let err = &self.table_mut().get(&err)?.0;
        Ok(net::HttpError::from_stream_failure(err).map(ErrorCode::from))
    }
}

impl types::HostFields for Invocation {
    fn new(&mut self) -> wasmtime::Result<Resource<Fields>> {
        let fd = self.reserve_held()?;
        Ok(self.table_mut().install(
            fd,
            Fields {
                entries: net::Fields::new(),
                mutable: true,
            },
        ))
    }

    /// A header appended, or the `header-error` refusing it; a list past
    /// `MAX_FIELD_SIZE` traps, as wasmtime's field limit does.
    fn append(
        &mut self,
        this: Resource<Fields>,
        name: String,
        value: Vec<u8>,
    ) -> Result<(), error::HeaderError> {
        let fields = self.table_mut().get(&this)?;
        if !fields.mutable {
            // The header is read before the list is found immutable, as
            // wasmtime parses one before it asks whether it may change.
            let read = net::to_field_name(&name).and_then(|_| net::to_field_value(value));
            return Err(read
                .map_or_else(HeaderError::from, |_| HeaderError::Immutable)
                .into());
        }
        fields.entries.append(&name, value).map_err(to_header_error)
    }

    /// A list holding `entries`, each appended as `append` takes it.
    fn from_list(
        &mut self,
        entries: Vec<(String, Vec<u8>)>,
    ) -> Result<Resource<Fields>, error::HeaderError> {
        let list = net::Fields::new();
        for (name, value) in entries {
            list.append(&name, value).map_err(to_header_error)?;
        }
        let fd = self.reserve_held()?;
        Ok(self.table_mut().install(
            fd,
            Fields {
                entries: list,
                mutable: true,
            },
        ))
    }

    fn get(&mut self, this: Resource<Fields>, name: String) -> wasmtime::Result<Vec<Vec<u8>>> {
        Ok(self.table_mut().get(&this)?.entries.get(&name))
    }

    fn has(&mut self, this: Resource<Fields>, name: String) -> wasmtime::Result<bool> {
        Ok(!self.table_mut().get(&this)?.entries.get(&name).is_empty())
    }

    /// The entries named `name` replaced by `value`, or the `header-error`
    /// refusing it. The name is read before the list is found immutable,
    /// and the values after, as wasmtime's are.
    fn set(
        &mut self,
        this: Resource<Fields>,
        name: String,
        value: Vec<Vec<u8>>,
    ) -> Result<(), error::HeaderError> {
        let fields = self.table_mut().get(&this)?;
        if !fields.mutable {
            return Err(refuse_immutable(&name));
        }
        fields.entries.set(&name, value).map_err(to_header_error)
    }

    /// The entries named `name` removed, or the `header-error` refusing it,
    /// the name read before the list is found immutable, as wasmtime's is.
    fn delete(&mut self, this: Resource<Fields>, name: String) -> Result<(), error::HeaderError> {
        let fields = self.table_mut().get(&this)?;
        if !fields.mutable {
            return Err(refuse_immutable(&name));
        }
        fields.entries.delete(&name).map_err(to_header_error)
    }

    /// A list the guest may change, holding what this one holds now.
    fn clone(&mut self, this: Resource<Fields>) -> wasmtime::Result<Resource<Fields>> {
        let entries = self.table_mut().get(&this)?.entries.entries();
        let fd = self.reserve_held()?;
        Ok(self.table_mut().install(
            fd,
            Fields {
                entries: net::Fields::with_entries(entries),
                mutable: true,
            },
        ))
    }

    fn entries(&mut self, this: Resource<Fields>) -> wasmtime::Result<Vec<(String, Vec<u8>)>> {
        Ok(self.table_mut().get(&this)?.entries.entries())
    }

    fn drop(&mut self, handle: Resource<Fields>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl types::HostOutgoingRequest for Invocation {
    /// A GET with `headers`, which it takes, and a body the guest may ask for.
    fn new(&mut self, headers: Resource<Fields>) -> wasmtime::Result<Resource<OutgoingRequest>> {
        // The list's own descriptor goes with its handle, so the request takes it.
        let headers = self.table_mut().delete(headers)?;
        let fd = self.reserve_held()?;
        let link = Arc::new(BodyLink {
            body: RequestBody::new(),
            handed: AtomicBool::new(false),
        });
        let request = Request {
            method: Method::Get,
            scheme: None,
            authority: None,
            path_with_query: None,
            headers: headers.entries,
            link,
            timeouts: net::Timeouts::default(),
        };
        Ok(self.table_mut().install(fd, OutgoingRequest(request)))
    }

    /// The body, handed out once.
    fn body(
        &mut self,
        this: Resource<OutgoingRequest>,
    ) -> wasmtime::Result<Result<Resource<OutgoingBody>, ()>> {
        let link = self.request_mut(&this)?.link.clone();
        if link.handed.swap(true, Ordering::AcqRel) {
            return Ok(Err(()));
        }
        let body = OutgoingBody {
            link,
            stream_handed: false,
        };
        self.table_mut().share(body, &this).map(Ok)
    }

    fn set_method(
        &mut self,
        this: Resource<OutgoingRequest>,
        method: Method,
    ) -> wasmtime::Result<Result<(), ()>> {
        if !net::is_token(name_of(&method)) {
            return Ok(Err(()));
        }
        self.change_request(&this, |request| request.method = method)?;
        Ok(Ok(()))
    }

    fn set_path_with_query(
        &mut self,
        this: Resource<OutgoingRequest>,
        path_with_query: Option<String>,
    ) -> wasmtime::Result<Result<(), ()>> {
        let target = match path_with_query.as_deref().map(net::to_origin_form) {
            Some(None) => return Ok(Err(())),
            target => target.flatten(),
        };
        self.change_request(&this, |request| request.path_with_query = target)?;
        Ok(Ok(()))
    }

    /// Any scheme hyper parses, as wasmtime's; one that is neither HTTP nor
    /// HTTPS answers `HTTP-protocol-error` once the request is sent. Hyper
    /// parses none past 64 bytes, so a scheme takes no room of the head.
    fn set_scheme(
        &mut self,
        this: Resource<OutgoingRequest>,
        scheme: Option<Scheme>,
    ) -> wasmtime::Result<Result<(), ()>> {
        if let Some(Scheme::Other(other)) = &scheme
            && !net::is_scheme(other)
        {
            return Ok(Err(()));
        }
        self.request_mut(&this)?.scheme = scheme;
        Ok(Ok(()))
    }

    fn set_authority(
        &mut self,
        this: Resource<OutgoingRequest>,
        authority: Option<String>,
    ) -> wasmtime::Result<Result<(), ()>> {
        if authority
            .as_deref()
            .is_some_and(|authority| !net::is_authority(authority))
        {
            return Ok(Err(()));
        }
        self.change_request(&this, |request| request.authority = authority)?;
        Ok(Ok(()))
    }

    fn method(&mut self, this: Resource<OutgoingRequest>) -> wasmtime::Result<Method> {
        Ok(self.request_mut(&this)?.method.clone())
    }

    fn path_with_query(
        &mut self,
        this: Resource<OutgoingRequest>,
    ) -> wasmtime::Result<Option<String>> {
        Ok(self.request_mut(&this)?.path_with_query.clone())
    }

    fn scheme(&mut self, this: Resource<OutgoingRequest>) -> wasmtime::Result<Option<Scheme>> {
        Ok(self.request_mut(&this)?.scheme.clone())
    }

    fn authority(&mut self, this: Resource<OutgoingRequest>) -> wasmtime::Result<Option<String>> {
        Ok(self.request_mut(&this)?.authority.clone())
    }

    /// The request's headers, which the guest cannot change, a child the
    /// request must outlive, as `http.wit` makes it.
    fn headers(&mut self, this: Resource<OutgoingRequest>) -> wasmtime::Result<Resource<Fields>> {
        let entries = self.request_mut(&this)?.headers.clone();
        self.table_mut().push_child(
            Fields {
                entries,
                mutable: false,
            },
            &this,
        )
    }

    /// A request dropped unsent leaves nothing to send its body, which the
    /// guest may still hold.
    fn drop(&mut self, handle: Resource<OutgoingRequest>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle)?.0.link.body.close();
        Ok(())
    }
}

impl types::HostOutgoingBody for Invocation {
    /// The stream writing the body, handed out once.
    fn write(
        &mut self,
        this: Resource<OutgoingBody>,
    ) -> wasmtime::Result<Result<Resource<OutputStream>, ()>> {
        let body = self.table_mut().get_mut(&this)?;
        if std::mem::replace(&mut body.stream_handed, true) {
            return Ok(Err(()));
        }
        let link = body.link.clone();
        let file = link.body.alloc_file(self.wasi().cred());
        let stream = Stream::RequestBody(link.body.clone(), Arc::new(Mutex::new(file)));
        self.table_mut()
            .push_child(OutputStream::new(stream), &this)
            .map(Ok)
    }

    /// End the body, so its request ends once the seam sends what is left.
    /// Trailers holding a field answer `HTTP-request-denied` and fail the
    /// request: an egress proxy sends none by default, as Envoy drops HTTP/1
    /// trailers, and the request policies never see them, so dropping them
    /// would succeed differently.
    fn finish(
        &mut self,
        this: Resource<OutgoingBody>,
        trailers: Option<Resource<Fields>>,
    ) -> Result<(), error::HttpError> {
        let this = self.table_mut().delete(this)?;
        let trailers = trailers
            .map(|trailers| self.table_mut().delete(trailers))
            .transpose()?;
        if trailers.is_some_and(|trailers| !trailers.entries.entries().is_empty()) {
            this.link.body.fail(net::HttpError::ProtocolError);
            return Err(ErrorCode::HttpRequestDenied.into());
        }
        this.link.body.finish();
        Ok(())
    }

    /// A body dropped unfinished fails its request, as wasmtime-wasi-http aborts
    /// it with an HTTP protocol error.
    fn drop(&mut self, handle: Resource<OutgoingBody>) -> wasmtime::Result<()> {
        let link = self.table_mut().delete(handle)?.link;
        link.body.fail(net::HttpError::ProtocolError);
        Ok(())
    }
}

impl types::HostFutureIncomingResponse for Invocation {
    /// Ready once the response's head arrives; one already answered is ready
    /// at once.
    fn subscribe(
        &mut self,
        this: Resource<FutureIncomingResponse>,
    ) -> wasmtime::Result<Resource<Pollable>> {
        let pollable = match self.future_mut(&this)? {
            FutureState::Sent(exchange, file) => Pollable::Exchange(file.clone(), exchange.clone()),
            _ => Pollable::Ready,
        };
        self.table_mut().push_child(pollable, &this)
    }

    /// The response once its head arrives, handed out once.
    fn get(&mut self, this: Resource<FutureIncomingResponse>) -> wasmtime::Result<ResponseAnswer> {
        let state = self.future_mut(&this)?;
        let answer = match state {
            FutureState::Taken => return Ok(Some(Err(()))),
            FutureState::Sent(exchange, _) => match exchange.response() {
                None => return Ok(None),
                Some(Ok(head)) => Ok((head.status, exchange.clone())),
                Some(Err(err)) => Err(ErrorCode::from(err)),
            },
        };
        *state = FutureState::Taken;
        match answer {
            // The response keeps the exchange's head, so it shares the
            // descriptor its future took.
            Ok((status, exchange)) => self
                .table_mut()
                .share(
                    IncomingResponse {
                        status,
                        exchange,
                        consumed: false,
                    },
                    &this,
                )
                .map(|response| Some(Ok(Ok(response)))),
            Err(code) => Ok(Some(Ok(Err(code)))),
        }
    }

    fn drop(&mut self, handle: Resource<FutureIncomingResponse>) -> wasmtime::Result<()> {
        // A sent future holds its exchange's last reference beside its own
        // child pollable, so dropping it lets the exchange go.
        self.table_mut().delete(handle).map(drop)
    }
}

impl types::HostIncomingResponse for Invocation {
    fn status(&mut self, this: Resource<IncomingResponse>) -> wasmtime::Result<u16> {
        Ok(self.table_mut().get(&this)?.status)
    }

    /// The response's headers, which the guest cannot change; a copy that
    /// outlives the response, as wasmtime's.
    fn headers(&mut self, this: Resource<IncomingResponse>) -> wasmtime::Result<Resource<Fields>> {
        let headers = match self.table_mut().get(&this)?.exchange.response() {
            Some(Ok(head)) => head.headers,
            _ => unreachable!("a response is handed out only once its head arrived"),
        };
        let fd = self.reserve_held()?;
        Ok(self.table_mut().install(
            fd,
            Fields {
                entries: net::Fields::with_entries(headers),
                mutable: false,
            },
        ))
    }

    /// The body, handed out once.
    fn consume(
        &mut self,
        this: Resource<IncomingResponse>,
    ) -> wasmtime::Result<Result<Resource<IncomingBody>, ()>> {
        let response = self.table_mut().get_mut(&this)?;
        if std::mem::replace(&mut response.consumed, true) {
            return Ok(Err(()));
        }
        let body = IncomingBody {
            exchange: response.exchange.clone(),
            stream_handed: false,
        };
        self.table_mut().share(body, &this).map(Ok)
    }

    /// A response dropped with its body never asked for lets the exchange go.
    fn drop(&mut self, handle: Resource<IncomingResponse>) -> wasmtime::Result<()> {
        let response = self.table_mut().delete(handle)?;
        if !response.consumed {
            response.exchange.release();
        }
        Ok(())
    }
}

impl types::HostIncomingBody for Invocation {
    /// The stream reading the body, handed out once.
    fn stream(
        &mut self,
        this: Resource<IncomingBody>,
    ) -> wasmtime::Result<Result<Resource<InputStream>, ()>> {
        let body = self.table_mut().get_mut(&this)?;
        if std::mem::replace(&mut body.stream_handed, true) {
            return Ok(Err(()));
        }
        let exchange = body.exchange.clone();
        let file = Arc::new(Mutex::new(exchange.alloc_body_file(self.wasi().cred())));
        self.table_mut()
            .push_child(InputStream::for_body(Stream::File(file), exchange), &this)
            .map(Ok)
    }

    /// The trailers, which the outbound seam never reads, so none arrive.
    fn finish(
        &mut self,
        this: Resource<IncomingBody>,
    ) -> wasmtime::Result<Resource<FutureTrailers>> {
        self.table_mut().delete(this)?.exchange.release();
        self.table_mut().push(FutureTrailers { taken: false })
    }

    /// A body dropped ends its exchange though the guest still holds the
    /// response, whose head is all that is left to read.
    fn drop(&mut self, handle: Resource<IncomingBody>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle)?.exchange.release();
        Ok(())
    }
}

impl types::HostFutureTrailers for Invocation {
    /// Ready at once, as no trailers arrive.
    fn subscribe(
        &mut self,
        this: Resource<FutureTrailers>,
    ) -> wasmtime::Result<Resource<Pollable>> {
        self.table_mut().push_child(Pollable::Ready, &this)
    }

    /// No trailers, answered once.
    fn get(&mut self, this: Resource<FutureTrailers>) -> wasmtime::Result<TrailersAnswer> {
        let trailers = self.table_mut().get_mut(&this)?;
        if std::mem::replace(&mut trailers.taken, true) {
            return Ok(Some(Err(())));
        }
        Ok(Some(Ok(Ok(None))))
    }

    fn drop(&mut self, handle: Resource<FutureTrailers>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl types::HostRequestOptions for Invocation {
    /// Options waiting on at every step until one is set.
    fn new(&mut self) -> wasmtime::Result<Resource<RequestOptions>> {
        self.table_mut().push(RequestOptions::default())
    }

    fn connect_timeout(&mut self, this: Resource<RequestOptions>) -> wasmtime::Result<Option<u64>> {
        Ok(self.table_mut().get(&this)?.0.connect.map(to_nanos))
    }

    /// Bound the connect, as wasmtime-wasi-http bounds it, so a request
    /// whose connect outlasts it answers `connection-timeout`.
    fn set_connect_timeout(
        &mut self,
        this: Resource<RequestOptions>,
        duration: Option<u64>,
    ) -> wasmtime::Result<Result<(), ()>> {
        self.table_mut().get_mut(&this)?.0.connect = duration.map(Duration::from_nanos);
        Ok(Ok(()))
    }

    fn first_byte_timeout(
        &mut self,
        this: Resource<RequestOptions>,
    ) -> wasmtime::Result<Option<u64>> {
        Ok(self.table_mut().get(&this)?.0.first_byte.map(to_nanos))
    }

    /// Bound the wait for the response's head once connected, answered as
    /// `connection-read-timeout`.
    fn set_first_byte_timeout(
        &mut self,
        this: Resource<RequestOptions>,
        duration: Option<u64>,
    ) -> wasmtime::Result<Result<(), ()>> {
        self.table_mut().get_mut(&this)?.0.first_byte = duration.map(Duration::from_nanos);
        Ok(Ok(()))
    }

    fn between_bytes_timeout(
        &mut self,
        this: Resource<RequestOptions>,
    ) -> wasmtime::Result<Option<u64>> {
        Ok(self.table_mut().get(&this)?.0.between_bytes.map(to_nanos))
    }

    /// Bound each wait for the body's next part, failing the read that
    /// outlasts it.
    fn set_between_bytes_timeout(
        &mut self,
        this: Resource<RequestOptions>,
        duration: Option<u64>,
    ) -> wasmtime::Result<Result<(), ()>> {
        self.table_mut().get_mut(&this)?.0.between_bytes = duration.map(Duration::from_nanos);
        Ok(Ok(()))
    }

    fn drop(&mut self, handle: Resource<RequestOptions>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl outgoing_handler::Host for Invocation {
    /// Send `request`, which it takes. Without an egress Grant it answers
    /// `HTTP-request-denied` at once, doing nothing first. The request leaves
    /// at once, bound by the timeouts `options` sets, and its body streams
    /// after it as the guest writes it, as wasi-http's backpressure asks.
    fn handle(
        &mut self,
        request: Resource<OutgoingRequest>,
        options: Option<Resource<RequestOptions>>,
    ) -> Result<Resource<FutureIncomingResponse>, error::HttpError> {
        let (OutgoingRequest(mut request), fd) = self.table_mut().take(request)?;
        let fd = fd.expect("a request is made in a descriptor of its own");
        let options = options
            .map(|options| self.table_mut().delete(options))
            .transpose()?;
        request.timeouts = options.unwrap_or_default().0;
        let link = request.link.clone();
        self.send(request, fd).map_err(|code| {
            link.body.close();
            code.into()
        })
    }
}

/// An HTTP server's resources, which no guest holds: the Wasm Driver
/// handles no incoming request, so each of their functions traps.
impl types::HostIncomingRequest for Invocation {
    fn method(&mut self, _: Resource<types::IncomingRequest>) -> wasmtime::Result<Method> {
        Err(unoffered_error("incoming-request.method"))
    }

    fn path_with_query(
        &mut self,
        _: Resource<types::IncomingRequest>,
    ) -> wasmtime::Result<Option<String>> {
        Err(unoffered_error("incoming-request.path-with-query"))
    }

    fn scheme(&mut self, _: Resource<types::IncomingRequest>) -> wasmtime::Result<Option<Scheme>> {
        Err(unoffered_error("incoming-request.scheme"))
    }

    fn authority(
        &mut self,
        _: Resource<types::IncomingRequest>,
    ) -> wasmtime::Result<Option<String>> {
        Err(unoffered_error("incoming-request.authority"))
    }

    fn headers(
        &mut self,
        _: Resource<types::IncomingRequest>,
    ) -> wasmtime::Result<Resource<Fields>> {
        Err(unoffered_error("incoming-request.headers"))
    }

    fn consume(
        &mut self,
        _: Resource<types::IncomingRequest>,
    ) -> wasmtime::Result<Result<Resource<IncomingBody>, ()>> {
        Err(unoffered_error("incoming-request.consume"))
    }

    fn drop(&mut self, _: Resource<types::IncomingRequest>) -> wasmtime::Result<()> {
        Err(unoffered_error("incoming-request"))
    }
}

impl types::HostOutgoingResponse for Invocation {
    fn new(&mut self, _: Resource<Fields>) -> wasmtime::Result<Resource<types::OutgoingResponse>> {
        Err(unoffered_error("outgoing-response"))
    }

    fn status_code(&mut self, _: Resource<types::OutgoingResponse>) -> wasmtime::Result<u16> {
        Err(unoffered_error("outgoing-response.status-code"))
    }

    fn set_status_code(
        &mut self,
        _: Resource<types::OutgoingResponse>,
        _: u16,
    ) -> wasmtime::Result<Result<(), ()>> {
        Err(unoffered_error("outgoing-response.set-status-code"))
    }

    fn headers(
        &mut self,
        _: Resource<types::OutgoingResponse>,
    ) -> wasmtime::Result<Resource<Fields>> {
        Err(unoffered_error("outgoing-response.headers"))
    }

    fn body(
        &mut self,
        _: Resource<types::OutgoingResponse>,
    ) -> wasmtime::Result<Result<Resource<OutgoingBody>, ()>> {
        Err(unoffered_error("outgoing-response.body"))
    }

    fn drop(&mut self, _: Resource<types::OutgoingResponse>) -> wasmtime::Result<()> {
        Err(unoffered_error("outgoing-response"))
    }
}

impl types::HostResponseOutparam for Invocation {
    fn send_informational(
        &mut self,
        _: Resource<types::ResponseOutparam>,
        _: u16,
        _: Resource<Fields>,
    ) -> Result<(), error::HttpError> {
        Err(unoffered_error("response-outparam.send-informational").into())
    }

    fn set(
        &mut self,
        _: Resource<types::ResponseOutparam>,
        _: Result<Resource<types::OutgoingResponse>, ErrorCode>,
    ) -> wasmtime::Result<()> {
        Err(unoffered_error("response-outparam.set"))
    }

    fn drop(&mut self, _: Resource<types::ResponseOutparam>) -> wasmtime::Result<()> {
        Err(unoffered_error("response-outparam"))
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::Instant;

    use crate::run_task;
    use crate::waits::{count_waits, wait_until};
    use kobako_runtime::profile::Profile;
    use kobako_runtime::{Errno, egress};

    use super::super::IntoAnswer;
    use super::super::bindings::wasi::clocks::monotonic_clock::Host as _;
    use super::super::bindings::wasi::http::outgoing_handler::Host as _;
    use super::super::bindings::wasi::http::types::{
        Host as _, HostFields, HostFutureIncomingResponse, HostFutureTrailers, HostIncomingBody,
        HostIncomingResponse, HostOutgoingBody, HostOutgoingRequest, HostRequestOptions,
    };
    use super::super::bindings::wasi::io::poll::{Host as _, HostPollable};
    use super::super::bindings::wasi::io::streams::{HostInputStream, HostOutputStream};
    use super::super::error::StreamError;
    use super::super::guest::call;
    use super::super::table::{again, own};
    use super::*;
    use crate::waits::MAX_WAIT;

    /// `assert_eq!` for the WASI types `bindgen!` generates, which derive no
    /// `PartialEq`: two of one type compare by the fields their `Debug`
    /// shows.
    macro_rules! assert_same {
        ($left:expr, $right:expr, $($message:tt)+) => {{
            let [left, right] = [$left, $right];
            assert_eq!(format!("{left:?}"), format!("{right:?}"), $($message)+)
        }};
    }

    // @behavior NW-225
    #[test]
    fn a_lookup_that_failed_answers_dns_error_as_wasmtime_wasi_http_does() {
        assert!(
            matches!(
                ErrorCode::from(net::HttpError::DnsError),
                ErrorCode::DnsError(DnsErrorPayload { rcode: Some(rcode), info_code: None })
                    if rcode == "address not available"
            ),
            "a request whose name has no address must answer DNS-error with the rcode \
             wasmtime-wasi-http gives a failed lookup"
        );
    }

    // @behavior NW-225
    #[test]
    fn a_tls_alert_answers_tls_alert_received_with_its_id() {
        assert!(
            matches!(
                ErrorCode::from(net::HttpError::TlsAlertReceived(40)),
                ErrorCode::TlsAlertReceived(TlsAlertReceivedPayload {
                    alert_id: Some(40),
                    alert_message: None
                })
            ),
            "a request whose server sent the handshake_failure alert must answer \
             TLS-alert-received carrying alert id 40 and no message, as wasmtime-wasi-http does"
        );
    }

    /// A hermetic invocation whose network holds `endpoints`, or none at all.
    fn guest(endpoints: Option<Vec<egress::Endpoint>>) -> Invocation {
        limited_guest(endpoints, None)
    }

    /// A guest as `guest` makes one, allotted `memory_limit` bytes.
    fn limited_guest(
        endpoints: Option<Vec<egress::Endpoint>>,
        memory_limit: Option<usize>,
    ) -> Invocation {
        Invocation::hermetic(endpoints, |config| {
            config.limits.memory_limit = memory_limit
        })
    }

    /// A GET for `/greeting` at `authority` over HTTP.
    fn greeting_request(
        guest: &mut Invocation,
        authority: &str,
    ) -> wasmtime::Result<Resource<OutgoingRequest>> {
        let headers = HostFields::new(guest)?;
        let request = HostOutgoingRequest::new(guest, headers)?;
        guest
            .set_scheme(again(&request), Some(Scheme::Http))?
            .expect("http is a scheme");
        guest
            .set_authority(again(&request), Some(authority.to_string()))?
            .expect("an authority");
        guest
            .set_path_with_query(again(&request), Some("/greeting".to_string()))?
            .expect("a path");
        Ok(request)
    }

    /// A guest holding the header list `incoming-response.headers` hands out
    /// for a head a loopback server answers.
    fn guest_with_response_headers() -> (Invocation, Resource<Fields>) {
        let (mut guest, response) = guest_with_response();
        let headers = HostIncomingResponse::headers(&mut guest, again(&response))
            .expect("a response hands out its headers");
        (guest, headers)
    }

    /// A guest holding the response a loopback server answers with an empty
    /// body.
    fn guest_with_response() -> (Invocation, Resource<IncomingResponse>) {
        guest_with_response_within(None)
    }

    /// A guest as `guest_with_response` makes one, holding at most
    /// `open_file_limit` files, its request's future already dropped.
    fn guest_with_response_within(
        open_file_limit: Option<usize>,
    ) -> (Invocation, Resource<IncomingResponse>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            (&stream)
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nx-kind: test\r\n\r\n")
                .unwrap();
        });
        let endpoint = egress::Endpoint::new("127.0.0.1", port).unwrap();
        let mut guest = Invocation::hermetic(Some(vec![endpoint]), |config| {
            config.limits.open_file_limit = open_file_limit;
        });
        let start = Instant::now();
        let response = run_task(Some(start + MAX_WAIT), || {
            let request = greeting_request(&mut guest, &format!("127.0.0.1:{port}"))?;
            let future = guest
                .handle(request, None)
                .into_answer()?
                .expect("an endpoint names the authority");
            let ready = HostFutureIncomingResponse::subscribe(&mut guest, again(&future))?;
            guest.block(again(&ready))?;
            HostPollable::drop(&mut guest, ready)?;
            let response = HostFutureIncomingResponse::get(&mut guest, again(&future))?
                .expect("the head arrived")
                .expect("handed out once")
                .expect("the server answered");
            HostFutureIncomingResponse::drop(&mut guest, future)?;
            Ok::<_, wasmtime::Error>(response)
        })
        .expect(
            "a loopback server's head answers; if not, look at the request before the response",
        );
        server.join().unwrap();
        (guest, response)
    }

    // @behavior NW-289
    #[test]
    fn a_header_list_answers_lookups_and_changes_as_wasi_http_does() {
        let mut guest = guest(None);
        let entries = [("a", "1"), ("B", "2"), ("a", "3")]
            .map(|(name, value)| (name.to_string(), value.as_bytes().to_vec()));
        let list = guest
            .from_list(entries.to_vec())
            .into_answer()
            .unwrap()
            .expect("a list of valid headers builds");
        let read = (
            HostFields::get(&mut guest, again(&list), "A".to_string()).unwrap(),
            guest.has(again(&list), "b".to_string()).unwrap(),
        );
        let changes = [
            guest.set(again(&list), "a".to_string(), vec![b"4".to_vec()]),
            guest.delete(again(&list), "B".to_string()),
        ]
        .map(|answer| answer.into_answer().unwrap());
        let after = guest.entries(list).unwrap();
        let errors = [("bad name", "x"), ("host", "x")].map(|(name, value)| {
            guest
                .from_list(vec![(name.to_string(), value.as_bytes().to_vec())])
                .into_answer()
                .unwrap()
                .err()
        });
        assert_same!(
            (read, changes, after, errors),
            (
                (vec![b"1".to_vec(), b"3".to_vec()], true),
                [Ok(()), Ok(())],
                vec![("a".to_string(), b"4".to_vec())],
                [
                    Some(HeaderError::InvalidSyntax),
                    Some(HeaderError::Forbidden)
                ],
            ),
            "fields.from-list must build a list whose get and has read a name whatever its \
             case, whose set replaces a name's values and whose delete removes them, and refuse \
             an invalid or a forbidden name"
        );
    }

    // @behavior NW-290
    #[test]
    fn a_request_reads_back_its_parts_and_its_headers_cannot_change() {
        let mut guest = guest(None);
        let list = guest
            .from_list(vec![("x-kind".to_string(), b"test".to_vec())])
            .into_answer()
            .unwrap()
            .unwrap();
        let request = HostOutgoingRequest::new(&mut guest, list).unwrap();
        guest
            .set_method(again(&request), Method::Post)
            .unwrap()
            .unwrap();
        guest
            .set_scheme(again(&request), Some(Scheme::Https))
            .unwrap()
            .unwrap();
        guest
            .set_authority(again(&request), Some("example.com".to_string()))
            .unwrap()
            .unwrap();
        guest
            .set_path_with_query(again(&request), Some("/a?b".to_string()))
            .unwrap()
            .unwrap();
        let parts = (
            guest.method(again(&request)).unwrap(),
            guest.scheme(again(&request)).unwrap(),
            guest.authority(again(&request)).unwrap(),
            guest.path_with_query(again(&request)).unwrap(),
        );
        let headers = HostOutgoingRequest::headers(&mut guest, request).unwrap();
        let changes = [
            guest.set(again(&headers), "x-kind".to_string(), vec![]),
            guest.delete(again(&headers), "bad name".to_string()),
        ]
        .map(|answer| answer.into_answer().unwrap());
        let copy = HostFields::clone(&mut guest, again(&headers)).unwrap();
        let copied = guest
            .delete(copy, "x-kind".to_string())
            .into_answer()
            .unwrap();
        let x_kind = HostFields::get(&mut guest, headers, "x-kind".to_string()).unwrap();
        assert!(
            matches!(
                &parts,
                (Method::Post, Some(Scheme::Https), Some(authority), Some(path))
                    if authority == "example.com" && path == "/a?b"
            ) && matches!(
                changes,
                [Err(HeaderError::Immutable), Err(HeaderError::InvalidSyntax)]
            ) && copied.is_ok()
                && x_kind == [b"test".to_vec()],
            "outgoing-request must read back the method, scheme, authority, and path set on it, \
             and its headers must refuse a change as immutable once the name reads, while a \
             clone of them changes and leaves them be; got {parts:?}, {changes:?}, {copied:?}, \
             {x_kind:?}"
        );
    }

    // @behavior NW-291
    #[test]
    fn a_bodys_trailers_are_none_answered_once() {
        let (mut guest, response) = guest_with_response();
        let body = guest
            .consume(response)
            .unwrap()
            .expect("the body is handed out once");
        let trailers = HostIncomingBody::finish(&mut guest, own(&body)).unwrap();
        let ready = HostFutureTrailers::subscribe(&mut guest, again(&trailers)).unwrap();
        let answers = (
            guest.ready(ready).unwrap(),
            HostFutureTrailers::get(&mut guest, again(&trailers)).unwrap(),
            HostFutureTrailers::get(&mut guest, again(&trailers)).unwrap(),
        );
        assert!(
            matches!(answers, (true, Some(Ok(Ok(None))), Some(Err(())))),
            "future-trailers of a finished body must be ready at once, answer no trailers, and \
             answer an error once taken; got {answers:?}"
        );
    }

    // @behavior NW-292
    #[test]
    fn a_body_streams_failure_reads_as_the_http_error_behind_it() {
        let mut guest = guest(None);
        let mut code_of = |errno| {
            let err = guest.table_mut().push(io::Error(errno)).unwrap();
            guest.http_error_code(err).unwrap()
        };
        let codes = [
            code_of(Errno::TimedOut),
            code_of(Errno::ProtocolError),
            code_of(Errno::IllegalSequence),
            code_of(Errno::BadMessage),
            code_of(Errno::ConnectionReset),
            code_of(Errno::BadDescriptor),
        ];
        assert!(
            matches!(
                codes,
                [
                    Some(ErrorCode::ConnectionReadTimeout),
                    Some(ErrorCode::HttpResponseIncomplete),
                    Some(ErrorCode::HttpProtocolError),
                    Some(ErrorCode::TlsProtocolError),
                    Some(ErrorCode::ConnectionTerminated),
                    None
                ]
            ),
            "http-error-code of a body read past its between-bytes timeout must answer \
             connection-read-timeout, of one that ended short HTTP-response-incomplete, of one \
             that breaks its framing HTTP-protocol-error, of one TLS failed inside \
             TLS-protocol-error, of one whose connection was reset connection-terminated, and of a failure no exchange makes none; got {codes:?}"
        );
    }

    // @behavior NW-039
    #[test]
    fn without_the_network_a_request_answers_http_request_denied() {
        let mut guest = guest(None);
        let request = greeting_request(&mut guest, "example.com").unwrap();
        assert!(
            matches!(
                guest.handle(request, None).into_answer(),
                Ok(Err(ErrorCode::HttpRequestDenied))
            ),
            "outgoing-handler.handle with no egress entry must answer HTTP-request-denied"
        );
    }

    // @behavior NW-206
    #[test]
    fn request_options_read_back_their_timeouts_and_bound_the_wait_for_the_head() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            // Read the request, then hold the connection with no answer
            // until the client lets it go.
            let mut reader = BufReader::new(stream);
            while reader.read_line(&mut line).unwrap_or(0) > 0 {}
        });
        let endpoint = egress::Endpoint::new("127.0.0.1", port).unwrap();
        let mut guest = guest(Some(vec![endpoint]));
        let start = Instant::now();
        let (read_back, answer) = run_task(Some(start + MAX_WAIT), || {
            let options = HostRequestOptions::new(&mut guest)?;
            let unset = [
                guest.connect_timeout(again(&options))?,
                guest.first_byte_timeout(again(&options))?,
                guest.between_bytes_timeout(again(&options))?,
            ];
            let set = [
                guest.set_connect_timeout(again(&options), Some(7))?,
                guest.set_first_byte_timeout(again(&options), Some(0))?,
                guest.set_between_bytes_timeout(again(&options), Some(9))?,
            ];
            let read_back = (
                unset,
                set,
                [
                    guest.connect_timeout(again(&options))?,
                    guest.first_byte_timeout(again(&options))?,
                    guest.between_bytes_timeout(again(&options))?,
                ],
            );
            guest.set_connect_timeout(again(&options), None)?.unwrap();
            let request = greeting_request(&mut guest, &format!("127.0.0.1:{port}"))?;
            let future = guest
                .handle(request, Some(options))
                .into_answer()?
                .expect("an endpoint names the authority");
            let ready = HostFutureIncomingResponse::subscribe(&mut guest, again(&future))?;
            guest.block(again(&ready))?;
            let answer = HostFutureIncomingResponse::get(&mut guest, again(&future))?
                .expect("the wait ended with an answer")
                .expect("the answer is handed out once")
                .err();
            HostPollable::drop(&mut guest, ready)?;
            HostFutureIncomingResponse::drop(&mut guest, own(&future))?;
            Ok::<_, wasmtime::Error>((read_back, answer))
        })
        .expect(
            "a request handled with a first-byte timeout must wake its future's pollable once \
             the timeout passes, not at the run's deadline",
        );
        server.join().unwrap();
        assert_same!(
            (read_back, answer),
            (
                (
                    [None, None, None],
                    [Ok(()), Ok(()), Ok(())],
                    [Some(7), Some(0), Some(9)]
                ),
                Some(ErrorCode::ConnectionReadTimeout)
            ),
            "request-options must read back each of its three timeouts as set, and none of them \
             until set, and a request handled with a first-byte timeout must answer \
             connection-read-timeout"
        );
    }

    // @behavior NW-040
    // @behavior NW-165
    #[test]
    fn a_request_through_wasi_http_reads_back_the_response() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            (&stream)
                .write_all(
                    b"HTTP/1.1 201 Created\r\ncontent-length: 5\r\nX-Kind: test\r\n\r\nhello",
                )
                .unwrap();
            line
        });
        let endpoint = egress::Endpoint::new("127.0.0.1", port).unwrap();
        let mut guest = guest(Some(vec![endpoint]));
        let start = Instant::now();
        let (status, kind, body, nothing) = run_task(Some(start + MAX_WAIT), || {
            let request = greeting_request(&mut guest, &format!("127.0.0.1:{port}"))?;
            let future = guest
                .handle(request, None)
                .into_answer()?
                .expect("an endpoint names the authority");
            let ready = HostFutureIncomingResponse::subscribe(&mut guest, again(&future))?;
            guest.block(again(&ready))?;
            let response = HostFutureIncomingResponse::get(&mut guest, again(&future))?
                .expect("the head arrived")
                .expect("handed out once")
                .expect("the server answered");
            let status = guest.status(again(&response))?;
            let headers = HostIncomingResponse::headers(&mut guest, again(&response))?;
            let kind = guest
                .entries(headers)?
                .into_iter()
                .filter(|(name, _)| name == "x-kind")
                .map(|(_, value)| value)
                .collect::<Vec<_>>();
            let body = guest.consume(response)?.expect("consumed once");
            let stream = guest.stream(body)?.expect("one stream");
            let mut read = Vec::new();
            while let Ok(bytes) = guest.read(again(&stream), 64).into_answer()? {
                if bytes.is_empty() {
                    let readable = HostInputStream::subscribe(&mut guest, again(&stream))?;
                    guest.block(again(&readable))?;
                    HostPollable::drop(&mut guest, readable)?;
                }
                read.extend(bytes);
            }
            let nothing = matches!(
                guest.read(stream, 0).into_answer()?,
                Err(crate::preview2::error::StreamError::Closed)
            );
            Ok::<_, wasmtime::Error>((status, kind, read, nothing))
        })
        .expect("the request answers");
        assert_eq!(
            (status, kind, body, server.join().unwrap(), nothing),
            (
                201,
                vec![b"test".to_vec()],
                b"hello".to_vec(),
                "GET /greeting HTTP/1.1\r\n".to_string(),
                true
            ),
            "a GET built through wasi:http to an http endpoint must reach the server and read \
             back the status, a header the server sent as X-Kind under its lowercase name, and \
             the body to its end; a read of nothing past the end must answer closed, as io.wit \
             has it"
        );
    }

    // @behavior NW-082
    #[test]
    fn an_exchange_the_guest_no_longer_holds_closes_its_connection() {
        // Whether the server reads the connection closed within a few
        // seconds once `leave` lets go of a response whose body stays open.
        let closes = |leave: fn(&mut Option<Invocation>, Resource<IncomingBody>)| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = std::thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 2 {
                    line.clear();
                }
                (&stream)
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\npart")
                    .unwrap();
                stream.set_read_timeout(Some(MAX_WAIT)).unwrap();
                let mut rest = [0; 1];
                matches!(std::io::Read::read(&mut reader, &mut rest), Ok(0))
            });
            let endpoint = egress::Endpoint::new("127.0.0.1", port).unwrap();
            let mut guest = Some(guest(Some(vec![endpoint])));
            let start = Instant::now();
            let body = run_task(Some(start + MAX_WAIT), || {
                let guest = guest.as_mut().unwrap();
                let request = greeting_request(guest, &format!("127.0.0.1:{port}"))?;
                let future = guest
                    .handle(request, None)
                    .into_answer()?
                    .expect("an endpoint names the authority");
                let ready = HostFutureIncomingResponse::subscribe(guest, again(&future))?;
                guest.block(again(&ready))?;
                HostPollable::drop(guest, ready)?;
                let response = HostFutureIncomingResponse::get(guest, again(&future))?
                    .expect("the head arrived")
                    .expect("handed out once")
                    .expect("the server answered");
                HostFutureIncomingResponse::drop(guest, future)?;
                let body = guest.consume(again(&response))?.expect("consumed once");
                Ok::<_, wasmtime::Error>(body)
            })
            .expect("the head answers");
            leave(&mut guest, body);
            server.join().unwrap()
        };
        let is_closed_by_drop = closes(|guest, body| {
            HostIncomingBody::drop(guest.as_mut().unwrap(), body).unwrap();
        });
        let is_closed_by_end = closes(|guest, _| {
            guest.take();
        });
        assert_eq!(
            (is_closed_by_drop, is_closed_by_end),
            (true, true),
            "a server holding a response body open must read the connection closed once the \
             guest drops the body unfinished, though it still holds the response, and once the \
             Invocation ends holding both"
        );
    }

    // @behavior NW-041
    #[test]
    fn a_forbidden_header_or_a_response_header_cannot_be_set() {
        let mut guest = guest(None);
        let fields = HostFields::new(&mut guest).unwrap();
        let set = |guest: &mut Invocation, fields, name: &str| {
            guest
                .append(again(&fields), name.to_string(), b"x".to_vec())
                .into_answer()
                .unwrap()
        };
        let answers = [
            set(&mut guest, again(&fields), "Host"),
            set(&mut guest, again(&fields), "content-length"),
            set(&mut guest, again(&fields), "bad name"),
            set(&mut guest, again(&fields), "x-ok"),
        ];
        let (mut other_guest, response_headers) = guest_with_response_headers();
        let immutable = set(&mut other_guest, response_headers, "x-ok");
        assert_same!(
            (answers, immutable),
            (
                [
                    Err(HeaderError::Forbidden),
                    Err(HeaderError::Forbidden),
                    Err(HeaderError::InvalidSyntax),
                    Ok(())
                ],
                Err(HeaderError::Immutable)
            ),
            "fields.append must refuse a forbidden name, content-length, a name that is no \
             token, and any change to the list incoming-response.headers hands out"
        );
    }

    // @behavior NW-081
    #[test]
    fn a_header_list_past_its_room_traps() {
        let mut guest = limited_guest(None, Some(16 * 1024));
        let fields = HostFields::new(&mut guest).unwrap();
        let mut count = 0;
        let trap = loop {
            if let Err(trap) = guest
                .append(again(&fields), format!("x-{count}"), vec![b'v'; 1024])
                .into_answer()
            {
                break trap.to_string();
            }
            count += 1;
        };
        assert_eq!(
            (trap.as_str(), count > 16 && count < 128),
            (
                "the guest's headers outgrow the most one list may hold",
                true
            ),
            "fields.append of 1 KiB values under a 16 KiB memory_limit must trap once the list \
             passes 128 KiB, whatever the memory_limit; took {count}"
        );
    }

    // @behavior NW-156
    #[test]
    fn a_requests_line_shares_its_headers_room() {
        // Whether a request whose headers hold `headers` bytes takes a path of
        // `path` bytes.
        let set = |headers: usize, path: usize| {
            let mut guest = guest(None);
            let fields = HostFields::new(&mut guest).unwrap();
            guest
                .append(again(&fields), "x-pad".to_string(), vec![b'v'; headers])
                .into_answer()
                .unwrap()
                .expect("a header within the list's room appends");
            let request = HostOutgoingRequest::new(&mut guest, fields).unwrap();
            let path = format!("/{}", "p".repeat(path - 1));
            guest
                .set_path_with_query(again(&request), Some(path))
                .map(drop)
                .map_err(|trap| trap.to_string())
        };
        assert_eq!(
            (set(96 * 1024, 16 * 1024), set(96 * 1024, 40 * 1024)),
            (
                Ok(()),
                Err(
                    "the guest's request outgrows the most one request's head may hold".to_string()
                )
            ),
            "outgoing-request.set-path-with-query must take a 16 KiB path beside 96 KiB of \
             headers, and trap on a 40 KiB one, which passes the 128 KiB they share"
        );
    }

    // @behavior NW-093
    #[test]
    fn a_requests_parts_are_judged_as_they_are_set() {
        let mut guest = guest(None);
        let fields = HostFields::new(&mut guest).unwrap();
        let control = guest
            .append(again(&fields), "x-ok".to_string(), b"a\x01b".to_vec())
            .into_answer()
            .unwrap();
        let request = HostOutgoingRequest::new(&mut guest, fields).unwrap();
        let mut authority = |value: &str| {
            guest
                .set_authority(again(&request), Some(value.to_string()))
                .unwrap()
                .is_ok()
        };
        let authorities = [
            authority("example.com:"),
            authority("example.com:abc"),
            authority("example.com:80"),
        ];
        let mut path = |value: &str| {
            guest
                .set_path_with_query(again(&request), Some(value.to_string()))
                .unwrap()
                .ok()
                .map(|()| guest.request_mut(&request).unwrap().path_with_query.clone())
        };
        let paths = [path(""), path("?q"), path("relative")];
        assert_same!(
            (control, authorities, paths),
            (
                Err(HeaderError::InvalidSyntax),
                [false, false, true],
                [
                    Some(Some("/".to_string())),
                    Some(Some("/?q".to_string())),
                    None
                ]
            ),
            "fields.append of a value holding a control byte must answer invalid-syntax, \
             set-authority must refuse an empty or non-numeric port, and set-path-with-query \
             must take \"\" as / and \"?q\" as /?q, refusing a relative path"
        );
    }

    // @behavior NW-145
    #[test]
    fn a_rule_judges_the_target_sent_with_no_fragment() {
        let endpoint = egress::Endpoint::new("example.com", 80)
            .unwrap()
            .with_rules(vec![egress::HttpRule::new(
                egress::Action::Deny,
                None,
                "/admin",
            )]);
        let mut guest = guest(Some(vec![endpoint]));
        let request = greeting_request(&mut guest, "example.com").unwrap();
        guest
            .set_path_with_query(again(&request), Some("/admin#x".to_string()))
            .unwrap()
            .expect("a path with a fragment");
        let target = guest.request_mut(&request).unwrap().path_with_query.clone();
        let answer = guest.handle(request, None).into_answer();
        assert!(
            target.as_deref() == Some("/admin")
                && matches!(answer, Ok(Err(ErrorCode::HttpRequestDenied))),
            "set-path-with-query must take /admin#x as /admin, the target a request sends, \
             and a rule denying /admin must refuse it; read back {target:?}"
        );
    }

    // @behavior NW-094
    #[test]
    fn an_immutable_list_reads_a_header_before_refusing_the_change() {
        let (mut guest, response_headers) = guest_with_response_headers();
        assert_same!(
            guest
                .append(response_headers, "bad name".to_string(), b"x".to_vec())
                .into_answer()
                .unwrap(),
            Err(HeaderError::InvalidSyntax),
            "fields.append of a name that is no token to the list incoming-response.headers \
             hands out must answer invalid-syntax, as wasmtime reads the header before it finds \
             the list immutable"
        );
    }

    // @behavior NW-064
    #[test]
    fn a_body_dropped_or_finished_while_its_stream_lives_traps() {
        let mut guest = guest(None);
        let request = greeting_request(&mut guest, "example.com").unwrap();
        let body = guest
            .body(again(&request))
            .unwrap()
            .expect("the body is handed out once");
        let stream = HostOutgoingBody::write(&mut guest, again(&body))
            .unwrap()
            .expect("the stream is handed out once");
        let dropped = HostOutgoingBody::drop(&mut guest, own(&body)).is_err();
        let finished = HostOutgoingBody::finish(&mut guest, own(&body), None).is_err();
        HostOutputStream::drop(&mut guest, own(&stream)).unwrap();
        let after = HostOutgoingBody::finish(&mut guest, body, None)
            .into_answer()
            .unwrap();
        assert_same!(
            (dropped, finished, after),
            (true, true, Ok(())),
            "outgoing-body.drop and finish must trap while the body's output-stream lives, \
             and finish once the stream is dropped"
        );
    }

    // @behavior NW-161
    #[test]
    fn a_responses_headers_outlive_the_response() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            (&stream)
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nx-kind: test\r\n\r\n")
                .unwrap();
        });
        let endpoint = egress::Endpoint::new("127.0.0.1", port).unwrap();
        let mut guest = guest(Some(vec![endpoint]));
        let start = Instant::now();
        let (dropped, kind) = run_task(Some(start + MAX_WAIT), || {
            let request = greeting_request(&mut guest, &format!("127.0.0.1:{port}"))?;
            let future = guest
                .handle(request, None)
                .into_answer()?
                .expect("an endpoint names the authority");
            let ready = HostFutureIncomingResponse::subscribe(&mut guest, again(&future))?;
            guest.block(again(&ready))?;
            HostPollable::drop(&mut guest, ready)?;
            let response = HostFutureIncomingResponse::get(&mut guest, again(&future))?
                .expect("the head arrived")
                .expect("handed out once")
                .expect("the server answered");
            let headers = HostIncomingResponse::headers(&mut guest, again(&response))?;
            let dropped = HostIncomingResponse::drop(&mut guest, own(&response)).is_ok();
            let kind = guest
                .entries(headers)?
                .into_iter()
                .filter(|(name, _)| name == "x-kind")
                .map(|(_, value)| value)
                .collect::<Vec<_>>();
            Ok::<_, wasmtime::Error>((dropped, kind))
        })
        .expect("the request answers");
        server.join().unwrap();
        assert_eq!(
            (dropped, kind),
            (true, vec![b"test".to_vec()]),
            "incoming-response.drop while its headers live must not trap, and the headers must \
             still read back, as wasmtime hands out a copy"
        );
    }

    /// What sending a GET for `/` to `unnamed.example` answers, with `scheme`
    /// set; `None` when setting the scheme fails.
    fn send_unnamed(
        guest: &mut Invocation,
        scheme: Scheme,
    ) -> wasmtime::Result<Option<Result<(), ErrorCode>>> {
        let headers = HostFields::new(guest)?;
        let request = HostOutgoingRequest::new(guest, headers)?;
        if guest.set_scheme(again(&request), Some(scheme))?.is_err() {
            return Ok(None);
        }
        guest
            .set_authority(again(&request), Some("unnamed.example".to_string()))?
            .expect("an authority");
        let result = guest.handle(request, None).into_answer()?;
        Ok(Some(result.map(drop)))
    }

    // @behavior NW-162
    #[test]
    fn a_requests_scheme_is_judged_where_wasmtime_judges_it() {
        let mut guest = guest(Some(vec![
            egress::Endpoint::new("example.com", 80).unwrap(),
        ]));
        let other = |name: &str| Scheme::Other(name.to_string());
        let answers = [
            send_unnamed(&mut guest, other("not a scheme")),
            send_unnamed(&mut guest, other("ftp")),
            send_unnamed(&mut guest, other("http")),
        ]
        .map(|answer| answer.expect("the guest's calls must not trap"));
        assert_same!(
            answers,
            [
                None,
                Some(Err(ErrorCode::HttpProtocolError)),
                Some(Err(ErrorCode::HttpRequestDenied))
            ],
            "outgoing-request.set-scheme must refuse only a scheme that does not parse; handle \
             must answer HTTP-protocol-error for ftp and judge http as HTTP, as wasmtime does"
        );
    }

    /// A loopback server that takes connections and never answers, and the
    /// guest whose one http endpoint names it.
    fn guest_of_a_silent_server() -> (Invocation, String, TcpListener) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let guest = guest(Some(vec![
            egress::Endpoint::new("127.0.0.1", port).unwrap(),
        ]));
        (guest, format!("127.0.0.1:{port}"), listener)
    }

    /// The error `future` answers once its request settles.
    fn settled_error(
        guest: &mut Invocation,
        future: &Resource<FutureIncomingResponse>,
    ) -> Option<ErrorCode> {
        run_task(Some(Instant::now() + MAX_WAIT), || {
            let ready = HostFutureIncomingResponse::subscribe(guest, again(future))?;
            guest.block(again(&ready))?;
            HostPollable::drop(guest, ready)?;
            Ok::<_, wasmtime::Error>(
                HostFutureIncomingResponse::get(guest, again(future))?
                    .and_then(|answer| answer.ok())
                    .and_then(|response| response.err()),
            )
        })
        .expect("the request settles")
    }

    /// The body a chunked request carries, read from `reader` to its last
    /// chunk.
    fn read_chunked(reader: &mut impl BufRead) -> Vec<u8> {
        let mut body = Vec::new();
        loop {
            let mut size = String::new();
            reader.read_line(&mut size).unwrap();
            let size = usize::from_str_radix(size.trim(), 16).unwrap();
            let mut chunk = vec![0; size + 2];
            std::io::Read::read_exact(reader, &mut chunk).unwrap();
            if size == 0 {
                return body;
            }
            body.extend_from_slice(&chunk[..size]);
        }
    }

    // @behavior NW-251
    #[test]
    fn a_request_body_holds_one_socket_buffer_until_the_server_takes_it() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            rx.recv().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while line != "\r\n" {
                line.clear();
                reader.read_line(&mut line).unwrap();
            }
            let body = read_chunked(&mut reader);
            (&stream)
                .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
                .unwrap();
            body
        });
        let mut guest = guest(Some(vec![
            egress::Endpoint::new("127.0.0.1", port).unwrap(),
        ]));
        let data = (0..=250u8).cycle().take(8 << 20).collect::<Vec<_>>();
        let deadline = Instant::now() + MAX_WAIT;
        let (most, unready, status) = run_task(Some(deadline), || {
            let request = greeting_request(&mut guest, &format!("127.0.0.1:{port}"))?;
            guest
                .set_method(again(&request), Method::Post)?
                .expect("POST is a method");
            let body = guest
                .body(again(&request))?
                .expect("the body is handed out once");
            let output = HostOutgoingBody::write(&mut guest, again(&body))?
                .expect("the stream is handed out once");
            let future = guest
                .handle(request, None)
                .into_answer()?
                .expect("an http endpoint names the authority");
            let writable = HostOutputStream::subscribe(&mut guest, again(&output))?;
            let (mut total, mut most, mut unready) = (0, 0, false);
            while total < data.len() {
                let permit = guest
                    .check_write(again(&output))
                    .into_answer()?
                    .expect("an open stream permits");
                let permit = usize::try_from(permit).expect("a permit fits memory");
                most = most.max(permit);
                if permit == 0 {
                    // The seam may still move what is queued into the
                    // host's socket; once that is full too, nothing frees room.
                    if !unready {
                        let now = guest.subscribe_duration(0)?;
                        unready = !guest
                            .poll(vec![again(&writable), again(&now)])?
                            .contains(&0);
                        HostPollable::drop(&mut guest, now)?;
                        if !unready {
                            continue;
                        }
                        tx.send(()).unwrap();
                    }
                    guest.block(again(&writable))?;
                    continue;
                }
                let take = permit.min(data.len() - total);
                HostOutputStream::write(
                    &mut guest,
                    again(&output),
                    data[total..total + take].to_vec(),
                )
                .into_answer()?
                .expect("a write of the permit succeeds");
                total += take;
            }
            if !unready {
                tx.send(()).unwrap();
            }
            HostPollable::drop(&mut guest, writable)?;
            HostOutputStream::drop(&mut guest, own(&output))?;
            HostOutgoingBody::finish(&mut guest, body, None)
                .into_answer()?
                .expect("the body ends");
            let ready = HostFutureIncomingResponse::subscribe(&mut guest, again(&future))?;
            guest.block(again(&ready))?;
            let response = HostFutureIncomingResponse::get(&mut guest, again(&future))?
                .expect("the head arrived")
                .expect("handed out once")
                .expect("the server answered");
            Ok::<_, wasmtime::Error>((most, unready, guest.status(again(&response))?))
        })
        .expect("the request answers");
        let received = server.join().unwrap();
        assert!(
            most <= 64 * 1024 && unready && status == 204 && received == data,
            "an 8 MiB request body to a server that reads it late must be permitted at \
             most one 64 KiB socket buffer at a time, poll unready while the buffer is full, and \
             reach the server whole and in order; permitted at most {most}, unready {unready}, \
             status {status}, the server read {} bytes",
            received.len()
        );
    }

    // @behavior NW-193
    #[test]
    fn a_body_finished_with_trailers_is_refused_and_fails_its_request() {
        let (mut guest, authority, _server) = guest_of_a_silent_server();
        // Whether `finish` with `trailers` refuses, and what the request's
        // future answers then.
        let finished_with = |guest: &mut Invocation, trailer: Option<(&str, &[u8])>| {
            let request = greeting_request(guest, &authority).unwrap();
            let body = guest
                .body(again(&request))
                .unwrap()
                .expect("the body is handed out once");
            let future = guest
                .handle(request, None)
                .into_answer()
                .unwrap()
                .expect("an http endpoint names the authority");
            let trailers = HostFields::new(guest).unwrap();
            if let Some((name, value)) = trailer {
                guest
                    .append(again(&trailers), name.to_string(), value.to_vec())
                    .into_answer()
                    .unwrap()
                    .expect("a trailer appends");
            }
            let finished = HostOutgoingBody::finish(guest, body, Some(trailers))
                .into_answer()
                .unwrap();
            (finished, future)
        };
        let (result, future) = finished_with(&mut guest, Some(("cookie", b"session=1")));
        let result = (result, settled_error(&mut guest, &future));
        let empty = finished_with(&mut guest, None);
        assert_same!(
            (result, empty.0),
            (
                (
                    Err(ErrorCode::HttpRequestDenied),
                    Some(ErrorCode::HttpProtocolError)
                ),
                Ok(())
            ),
            "outgoing-body.finish with trailers holding a field must answer HTTP-request-denied \
             and fail its request, since an egress proxy sends no trailers and the request \
             policies never see them; trailers holding nothing must end the body"
        );
    }

    // @behavior NW-071
    #[test]
    fn a_body_dropped_unfinished_fails_its_request() {
        let (mut guest, authority, _server) = guest_of_a_silent_server();
        let request = greeting_request(&mut guest, &authority).unwrap();
        let body = guest
            .body(again(&request))
            .unwrap()
            .expect("the body is handed out once");
        let future = guest
            .handle(request, None)
            .into_answer()
            .unwrap()
            .expect("an http endpoint names the authority");
        let waiting = HostFutureIncomingResponse::get(&mut guest, again(&future))
            .unwrap()
            .is_none();
        HostOutgoingBody::drop(&mut guest, own(&body)).unwrap();
        let answer = settled_error(&mut guest, &future);
        assert_same!(
            (waiting, answer),
            (true, Some(ErrorCode::HttpProtocolError)),
            "future-incoming-response.get must wait while the outgoing-body is open, and answer \
             HTTP-protocol-error once the body is dropped unfinished"
        );
    }

    /// What a body holding written bytes answers once `end` left nothing to
    /// send its request: whether a flush returns and the next `check-write`
    /// answers closed, and how many bytes the host still holds.
    fn left_of_a_body(
        guest: &mut Invocation,
        authority: &str,
        end: impl FnOnce(&mut Invocation, Resource<OutgoingRequest>) -> wasmtime::Result<()>,
    ) -> (bool, bool, usize) {
        let data = vec![b'x'; 4096];
        run_task(Some(Instant::now() + MAX_WAIT), || {
            let request = greeting_request(guest, authority)?;
            let body = guest
                .body(again(&request))?
                .expect("the body is handed out once");
            let output = HostOutgoingBody::write(guest, again(&body))?
                .expect("the stream is handed out once");
            let link = guest.table_mut().get(&body)?.link.clone();
            let empty = link.body.room();
            let permit = guest.check_write(again(&output)).into_answer()?;
            assert!(permit.is_ok_and(|permit| permit >= data.len() as u64));
            HostOutputStream::write(guest, again(&output), data)
                .into_answer()?
                .expect("the permit covers the write");
            end(guest, request)?;
            let flushed = guest.blocking_flush(again(&output)).into_answer()?.is_ok();
            let closed = matches!(
                guest.check_write(again(&output)).into_answer()?,
                Err(StreamError::Closed)
            );
            Ok::<_, wasmtime::Error>((flushed, closed, empty - link.body.room()))
        })
        .expect("a flush of a body nothing sends must return before the deadline")
    }

    // @behavior NW-294
    #[test]
    fn a_body_nothing_will_send_is_let_go() {
        let refuse = |guest: &mut Invocation, request| {
            let result = guest.handle(request, None).into_answer()?;
            assert!(result.is_err(), "nothing lets the request out");
            Ok(())
        };
        let mut without_network = guest(None);
        let mut with_endpoint = guest(Some(vec![egress::Endpoint::new("127.0.0.1", 1).unwrap()]));
        let authority = "127.0.0.1:1";
        let left = [
            left_of_a_body(&mut without_network, authority, HostOutgoingRequest::drop),
            left_of_a_body(&mut without_network, authority, refuse),
            left_of_a_body(&mut with_endpoint, "other.example", refuse),
            left_of_a_body(&mut with_endpoint, authority, |guest, request| {
                let future = guest
                    .handle(request, None)
                    .into_answer()?
                    .expect("an endpoint names the authority");
                let ready = HostFutureIncomingResponse::subscribe(guest, again(&future))?;
                guest.block(ready)
            }),
        ];
        assert_eq!(
            left,
            [(true, true, 0); 4],
            "an outgoing-body holding 4096 written bytes, whose request is dropped, refused with \
             no network or by its endpoints, or finds no server, must flush at once, answer \
             closed to the next check-write, and leave none of the bytes on the host"
        );
    }

    /// Answers no name, so a request to one never connects and nothing on the
    /// host wakes it.
    struct AnswersNoName;

    impl net::Resolver for AnswersNoName {
        fn resolve(&self, _name: &str) -> net::Resolving {
            Box::pin(std::future::pending())
        }
    }

    /// What the future of a request that never connects answers, once its
    /// connect timeout closed the stream of a body the guest keeps full,
    /// waiting each time by `wait`.
    fn error_after_body_waits(
        wait: impl Fn(&mut Invocation, Resource<OutputStream>) -> wasmtime::Result<()>,
    ) -> Option<ErrorCode> {
        let mut guest = Invocation::hermetic(
            Some(vec![egress::Endpoint::new("held.test", 80).unwrap()]),
            |config| config.resolver = Arc::new(AnswersNoName),
        );
        let future = run_task(Some(Instant::now() + MAX_WAIT), || {
            let request = greeting_request(&mut guest, "held.test")?;
            let body = guest
                .body(again(&request))?
                .expect("the body is handed out once");
            let output = HostOutgoingBody::write(&mut guest, again(&body))?
                .expect("the stream is handed out once");
            let options = HostRequestOptions::new(&mut guest)?;
            guest
                .set_connect_timeout(again(&options), Some(100_000_000))?
                .expect("a connect timeout is taken");
            let future = guest
                .handle(request, Some(options))
                .into_answer()?
                .expect("an endpoint names the authority");
            loop {
                match guest.check_write(again(&output)).into_answer()? {
                    Ok(0) => wait(&mut guest, again(&output))?,
                    Ok(permit) => {
                        let filler = vec![b'x'; usize::try_from(permit).expect("a permit fits")];
                        let _ = HostOutputStream::write(&mut guest, again(&output), filler)
                            .into_answer()?;
                    }
                    // A wait the run's deadline woke finds the timeout passed
                    // too, so only a run still within its own ended by it.
                    Err(_) => {
                        crate::trap::trap_if_fatal()?;
                        return Ok::<_, wasmtime::Error>(future);
                    }
                }
            }
        })
        .expect("a wait to write a body must end at its request's timeout, not the run's deadline");
        settled_error(&mut guest, &future)
    }

    // @behavior NW-295
    #[test]
    fn a_wait_to_write_a_body_ends_at_its_requests_timeout() {
        let errors = [
            error_after_body_waits(|guest, output| {
                let ready = HostOutputStream::subscribe(guest, output)?;
                guest.block(again(&ready))?;
                HostPollable::drop(guest, ready)
            }),
            error_after_body_waits(|guest, output| {
                guest
                    .blocking_write_and_flush(output, b"x".to_vec())
                    .into_answer()
                    .map(drop)
            }),
            error_after_body_waits(|guest, output| {
                guest.blocking_flush(output).into_answer().map(drop)
            }),
        ];
        assert!(
            errors
                .iter()
                .all(|error| matches!(error, Some(ErrorCode::ConnectionTimeout))),
            "an outgoing-body kept full for a request that never connects must close at the \
             connect timeout, whether the guest waits by pollable.block, \
             blocking-write-and-flush, or blocking-flush, and its future must answer \
             connection-timeout; got {errors:?}"
        );
    }

    // @behavior NW-231
    #[test]
    fn a_blocking_flush_whose_body_closes_as_it_waits_answers_success() {
        let mut guest = guest(None);
        let answer = run_task(Some(Instant::now() + MAX_WAIT), || {
            let request = greeting_request(&mut guest, "example.com")?;
            let body = guest
                .body(again(&request))?
                .expect("the body is handed out once");
            let output = HostOutgoingBody::write(&mut guest, again(&body))?
                .expect("the stream is handed out once");
            let link = guest.table_mut().get(&body)?.link.clone();
            let waits = count_waits();
            // Nothing sends the request, so what is written stays until the
            // body closes, as a server going away closes it.
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    wait_until("the flush waiting", || waits.load(Ordering::SeqCst) > 0);
                    link.body.close();
                });
                guest
                    .blocking_write_and_flush(again(&output), b"hello".to_vec())
                    .into_answer()
            })
        });
        assert!(
            matches!(answer, Ok(Ok(()))),
            "output-stream.blocking-write-and-flush to a request body that took every byte and \
             closes while the call waits for them to leave must answer success, not {answer:?}"
        );
    }

    // @behavior NW-163
    #[test]
    fn a_handle_the_guest_does_not_hold_traps_as_it_is_lifted() {
        let (mut store, instance) = super::super::guest::guest(Profile::Hermetic, None);
        let mut request = || {
            call::<(), (i32,)>(&mut store, &instance, "request", ())
                .expect("the guest makes a request")
                .0
        };
        let (named, unnamed) = (request(), request());
        // The call answered first, as the trap leaves the instance unenterable.
        let without = call::<(i32, i32, i32), ()>(&mut store, &instance, "handle", (unnamed, 0, 0));
        let with_options =
            call::<(i32, i32, i32), ()>(&mut store, &instance, "handle", (named, 1, 7));
        assert!(
            with_options.is_err() && without.is_ok(),
            "outgoing-handler.handle naming request-options the guest was never handed must trap \
             as the handle is lifted, and a request with no options must be answered; got \
             {with_options:?} and {without:?}"
        );
    }

    // @behavior NW-252
    #[test]
    fn a_header_list_and_an_unsent_request_each_take_an_open_file() {
        let endpoint = egress::Endpoint::new("example.com", 80).unwrap();
        let mut guest = Invocation::hermetic(Some(vec![endpoint]), |config| {
            config.limits.open_file_limit = Some(4)
        });
        let headers = HostFields::new(&mut guest).expect("one file is left for a list");
        let full = HostFields::new(&mut guest)
            .map(drop)
            .map_err(|trap| trap.to_string());
        let request = HostOutgoingRequest::new(&mut guest, headers).expect("the list's own file");
        let still_full = HostFields::new(&mut guest)
            .map(drop)
            .map_err(|trap| trap.to_string());
        guest
            .set_scheme(again(&request), Some(Scheme::Http))
            .unwrap()
            .unwrap();
        guest
            .set_authority(again(&request), Some("example.com".to_string()))
            .unwrap()
            .unwrap();
        let result = guest
            .handle(own(&request), None)
            .into_answer()
            .map(|answer| answer.is_ok());
        let after_handle = HostFields::new(&mut guest)
            .map(drop)
            .map_err(|trap| trap.to_string());
        let trap = Err("the guest's open files leave no room for what the host holds".to_string());
        assert_eq!(
            (full, still_full, result.ok(), after_handle),
            (trap.clone(), trap.clone(), Some(true), trap),
            "with one file left past the standard streams, fields.constructor must take it and \
             trap past it, outgoing-request.constructor must take the list's file over, and \
             outgoing-handler.handle must hand the request's file to its future"
        );
    }

    // @behavior NW-252
    #[test]
    fn a_response_keeps_its_requests_open_file() {
        let (mut guest, response) = guest_with_response_within(Some(4));
        let with_response = HostFields::new(&mut guest).is_err();
        let its_headers = HostIncomingResponse::headers(&mut guest, again(&response)).is_err();
        let body = guest
            .consume(again(&response))
            .unwrap()
            .expect("the body is handed out once");
        HostIncomingResponse::drop(&mut guest, response).unwrap();
        let with_body = HostFields::new(&mut guest).is_err();
        HostIncomingBody::drop(&mut guest, body).unwrap();
        let after = HostFields::new(&mut guest).is_ok();
        assert_eq!(
            (with_response, its_headers, with_body, after),
            (true, true, true, true),
            "a response whose future is dropped, then its body once the response is, must each \
             keep the one file left past the standard streams, so fields.constructor and \
             incoming-response.headers trap, until the body drops"
        );
    }

    // @behavior NW-252
    #[test]
    fn a_request_body_keeps_its_requests_open_file() {
        let mut guest =
            Invocation::hermetic(None, |config| config.limits.open_file_limit = Some(4));
        let request = greeting_request(&mut guest, "example.com").unwrap();
        let body = guest
            .body(again(&request))
            .unwrap()
            .expect("the body is handed out once");
        HostOutgoingRequest::drop(&mut guest, request).unwrap();
        let with_body = HostFields::new(&mut guest).is_err();
        HostOutgoingBody::drop(&mut guest, body).unwrap();
        let after = HostFields::new(&mut guest).is_ok();
        assert_eq!(
            (with_body, after),
            (true, true),
            "an outgoing-body whose request is dropped must keep the one file left past the \
             standard streams, so fields.constructor traps, until the body drops"
        );
    }

    // @behavior NW-252
    #[test]
    fn a_request_sent_with_its_body_held_takes_one_open_file() {
        let endpoint = egress::Endpoint::new("example.com", 80).unwrap();
        let mut guest = Invocation::hermetic(Some(vec![endpoint]), |config| {
            config.limits.open_file_limit = Some(4)
        });
        let request = greeting_request(&mut guest, "example.com").unwrap();
        let _body = guest
            .body(again(&request))
            .unwrap()
            .expect("the body is handed out once");
        let handled = guest.handle(request, None).into_answer().unwrap();
        assert!(
            handled.is_ok(),
            "with one file left past the standard streams, outgoing-handler.handle of a request \
             whose body the guest holds must send it on the file the two share"
        );
    }
}
