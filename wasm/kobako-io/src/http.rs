//! A `Net::HTTP` subset over WASI 0.2's `wasi:http`, which the guest imports
//! as a core module, as it imports `wasi:sockets` for `TCPSocket`. A request
//! with no block is answered whole, its body read to the end before the call
//! returns; one with a block yields the response first, so `read_body` streams
//! the body as CRuby's does. A refusal raises what CRuby's would, wrapped as
//! CRuby wraps a failed open.

use std::cell::RefCell;
use std::time::Duration;

use beni::prelude::*;
use beni::value::qnil;
use beni::{
    Error, ExceptionClass, ForEach, IntoValue, Module, Mrb, Proc, RArray, RClass, RHash, RModule,
    Symbol, TryConvert, TryIntoValue, Value,
};

use crate::convert::{LiveElements, obj_as_bytes, obj_as_string};
use crate::errno;
use crate::errno::argument_error;
use crate::gc::{collect_descriptors, in_arena_scope, reserve, str_from_read};
use crate::io::{current_block, split_options, time_interval_of};
use crate::socket;
use crate::values::{ivar_get, ivar_set};
use crate::wasi::wasi::http::outgoing_handler::handle;
use crate::wasi::wasi::http::types::{
    ErrorCode, Fields, HeaderError, IncomingBody, Method, OutgoingBody, OutgoingRequest,
    RequestOptions, Scheme, http_error_code,
};
use crate::wasi::wasi::io::streams::{InputStream, StreamError};
use crate::wasi::{MAX_READ, wait_within, write_within};

// What a method leaves on the objects its request passes through, where CRuby
// keeps it in a block's closure. Each object is a data carrier, so these
// names lack `@` and no script reads or lists them; Ruby references keep
// each reachable however a script's `request` holds them.

/// On a session a class method started: the method it is sent once started,
/// and that method's arguments.
const PENDING_CALL: &core::ffi::CStr = c"__pending_call__";
/// On a session an unstarted `request` started: the request it sends again.
const PENDING_REQUEST: &core::ffi::CStr = c"__pending_request__";
/// On a session an unstarted `request` started: the body it was given.
const PENDING_BODY: &core::ffi::CStr = c"__pending_body__";
/// On a session either started: the block the request inside takes.
const PENDING_BLOCK: &core::ffi::CStr = c"__pending_block__";
/// On a request `get` or `send_entity` sent: the `dest` its body goes to.
const BODY_DEST: &core::ffi::CStr = c"__body_dest__";
/// On a request `get` or `send_entity` sent: the block its body goes to.
const BODY_BLOCK: &core::ffi::CStr = c"__body_block__";
/// On a request `get` or `send_entity` sent: the response its block read.
const ANSWERED: &core::ffi::CStr = c"__answered__";
/// On a response handed to a block: the request it answers.
const SENT: &core::ffi::CStr = c"__sent__";
/// On a response whose request ended before its body was read: `true`.
const UNFINISHED: &core::ffi::CStr = c"__unfinished__";

/// A response's head as `wasi:http` answers it, and its body still to read.
struct Answer {
    status: u16,
    headers: Vec<(String, Vec<u8>)>,
    body: UnreadBody,
}

/// A response's body the guest has not read yet, its stream dropped before
/// the body it belongs to, as WASI asks of a child resource.
struct UnreadBody {
    stream: Option<InputStream>,
    body: Option<IncomingBody>,
    /// Whether the response carries a body; one that carries none answers
    /// `nil` for it, as CRuby's does.
    carried: bool,
    /// Whether a `content-length`, not chunks, bounds the body, so one its
    /// server closed inside ends at what arrived, as CRuby's `ignore_eof`
    /// reads it.
    sized: bool,
    /// Why a read of the body failed, which every later read raises again, as
    /// CRuby reads its socket again.
    failure: Option<BodyFailure>,
}

/// Why a response's body never reached its end.
#[derive(Clone, Copy)]
enum BodyFailure {
    TimedOut,
    Reset,
    TlsFailed,
    Malformed,
    CutShort,
}

impl BodyFailure {
    fn of(code: Option<&ErrorCode>) -> Self {
        match code {
            Some(ErrorCode::ConnectionReadTimeout) => Self::TimedOut,
            Some(ErrorCode::ConnectionTerminated) => Self::Reset,
            Some(ErrorCode::TlsProtocolError) => Self::TlsFailed,
            Some(ErrorCode::HttpProtocolError) => Self::Malformed,
            _ => Self::CutShort,
        }
    }

    /// The error CRuby raises for it.
    fn error(self, mrb: &Mrb) -> Error {
        match self {
            Self::TimedOut => net_error(mrb, c"ReadTimeout", "Net::ReadTimeout"),
            Self::Reset => errno::error_alone(mrb, c"ECONNRESET"),
            Self::TlsFailed => ssl_error(mrb, "SSL_read: TLS failed inside the response"),
            Self::Malformed => net_error(mrb, c"HTTPBadResponse", "wrong chunk size line"),
            Self::CutShort => errno::eof_error(mrb),
        }
    }
}

impl UnreadBody {
    /// The next chunk the body holds, `None` at its end; one slower than the
    /// read timeout the host bounds it by raises `Net::ReadTimeout`.
    fn read_chunk(&mut self, mrb: &Mrb) -> Result<Option<Vec<u8>>, Error> {
        if let Some(failure) = self.failure {
            return Err(failure.error(mrb));
        }
        let Some(stream) = &self.stream else {
            return Ok(None);
        };
        reserve(MAX_READ);
        match stream.blocking_read(MAX_READ as u64) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(StreamError::Closed) => {
                self.finish();
                Ok(None)
            }
            Err(StreamError::LastOperationFailed(err)) => {
                match BodyFailure::of(http_error_code(&err).as_ref()) {
                    // A body that ended short: CRuby reads a sized one to what
                    // arrived, and raises `EOFError` inside chunks. What
                    // arrived before TLS failed is not all the server sent, so
                    // a sized body is no exception there.
                    BodyFailure::CutShort if self.sized => {
                        self.finish();
                        Ok(None)
                    }
                    failure => {
                        self.failure = Some(failure);
                        Err(failure.error(mrb))
                    }
                }
            }
        }
    }

    /// Hand each chunk left to `each` as it arrives.
    fn each_chunk(
        &mut self,
        mrb: &Mrb,
        mut each: impl FnMut(Value) -> Result<(), Error>,
    ) -> Result<(), Error> {
        while let Some(chunk) = self.read_chunk(mrb)? {
            // Each chunk is released once `each` returns, so a body larger
            // than the guest's memory streams through a block.
            in_arena_scope(mrb, || each(str_from_read(mrb, &chunk)?.as_value()))?;
        }
        Ok(())
    }

    /// Every byte left, to the end, or `None` for a response that carries no
    /// body.
    fn read_body(&mut self, mrb: &Mrb) -> Result<Option<Vec<u8>>, Error> {
        if !self.carried {
            self.finish();
            return Ok(None);
        }
        let mut rest = Vec::new();
        while let Some(chunk) = self.read_chunk(mrb)? {
            rest.extend(chunk);
        }
        Ok(Some(rest))
    }

    fn finish(&mut self) {
        drop(self.stream.take());
        if let Some(body) = self.body.take() {
            drop(IncomingBody::finish(body));
        }
    }
}

impl Drop for UnreadBody {
    fn drop(&mut self) {
        self.finish();
    }
}

thread_local! {
    /// The bodies a request's block may still stream, each beside the object
    /// id of the response it belongs to, innermost last.
    static STREAMING_BODIES: RefCell<Vec<(i64, UnreadBody)>> = const { RefCell::new(Vec::new()) };
}

/// Each `Net::HTTP::<name>` request class, as net-http's `requests.rb`
/// defines it: its `METHOD`, `REQUEST_HAS_BODY`, and `RESPONSE_HAS_BODY`.
const REQUEST_CLASSES: &[(&core::ffi::CStr, &str, bool, bool)] = &[
    (c"Get", "GET", false, true),
    (c"Head", "HEAD", false, false),
    (c"Post", "POST", true, true),
    (c"Put", "PUT", true, true),
    (c"Delete", "DELETE", false, true),
    (c"Options", "OPTIONS", false, true),
    (c"Patch", "PATCH", true, true),
    (c"Trace", "TRACE", false, true),
    (c"Propfind", "PROPFIND", true, true),
    (c"Proppatch", "PROPPATCH", true, true),
    (c"Mkcol", "MKCOL", true, true),
    (c"Copy", "COPY", false, true),
    (c"Move", "MOVE", false, true),
    (c"Lock", "LOCK", true, true),
    (c"Unlock", "UNLOCK", true, true),
];

/// One request the guest sends: where, how, and what.
struct RequestParts<'a> {
    ssl: bool,
    host: &'a str,
    port: u16,
    method: &'a str,
    path: &'a str,
    headers: Vec<(String, Vec<u8>)>,
    body: Option<Vec<u8>>,
    /// Whether the response may carry a body, as the request permits it.
    response_body: bool,
    timeouts: Timeouts,
}

pub(crate) fn init(mrb: &Mrb) -> Result<(), Error> {
    let object = mrb.class_object();
    let net = mrb.define_module(c"Net")?;
    let standard = mrb.exception_standard_error();
    // As CRuby's timeout library and net-protocol define them.
    let runtime = mrb.exc_get(c"RuntimeError")?;
    let timeout = mrb
        .define_module(c"Timeout")?
        .define_error(mrb, c"Error", runtime)?;
    for name in [c"OpenTimeout", c"ReadTimeout", c"WriteTimeout"] {
        net.define_error(mrb, name, timeout)?;
    }
    net.define_error(mrb, c"HTTPBadResponse", standard)?;
    net.define_error(mrb, c"HTTPHeaderSyntaxError", standard)?;
    define_http_exceptions(mrb, net, standard)?;
    let openssl = mrb.define_module(c"OpenSSL")?;
    let openssl_error = openssl.define_error(mrb, c"OpenSSLError", standard)?;
    openssl
        .define_module(mrb, c"SSL")?
        .define_error(mrb, c"SSLError", openssl_error)?;

    let http = net.define_class(mrb, c"HTTP", object)?;
    http.set_instance_data_tt(mrb)?;
    http.define_singleton_method(mrb, c"start", beni::method!(http_s_start, -1))?;
    http.define_singleton_method(mrb, c"get", beni::method!(http_s_get, -1))?;
    http.define_singleton_method(mrb, c"get_response", beni::method!(http_s_get_response, -1))?;
    http.define_singleton_method(mrb, c"post", beni::method!(http_s_post, -1))?;
    http.define_singleton_method(mrb, c"put", beni::method!(http_s_put, -1))?;
    http.define_singleton_method(mrb, c"post_form", beni::method!(http_s_post_form, 2))?;
    http.define_method(mrb, c"initialize", beni::method!(http_initialize, -1))?;
    http.define_method(mrb, c"address", beni::method!(http_address, 0))?;
    http.define_method(mrb, c"port", beni::method!(http_port, 0))?;
    http.define_method(mrb, c"use_ssl?", beni::method!(http_use_ssl_p, 0))?;
    http.define_method(mrb, c"use_ssl=", beni::method!(http_set_use_ssl, 1))?;
    http.define_method(mrb, c"open_timeout", beni::method!(http_open_timeout, 0))?;
    http.define_method(
        mrb,
        c"open_timeout=",
        beni::method!(http_set_open_timeout, 1),
    )?;
    http.define_method(mrb, c"read_timeout", beni::method!(http_read_timeout, 0))?;
    http.define_method(
        mrb,
        c"read_timeout=",
        beni::method!(http_set_read_timeout, 1),
    )?;
    http.define_method(mrb, c"write_timeout", beni::method!(http_write_timeout, 0))?;
    http.define_method(
        mrb,
        c"write_timeout=",
        beni::method!(http_set_write_timeout, 1),
    )?;
    http.define_method(mrb, c"start", beni::method!(http_start, 0))?;
    http.define_method(mrb, c"finish", beni::method!(http_finish, 0))?;
    http.define_method(mrb, c"started?", beni::method!(http_started_p, 0))?;
    http.define_method(mrb, c"inspect", beni::method!(http_inspect, 0))?;
    http.define_method(mrb, c"request", beni::method!(http_request, -1))?;
    for (name, func) in [
        (c"request_get", beni::method!(http_request_get, -1)),
        (c"request_head", beni::method!(http_request_head, -1)),
        (c"request_post", beni::method!(http_request_post, -1)),
        (c"request_put", beni::method!(http_request_put, -1)),
        (c"send_request", beni::method!(http_send_request, -1)),
    ] {
        http.define_method(mrb, name, func)?;
    }
    for (name, func) in [
        (c"get", beni::method!(http_get, -1)),
        (c"head", beni::method!(http_head, -1)),
        (c"delete", beni::method!(http_delete, -1)),
        (c"options", beni::method!(http_options, -1)),
        (c"post", beni::method!(http_post, -1)),
        (c"put", beni::method!(http_put, -1)),
        (c"patch", beni::method!(http_patch, -1)),
        (c"trace", beni::method!(http_trace, -1)),
        (c"propfind", beni::method!(http_propfind, -1)),
        (c"proppatch", beni::method!(http_proppatch, -1)),
        (c"mkcol", beni::method!(http_mkcol, -1)),
        (c"copy", beni::method!(http_copy, -1)),
        (c"move", beni::method!(http_move, -1)),
        (c"lock", beni::method!(http_lock, -1)),
        (c"unlock", beni::method!(http_unlock, -1)),
    ] {
        http.define_method(mrb, name, func)?;
    }

    let generic = net.define_class(mrb, c"HTTPGenericRequest", object)?;
    generic.set_instance_data_tt(mrb)?;
    generic.define_method(mrb, c"initialize", beni::method!(generic_initialize, -1))?;
    generic.define_method(mrb, c"method", beni::method!(request_method, 0))?;
    generic.define_method(
        mrb,
        c"request_body_permitted?",
        beni::method!(request_body_permitted_p, 0),
    )?;
    generic.define_method(
        mrb,
        c"response_body_permitted?",
        beni::method!(response_body_permitted_p, 0),
    )?;
    generic.define_method(mrb, c"path", beni::method!(request_path, 0))?;
    generic.define_method(mrb, c"uri", beni::method!(uri_of, 0))?;
    generic.define_method(mrb, c"body", beni::method!(request_body, 0))?;
    generic.define_method(mrb, c"body=", beni::method!(request_set_body, 1))?;
    generic.define_method(mrb, c"[]", beni::method!(header_aref, 1))?;
    generic.define_method(mrb, c"[]=", beni::method!(request_aset, 2))?;
    generic.define_method(mrb, c"each_header", beni::method!(header_each, 0))?;
    generic.define_method(mrb, c"to_hash", beni::method!(header_to_hash, 0))?;
    generic.define_method(mrb, c"inspect", beni::method!(request_inspect, 0))?;
    generic.define_method(mrb, c"key?", beni::method!(header_key_p, 1))?;
    generic.define_method(mrb, c"delete", beni::method!(header_delete, 1))?;
    generic.define_method(mrb, c"content_type", beni::method!(header_content_type, 0))?;
    generic.define_method(
        mrb,
        c"content_type=",
        beni::method!(request_set_content_type, 1),
    )?;
    generic.define_method(mrb, c"basic_auth", beni::method!(request_basic_auth, 2))?;
    generic.define_method(
        mrb,
        c"set_form_data",
        beni::method!(request_set_form_data, -1),
    )?;
    generic.define_method(mrb, c"form_data=", beni::method!(request_set_form_data, -1))?;
    let request = net.define_class(mrb, c"HTTPRequest", generic)?;
    request.define_method(mrb, c"initialize", beni::method!(request_initialize, -1))?;
    for &(name, method, request_has_body, response_has_body) in REQUEST_CLASSES {
        let class = http.define_class(mrb, name, request)?;
        class.const_set(mrb, c"METHOD", mrb.str_new(method.as_bytes())?)?;
        class.const_set(mrb, c"REQUEST_HAS_BODY", request_has_body)?;
        class.const_set(mrb, c"RESPONSE_HAS_BODY", response_has_body)?;
    }

    let response = net.define_class(mrb, c"HTTPResponse", object)?;
    response.set_instance_data_tt(mrb)?;
    response.define_method(mrb, c"code", beni::method!(response_code, 0))?;
    response.define_method(mrb, c"uri", beni::method!(uri_of, 0))?;
    response.define_method(mrb, c"message", beni::method!(response_message, 0))?;
    response.define_method(mrb, c"body", beni::method!(response_body, 0))?;
    response.define_method(mrb, c"read_body", beni::method!(response_read_body, -1))?;
    response.define_method(mrb, c"value", beni::method!(response_value, 0))?;
    response.define_method(mrb, c"[]", beni::method!(header_aref, 1))?;
    response.define_method(mrb, c"each_header", beni::method!(header_each, 0))?;
    response.define_method(mrb, c"to_hash", beni::method!(header_to_hash, 0))?;
    response.define_method(mrb, c"key?", beni::method!(header_key_p, 1))?;
    response.define_method(mrb, c"content_type", beni::method!(header_content_type, 0))?;
    response.define_method(
        mrb,
        c"content_length",
        beni::method!(response_content_length, 0),
    )?;
    response.define_method(mrb, c"header", beni::method!(response_header, 0))?;
    response.define_method(
        mrb,
        c"http_version",
        beni::method!(response_http_version, 0),
    )?;
    response.define_method(mrb, c"code_type", beni::method!(response_code_type, 0))?;
    response.define_method(mrb, c"inspect", beni::method!(response_inspect, 0))?;
    for name in [
        c"HTTPInformation",
        c"HTTPSuccess",
        c"HTTPRedirection",
        c"HTTPClientError",
        c"HTTPServerError",
        c"HTTPUnknownResponse",
    ] {
        net.define_class(mrb, name, response)?;
    }
    for (status, name, _) in STATUSES {
        let family: RClass = net.const_get(mrb, family_of(*status))?;
        net.define_class(mrb, *name, family)?;
    }
    for (alias, name) in STATUS_ALIASES {
        let class: RClass = net.const_get(mrb, *name)?;
        net.const_set(mrb, *alias, class)?;
    }
    Ok(())
}

/// The errors `value` raises, each beneath its `Net::Proto*` family and
/// carrying `response` through `Net::HTTPExceptions`, as CRuby's are.
fn define_http_exceptions(mrb: &Mrb, net: RModule, standard: ExceptionClass) -> Result<(), Error> {
    let protocol = net.define_error(mrb, c"ProtocolError", standard)?;
    let exceptions = net.define_module(mrb, c"HTTPExceptions")?;
    exceptions.define_method(mrb, c"response", beni::method!(exception_response, 0))?;
    for (name, family) in [
        (c"HTTPError", None),
        (c"HTTPRetriableError", Some(c"ProtoRetriableError")),
        (c"HTTPClientException", Some(c"ProtoServerError")),
        (c"HTTPFatalError", Some(c"ProtoFatalError")),
    ] {
        let parent = match family {
            Some(family) => net.define_error(mrb, family, protocol)?,
            None => protocol,
        };
        net.define_error(mrb, name, parent)?
            .include_module(mrb, exceptions)?;
    }
    Ok(())
}

fn to_text(mrb: &Mrb, value: Value) -> Result<String, Error> {
    obj_as_string(mrb, value)?.to_string(mrb)
}

/// `Net::HTTP.new(address, port = nil, p_addr = :ENV, ...)`: port 80 unless
/// written, decided here, as CRuby's `use_ssl=` leaves the port as it was.
/// A request reaches only its own endpoint, so a proxy the script names
/// raises `NotImplementedError`; `:ENV` names none, as the guest holds no
/// `http_proxy`.
fn http_initialize(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 1..=8)?;
    let address = args[0];
    let port = args.get(1).copied().unwrap_or(qnil().as_value());
    let proxy = args.get(2..).unwrap_or_default();
    let env = Symbol::new(mrb, "ENV")?.as_value();
    let names_proxy = proxy.iter().enumerate().any(|(at, given)| {
        !given.is_nil()
            && !(at == 0
                && given
                    .funcall::<_, _, bool>(mrb, c"==", [env])
                    .unwrap_or(false))
    });
    if names_proxy {
        return Err(errno::not_implemented(mrb, "Net::HTTP reaches no proxy"));
    }
    let port = if port.is_nil() {
        HTTP_PORT.into_value(mrb)
    } else {
        port
    };
    ivar_set(
        mrb,
        self_,
        c"@address",
        to_text(mrb, address)?.try_into_value(mrb)?,
    )?;
    ivar_set(mrb, self_, c"@port", port)?;
    ivar_set(mrb, self_, c"@started", false.into_value(mrb))?;
    ivar_set(mrb, self_, c"@use_ssl", false.into_value(mrb))?;
    for name in [c"@open_timeout", c"@read_timeout", c"@write_timeout"] {
        ivar_set(mrb, self_, name, DEFAULT_TIMEOUT.into_value(mrb))?;
    }
    Ok(qnil().as_value())
}

/// The seconds each of `Net::HTTP`'s timeouts starts at, as CRuby's.
const DEFAULT_TIMEOUT: i64 = 60;

/// The ports `http_default_port` and `https_default_port` answer in CRuby.
const HTTP_PORT: i64 = 80;
const HTTPS_PORT: i64 = 443;

fn http_open_timeout(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@open_timeout")
}

fn http_set_open_timeout(mrb: &Mrb, self_: Value, sec: Value) -> Result<Value, Error> {
    ivar_set(mrb, self_, c"@open_timeout", sec)?;
    Ok(sec)
}

fn http_read_timeout(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@read_timeout")
}

fn http_set_read_timeout(mrb: &Mrb, self_: Value, sec: Value) -> Result<Value, Error> {
    ivar_set(mrb, self_, c"@read_timeout", sec)?;
    Ok(sec)
}

fn http_write_timeout(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@write_timeout")
}

fn http_set_write_timeout(mrb: &Mrb, self_: Value, sec: Value) -> Result<Value, Error> {
    ivar_set(mrb, self_, c"@write_timeout", sec)?;
    Ok(sec)
}

/// The timeout an `ivar` sets, `None` for `nil`, which waits on.
fn timeout_of(mrb: &Mrb, self_: Value, name: &core::ffi::CStr) -> Result<Option<Duration>, Error> {
    time_interval_of(mrb, ivar_get(mrb, self_, name)?)
}

/// How long a request may wait to open, to read, and to write. The host bounds
/// the connect by `open_timeout`, and the wait for the head and for each part
/// of the body by `read_timeout`, as `request-options` lets it, since only the
/// host sees the connect apart and tells a stalled body from one cut short.
#[derive(Clone, Copy)]
struct Timeouts {
    open: Option<Duration>,
    read: Option<Duration>,
    write: Option<Duration>,
}

impl Timeouts {
    fn of(mrb: &Mrb, self_: Value) -> Result<Self, Error> {
        Ok(Self {
            open: timeout_of(mrb, self_, c"@open_timeout")?,
            read: timeout_of(mrb, self_, c"@read_timeout")?,
            write: timeout_of(mrb, self_, c"@write_timeout")?,
        })
    }

    /// The options a request leaves with: its connect bounded by `open`, and
    /// its head and each part of its body by `read`.
    fn options(&self) -> RequestOptions {
        let nanos = |timeout: Option<Duration>| {
            timeout.map(|timeout| u64::try_from(timeout.as_nanos()).unwrap_or(u64::MAX))
        };
        let options = RequestOptions::new();
        // kobako's host takes every timeout, so none of the sets fails.
        let _ = options.set_connect_timeout(nanos(self.open));
        let _ = options.set_first_byte_timeout(nanos(self.read));
        let _ = options.set_between_bytes_timeout(nanos(self.read));
        options
    }
}

fn http_address(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@address")
}

fn http_port(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@port")
}

/// The port a session dials, read as `TCPSocket.open` reads the one CRuby's
/// hands it.
fn port_of(mrb: &Mrb, self_: Value) -> Result<u16, Error> {
    socket::port_of(mrb, ivar_get(mrb, self_, c"@port")?)
}

/// `inspect`: the address, the port, and whether a session is open, as
/// CRuby's `#<Net::HTTP example.com:80 open=false>`.
fn http_inspect(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let class = to_text(mrb, self_.funcall::<_, _, Value>(mrb, c"class", ())?)?;
    let address = to_text(mrb, ivar_get(mrb, self_, c"@address")?)?;
    let port = to_text(mrb, ivar_get(mrb, self_, c"@port")?)?;
    let open = http_started_p(mrb, self_)?;
    format!("#<{class} {address}:{port} open={open}>").try_into_value(mrb)
}

fn uses_ssl(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(ivar_get(mrb, self_, c"@use_ssl")?.to_bool())
}

fn http_use_ssl_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    uses_ssl(mrb, self_)
}

/// `use_ssl = flag`; changing it once the session started raises `IOError`,
/// as CRuby's does.
fn http_set_use_ssl(mrb: &Mrb, self_: Value, flag: Value) -> Result<Value, Error> {
    if http_started_p(mrb, self_)? && uses_ssl(mrb, self_)? != flag.to_bool() {
        return Err(errno::io_error(
            mrb,
            "use_ssl value changed, but session already started",
        ));
    }
    ivar_set(mrb, self_, c"@use_ssl", flag.to_bool().into_value(mrb))?;
    Ok(flag)
}

/// Each request opens its own connection, so a session holds nothing open.
fn http_start(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let block = current_block(mrb)?;
    run_session(mrb, self_, block)
}

/// Start a session, yielding to `block` and finishing once it returns; one
/// already open raises `IOError`, as CRuby's does.
fn run_session(mrb: &Mrb, self_: Value, block: Option<Proc>) -> Result<Value, Error> {
    if http_started_p(mrb, self_)? {
        return Err(errno::io_error(mrb, "HTTP session already opened"));
    }
    ivar_set(mrb, self_, c"@started", true.into_value(mrb))?;
    let Some(block) = block else {
        return Ok(self_);
    };
    let answer = block.call(mrb, [self_]);
    ivar_set(mrb, self_, c"@started", false.into_value(mrb))?;
    answer
}

/// `finish` closes the session; with none open it raises `IOError`, as
/// CRuby's does.
fn http_finish(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    if !http_started_p(mrb, self_)? {
        return Err(errno::io_error(mrb, "HTTP session not yet started"));
    }
    ivar_set(mrb, self_, c"@started", false.into_value(mrb))?;
    Ok(qnil().as_value())
}

fn http_started_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(ivar_get(mrb, self_, c"@started")?.to_bool())
}

/// `Net::HTTP.start(address, port = nil, use_ssl: false, open_timeout: 60,
/// read_timeout: 60, write_timeout: 60) { |http| ... }`; with no port,
/// `use_ssl: true` takes 443, as CRuby's does.
fn http_s_start(mrb: &Mrb, class: RClass, args: &[Value]) -> Result<Value, Error> {
    let block = current_block(mrb)?;
    let (positional, options) = split_options(args);
    let mut positional = positional.to_vec();
    if let Some(options) = options {
        let use_ssl: Value = options.aref(mrb, Symbol::new(mrb, "use_ssl")?)?;
        let port_given = positional.get(1).is_some_and(|port| !port.is_nil());
        // Only the port's place changes, so a proxy named after it still
        // reaches `new`, which refuses it.
        if use_ssl.to_bool() && !port_given {
            match positional.get_mut(1) {
                Some(port) => *port = HTTPS_PORT.into_value(mrb),
                None => positional.push(HTTPS_PORT.into_value(mrb)),
            }
        }
    }
    let http: Value = class.funcall(mrb, c"new", positional.as_slice())?;
    if let Some(options) = options {
        set_options(mrb, http, options)?;
    }
    match block {
        Some(block) => http.funcall_with_block(mrb, c"start", (), block),
        None => http.funcall(mrb, c"start", ()),
    }
}

/// Set what each option `Net::HTTP.start` takes names, as its writer would.
fn set_options(mrb: &Mrb, http: Value, options: RHash) -> Result<(), Error> {
    for (key, name) in [
        ("use_ssl", c"@use_ssl"),
        ("open_timeout", c"@open_timeout"),
        ("read_timeout", c"@read_timeout"),
        ("write_timeout", c"@write_timeout"),
    ] {
        let key = Symbol::new(mrb, key)?;
        if options.funcall::<_, _, bool>(mrb, c"key?", [key.as_value()])? {
            let value = options.aref::<_, Value>(mrb, key)?;
            if name == c"@use_ssl" {
                ivar_set(mrb, http, name, value.to_bool().into_value(mrb))?;
            } else {
                ivar_set(mrb, http, name, value)?;
            }
        }
    }
    Ok(())
}

/// `Net::HTTP.get(host, path, port = nil)` or `Net::HTTP.get(uri, headers =
/// nil)`: the body of a GET.
fn http_s_get(mrb: &Mrb, class: RClass, args: &[Value]) -> Result<Value, Error> {
    let response = get_response(mrb, class, args, None)?;
    response.funcall(mrb, c"body", ())
}

/// `Net::HTTP.get_response(host, path, port = nil)` or
/// `Net::HTTP.get_response(uri, headers = nil)`, with `{ |response| }`: the
/// response to a GET, handed to a block before its body is read.
fn http_s_get_response(mrb: &Mrb, class: RClass, args: &[Value]) -> Result<Value, Error> {
    get_response(mrb, class, args, current_block(mrb)?)
}

/// A GET sent through `request_get` within `start`, as net-http's
/// `get_response` sends it, so a script's own `start`, `request_get`, and
/// `request` each see it. A path that is not a Hash names a host and path;
/// otherwise the first argument is a URI and the second its headers.
fn get_response(
    mrb: &Mrb,
    class: RClass,
    args: &[Value],
    block: Option<Proc>,
) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 1..=3)?;
    let target = args[0];
    let second = args.get(1).copied().unwrap_or(qnil().as_value());
    if second.to_bool() && RHash::from_value(second).is_none() {
        let port = args.get(2).copied().unwrap_or(qnil().as_value());
        let http: Value = class.funcall(mrb, c"new", [target, port])?;
        return start_sending(mrb, http, "request_get", &[second], block);
    }
    let http = session_for(mrb, class, target)?;
    start_sending(mrb, http, "request_get", &[target, second], block)
}

/// `Net::HTTP.post(url, data, header = nil)`: `post` within a session for
/// `url`, as net-http's.
fn http_s_post(mrb: &Mrb, class: RClass, args: &[Value]) -> Result<Value, Error> {
    send_entity_to(mrb, class, "post", args)
}

/// `Net::HTTP.put(url, data, header = nil)`: `put` within a session for
/// `url`, as net-http's.
fn http_s_put(mrb: &Mrb, class: RClass, args: &[Value]) -> Result<Value, Error> {
    send_entity_to(mrb, class, "put", args)
}

/// The method `name` of `url`, its data, and its header, within a session for
/// `url`.
fn send_entity_to(mrb: &Mrb, class: RClass, name: &str, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 2..=3)?;
    let (url, data) = (args[0], args[1]);
    let header = args.get(2).copied().unwrap_or(qnil().as_value());
    let http = session_for(mrb, class, url)?;
    start_sending(mrb, http, name, &[url, data, header], None)
}

/// `Net::HTTP.post_form(url, params)`: a POST of `params` as a form, with
/// `url`'s user as basic authentication, as net-http's.
fn http_s_post_form(mrb: &Mrb, class: RClass, url: Value, params: Value) -> Result<Value, Error> {
    let post: Value = class.const_get(mrb, c"Post")?;
    let request: Value = post.funcall(mrb, c"new", [url])?;
    request.funcall::<_, _, Value>(mrb, c"form_data=", [params])?;
    let user: Value = url.funcall(mrb, c"user", ())?;
    if user.to_bool() {
        let password: Value = url.funcall(mrb, c"password", ())?;
        request.funcall::<_, _, Value>(mrb, c"basic_auth", [user, password])?;
    }
    let http = session_for(mrb, class, url)?;
    start_sending(mrb, http, "request", &[request], None)
}

/// A session for `url`'s host and port, over TLS when its scheme is `https`,
/// as net-http's class methods start one.
fn session_for(mrb: &Mrb, class: RClass, url: Value) -> Result<Value, Error> {
    let host: Value = url.funcall(mrb, c"hostname", ())?;
    let port: Value = url.funcall(mrb, c"port", ())?;
    let scheme: Value = url.funcall(mrb, c"scheme", ())?;
    let http: Value = class.funcall(mrb, c"new", [host, port])?;
    let ssl = !scheme.is_nil() && to_text(mrb, scheme)? == "https";
    http.funcall::<_, _, Value>(mrb, c"use_ssl=", [ssl.into_value(mrb)])?;
    Ok(http)
}

/// `http.start { |http| http.name(*args, &block) }`.
fn start_sending(
    mrb: &Mrb,
    http: Value,
    name: &str,
    args: &[Value],
    block: Option<Proc>,
) -> Result<Value, Error> {
    let mut call = vec![Symbol::new(mrb, name)?.as_value()];
    call.extend_from_slice(args);
    ivar_set(
        mrb,
        http,
        PENDING_CALL,
        mrb.ary_new_from_values(&call)?.as_value(),
    )?;
    ivar_set(mrb, http, PENDING_BLOCK, block_or_nil(block))?;
    http.funcall_with_block(mrb, c"start", (), mrb.proc_new(send_pending))
}

/// The block `start_sending` hands `start`: the call and block it left on
/// the session it is yielded.
fn send_pending(mrb: &Mrb, args: &[Value], _: Option<Proc>) -> Result<Value, Error> {
    let http = args.first().copied().unwrap_or(qnil().as_value());
    let call = RArray::try_convert(ivar_get(mrb, http, PENDING_CALL)?, mrb)?
        .iter(mrb)
        .collect::<Vec<_>>();
    match Proc::from_value(ivar_get(mrb, http, PENDING_BLOCK)?) {
        Some(block) => http.funcall_with_block(mrb, c"__send__", call.as_slice(), block),
        None => http.funcall(mrb, c"__send__", call.as_slice()),
    }
}

/// `get(path, initheader = nil, dest = nil) { |chunk| }`.
fn http_get(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 1..=3)?;
    let path = args[0];
    let header = args.get(1).copied().unwrap_or(qnil().as_value());
    let dest = dest_of(mrb, args, (2, 1), false)?;
    let request = request(mrb, c"Get", path, header)?;
    request_reading_body(mrb, self_, request, None, dest)
}

/// `head(path, initheader = nil)`.
fn http_head(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Head", args, (MethodArgs::Path, None))
}

/// `delete(path, initheader = {"Depth" => "Infinity"})`.
fn http_delete(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(
        mrb,
        self_,
        c"Delete",
        args,
        (MethodArgs::Path, Some("Infinity")),
    )
}

/// `options(path, initheader = nil)`.
fn http_options(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Options", args, (MethodArgs::Path, None))
}

/// `trace(path, initheader = nil)`.
fn http_trace(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Trace", args, (MethodArgs::Path, None))
}

/// `copy(path, initheader = nil)`.
fn http_copy(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Copy", args, (MethodArgs::Path, None))
}

/// `move(path, initheader = nil)`.
fn http_move(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Move", args, (MethodArgs::Path, None))
}

/// `put(path, data, initheader = nil)`.
fn http_put(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Put", args, (MethodArgs::Body, None))
}

/// `proppatch(path, body, initheader = nil)`.
fn http_proppatch(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Proppatch", args, (MethodArgs::Body, None))
}

/// `lock(path, body, initheader = nil)`.
fn http_lock(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Lock", args, (MethodArgs::Body, None))
}

/// `unlock(path, body, initheader = nil)`.
fn http_unlock(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Unlock", args, (MethodArgs::Body, None))
}

/// `propfind(path, body = nil, initheader = {"Depth" => "0"})`.
fn http_propfind(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(
        mrb,
        self_,
        c"Propfind",
        args,
        (MethodArgs::OptionalBody, Some("0")),
    )
}

/// `mkcol(path, body = nil, initheader = nil)`.
fn http_mkcol(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_method(mrb, self_, c"Mkcol", args, (MethodArgs::OptionalBody, None))
}

/// The arguments a request method handing no block takes, as net-http defines
/// each.
enum MethodArgs {
    /// `(path, initheader)`.
    Path,
    /// `(path, body, initheader = nil)`.
    Body,
    /// `(path, body = nil, initheader)`.
    OptionalBody,
}

/// A `Net::HTTP::<class>` of the path, body, and headers among `args`, as
/// `method_args` places them, sent through `request` and read whole. Headers
/// left out default to a `Depth` of `depth` where the method names one, as
/// net-http's `delete` and `propfind` do.
fn send_method(
    mrb: &Mrb,
    http: Value,
    class: &core::ffi::CStr,
    args: &[Value],
    (method_args, depth): (MethodArgs, Option<&str>),
) -> Result<Value, Error> {
    let (least, header_at) = match method_args {
        MethodArgs::Path => (1, 1),
        MethodArgs::Body => (2, 2),
        MethodArgs::OptionalBody => (1, 2),
    };
    mrb.check_arity(args.len(), least..=header_at + 1)?;
    let header = match (args.get(header_at), depth) {
        (Some(header), _) => *header,
        (None, None) => qnil().as_value(),
        (None, Some(depth)) => {
            let header = mrb.hash_new();
            header.aset(mrb, "Depth", depth)?;
            header.as_value()
        }
    };
    let body = match method_args {
        MethodArgs::Path => None,
        MethodArgs::Body | MethodArgs::OptionalBody => {
            Some(args.get(1).copied().unwrap_or(qnil().as_value()))
        }
    };
    let request = request(mrb, class, args[0], header)?;
    call_request(mrb, http, request, body, None)
}

fn http_post(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_entity(mrb, self_, c"Post", args)
}

fn http_patch(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    send_entity(mrb, self_, c"Patch", args)
}

/// `post(path, data, initheader = nil, dest = nil) { |chunk| }` and its kin,
/// a `Net::HTTP::<class>` carrying `data`, as net-http's `send_entity`.
fn send_entity(
    mrb: &Mrb,
    self_: Value,
    class: &core::ffi::CStr,
    args: &[Value],
) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 2..=4)?;
    let (path, data) = (args[0], args[1]);
    let header = args.get(2).copied().unwrap_or(qnil().as_value());
    let dest = dest_of(mrb, args, (3, 2), false)?;
    let request = request(mrb, class, path, header)?;
    request_reading_body(mrb, self_, request, Some(data), dest)
}

/// Send `request` through `request` with a block reading the response's
/// body into `dest` or the block the method was given, and answer the
/// response that block saw, as net-http's `get` and `send_entity` do.
fn request_reading_body(
    mrb: &Mrb,
    http: Value,
    request: Value,
    data: Option<Value>,
    dest: Option<Value>,
) -> Result<Value, Error> {
    ivar_set(mrb, request, BODY_DEST, dest.unwrap_or(qnil().as_value()))?;
    ivar_set(mrb, request, BODY_BLOCK, block_or_nil(current_block(mrb)?))?;
    let read_body = mrb.proc_new(read_body_as_asked);
    call_request(mrb, http, request, data, Some(read_body))?;
    ivar_get(mrb, request, ANSWERED)
}

/// The block `get` and `send_entity` hand `request`: `read_body` into what
/// the response's request was given, the response kept as their answer.
fn read_body_as_asked(mrb: &Mrb, args: &[Value], _: Option<Proc>) -> Result<Value, Error> {
    let response = args.first().copied().unwrap_or(qnil().as_value());
    let request = ivar_get(mrb, response, SENT)?;
    let dest = ivar_get(mrb, request, BODY_DEST)?;
    match Proc::from_value(ivar_get(mrb, request, BODY_BLOCK)?) {
        Some(block) => {
            response.funcall_with_block::<_, _, Value>(mrb, c"read_body", [dest], block)?
        }
        None => response.funcall::<_, _, Value>(mrb, c"read_body", [dest])?,
    };
    if !request.is_nil() {
        ivar_set(mrb, request, ANSWERED, response)?;
    }
    Ok(response)
}

/// A `Net::HTTP::<class>` for `path` and `header`.
fn request(mrb: &Mrb, class: &core::ffi::CStr, path: Value, header: Value) -> Result<Value, Error> {
    let http: RClass = mrb.module_get(c"Net")?.const_get(mrb, c"HTTP")?;
    let class: RClass = http.const_get(mrb, class)?;
    class.funcall(mrb, c"new", [path, header])
}

/// `request_get(path, initheader = nil) { |response| }`.
fn http_request_get(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    request_through(mrb, self_, c"Get", args, false)
}

/// `request_head(path, initheader = nil) { |response| }`.
fn http_request_head(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    request_through(mrb, self_, c"Head", args, false)
}

/// `request_post(path, data, initheader = nil) { |response| }`.
fn http_request_post(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    request_through(mrb, self_, c"Post", args, true)
}

/// `request_put(path, data, initheader = nil) { |response| }`.
fn http_request_put(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    request_through(mrb, self_, c"Put", args, true)
}

/// `send_request(name, path, data = nil, header = nil)`: a generic request
/// of the method `name`, carrying a body only with `data` and permitting a
/// response body unless it is a HEAD, sent through `request`, as net-http's.
fn http_send_request(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 2..=4)?;
    let (name, path) = (args[0], args[1]);
    let data = args.get(2).copied().unwrap_or(qnil().as_value());
    let header = args.get(3).copied().unwrap_or(qnil().as_value());
    let response_has_body = to_text(mrb, name)? != "HEAD";
    let generic: RClass = mrb
        .module_get(c"Net")?
        .const_get(mrb, c"HTTPGenericRequest")?;
    let request = generic.funcall(
        mrb,
        c"new",
        [
            name,
            data.to_bool().into_value(mrb),
            response_has_body.into_value(mrb),
            path,
            header,
        ],
    )?;
    call_request(mrb, self_, request, Some(data), None)
}

/// A `Net::HTTP::<class>` of the path and headers among `args`, sent with
/// the data before them if it `carries_data`, through `request` with the
/// block the caller was given, as net-http's `request_get` and its kin.
fn request_through(
    mrb: &Mrb,
    http: Value,
    class: &core::ffi::CStr,
    args: &[Value],
    carries_data: bool,
) -> Result<Value, Error> {
    let required = 1 + usize::from(carries_data);
    mrb.check_arity(args.len(), required..=required + 1)?;
    let header = args.get(required).copied().unwrap_or(qnil().as_value());
    let request = request(mrb, class, args[0], header)?;
    let data = carries_data.then(|| args[1]);
    call_request(mrb, http, request, data, current_block(mrb)?)
}

/// `http.request(request, data) { ... }` through method dispatch, so a
/// script's own `request` sees every request, as net-http's methods call it.
fn call_request(
    mrb: &Mrb,
    http: Value,
    request: Value,
    data: Option<Value>,
    block: Option<Proc>,
) -> Result<Value, Error> {
    let mut args = vec![request];
    args.extend(data);
    match block {
        Some(block) => http.funcall_with_block(mrb, c"request", args.as_slice(), block),
        None => http.funcall(mrb, c"request", args.as_slice()),
    }
}

/// `request(req, body = nil) { |response| }`: send a `Net::HTTP::Get` or one
/// of its kin; a block is handed the response before its body is read. One
/// outside a session calls `request` again within one, as CRuby's does, so a
/// script's own `request` sees it twice, the second time started.
fn http_request(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 1..=2)?;
    let request = args[0];
    let body = args.get(1).copied().filter(|body| !body.is_nil());
    let block = current_block(mrb)?;
    if !http_started_p(mrb, self_)? {
        let body = args.get(1).copied().unwrap_or(qnil().as_value());
        ivar_set(mrb, self_, PENDING_REQUEST, request)?;
        ivar_set(mrb, self_, PENDING_BODY, body)?;
        ivar_set(mrb, self_, PENDING_BLOCK, block_or_nil(block))?;
        let request_pending = mrb.proc_new(request_pending);
        return self_.funcall_with_block(mrb, c"start", (), request_pending);
    }
    transport_request(mrb, self_, request, body, block)
}

/// The block an unstarted `request` hands `start`: `request` again of what
/// it left on the session it is yielded.
fn request_pending(mrb: &Mrb, args: &[Value], _: Option<Proc>) -> Result<Value, Error> {
    let http = args.first().copied().unwrap_or(qnil().as_value());
    let request = ivar_get(mrb, http, PENDING_REQUEST)?;
    let body = ivar_get(mrb, http, PENDING_BODY)?;
    let block = Proc::from_value(ivar_get(mrb, http, PENDING_BLOCK)?);
    call_request(mrb, http, request, Some(body), block)
}

/// `block` as a value to leave on an object, `nil` for none.
fn block_or_nil(block: Option<Proc>) -> Value {
    block.map_or(qnil().as_value(), |block| block.as_value())
}

/// Send `request`, with `body` in place of the one it holds, as CRuby's
/// `set_body_internal` takes it: both raise `ArgumentError`, and a request
/// that carries a body but holds none sends it empty. A body sent with no
/// `content-type` sends `application/x-www-form-urlencoded`, as CRuby's
/// `supply_default_content_type` sets it.
fn transport_request(
    mrb: &Mrb,
    http: Value,
    request: Value,
    body: Option<Value>,
    block: Option<Proc>,
) -> Result<Value, Error> {
    let request_body =
        Some(ivar_get(mrb, request, c"@body")?).filter(|request_body| !request_body.is_nil());
    let body = match (body, request_body) {
        (Some(_), Some(_)) => {
            return Err(argument_error(
                mrb,
                "both of body argument and HTTPRequest#body set",
            ));
        }
        (Some(body), None) | (None, Some(body)) => Some(obj_as_bytes(mrb, body)?),
        (None, None) => request_body_permitted_p(mrb, request)?.then(Vec::new),
    };
    if body.is_some() && header_content_type(mrb, request)?.is_nil() {
        let media = mrb
            .str_new_static(b"application/x-www-form-urlencoded")
            .as_value();
        request_set_content_type(mrb, request, media)?;
    }
    update_uri(mrb, request, http)?;
    send_from(mrb, http, request, body, block)
}

/// A copy of `request`'s URI on `response`, as CRuby's `res.uri = req.uri`.
fn answer_uri(mrb: &Mrb, response: Value, request: Value) -> Result<(), Error> {
    let uri = ivar_get(mrb, request, c"@uri")?;
    let copy = if uri.is_nil() {
        uri
    } else {
        uri.funcall(mrb, c"dup", ())?
    };
    ivar_set(mrb, response, c"@uri", copy)
}

/// A request's `@header`, each name to its list of values.
fn headers_of(mrb: &Mrb, header: Value) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let Some(hash) = RHash::from_value(header) else {
        return Ok(Vec::new());
    };
    let mut headers = Vec::new();
    hash.foreach(mrb, |name: Value, values: RArray| {
        let name = to_text(mrb, name)?;
        for value in values.iter(mrb) {
            headers.push((name.clone(), obj_as_bytes(mrb, value)?));
        }
        Ok(ForEach::Continue)
    })?;
    Ok(headers)
}

/// Send `request` from the session `self_` with `body`, its response handed
/// to `block` before its body is read, and linked back to `request` so the
/// block `get` hands `request` finds what to read the body into.
fn send_from(
    mrb: &Mrb,
    self_: Value,
    request: Value,
    body: Option<Vec<u8>>,
    block: Option<Proc>,
) -> Result<Value, Error> {
    let host = to_text(mrb, ivar_get(mrb, self_, c"@address")?)?;
    let method = to_text(mrb, ivar_get(mrb, request, c"@method")?)?;
    let path = to_text(mrb, ivar_get(mrb, request, c"@path")?)?;
    let parts = RequestParts {
        ssl: uses_ssl(mrb, self_)?,
        host: &host,
        port: port_of(mrb, self_)?,
        method: &method,
        path: &path,
        headers: headers_of(mrb, ivar_get(mrb, request, c"@header")?)?,
        body,
        response_body: response_body_permitted_p(mrb, request)?,
        timeouts: Timeouts::of(mrb, self_)?,
    };
    let Answer {
        status,
        headers,
        body: mut unread,
    } = send(mrb, &parts)?;
    let Some(block) = block else {
        let body = unread.read_body(mrb)?;
        let response = to_response(mrb, status, headers, body.as_deref())?;
        answer_uri(mrb, response, request)?;
        return Ok(response);
    };
    let response = to_response(mrb, status, headers, None)?;
    answer_uri(mrb, response, request)?;
    ivar_set(mrb, response, SENT, request)?;
    let stream = StreamingBody::new(response.object_id(), unread);
    // What the block left unread is read once it returns, so `body` answers
    // after it, as CRuby reads the rest.
    let read = block
        .call::<_, Value>(mrb, [response])
        .and_then(|_| read_body_into(mrb, response, None));
    if stream.end().is_some() {
        ivar_set(mrb, response, UNFINISHED, true.into_value(mrb))?;
    }
    read?;
    Ok(response)
}

/// A response's body open to its request's block, taken back as the block
/// returns or fails.
struct StreamingBody(i64);

impl StreamingBody {
    fn new(id: i64, unread: UnreadBody) -> Self {
        keep_streaming_body(id, unread);
        Self(id)
    }

    /// The body, unless it was read to its end.
    fn end(self) -> Option<UnreadBody> {
        take_streaming_body(self.0)
    }
}

impl Drop for StreamingBody {
    fn drop(&mut self) {
        drop(take_streaming_body(self.0));
    }
}

/// The unread body of the response `id` names, if a block still streams it.
fn take_streaming_body(id: i64) -> Option<UnreadBody> {
    STREAMING_BODIES.with_borrow_mut(|open| {
        let at = open.iter().position(|(other, _)| *other == id)?;
        Some(open.remove(at).1)
    })
}

/// Keep the unread body of the response `id` names for its block.
fn keep_streaming_body(id: i64, unread: UnreadBody) {
    STREAMING_BODIES.with_borrow_mut(|open| open.push((id, unread)));
}

/// Read `response`'s body with `read`, `None` once it was read. A read that
/// fails leaves the body for the next one, as CRuby's sets `@read` only at the
/// end; one after its request ended raises `IOError`, as CRuby's `stream_check`
/// does.
fn read_streaming_body<R>(
    mrb: &Mrb,
    response: Value,
    read: impl FnOnce(&mut UnreadBody) -> Result<R, Error>,
) -> Result<Option<R>, Error> {
    if ivar_get(mrb, response, UNFINISHED)?.to_bool() {
        return Err(errno::io_error(mrb, "attempt to read body out of block"));
    }
    let id = response.object_id();
    let Some(mut unread) = take_streaming_body(id) else {
        return Ok(None);
    };
    let answer = read(&mut unread);
    if answer.is_err() {
        keep_streaming_body(id, unread);
    }
    answer.map(Some)
}

fn method_of(method: &str) -> Method {
    match method {
        "GET" => Method::Get,
        "HEAD" => Method::Head,
        "POST" => Method::Post,
        "PUT" => Method::Put,
        "DELETE" => Method::Delete,
        "OPTIONS" => Method::Options,
        "PATCH" => Method::Patch,
        "TRACE" => Method::Trace,
        "CONNECT" => Method::Connect,
        other => Method::Other(other.to_string()),
    }
}

/// Send `parts` and answer its response's head, its body left to read. A
/// header WASI refuses raises `ArgumentError`, among them one the host frames
/// itself, such as `host` or `content-length`.
fn send(mrb: &Mrb, parts: &RequestParts<'_>) -> Result<Answer, Error> {
    collect_descriptors(mrb);
    let fields = Fields::new();
    for (name, value) in &parts.headers {
        fields
            .append(name, value)
            .map_err(|error| header_error(mrb, name, error))?;
    }
    let request = OutgoingRequest::new(fields);
    let io_error = |what: &str| errno::io_error(mrb, what);
    request
        .set_method(&method_of(parts.method))
        .map_err(|()| argument_error(mrb, "invalid HTTP method"))?;
    let scheme = if parts.ssl {
        Scheme::Https
    } else {
        Scheme::Http
    };
    request
        .set_scheme(Some(&scheme))
        .map_err(|()| io_error("invalid scheme"))?;
    request
        .set_authority(Some(&format!("{}:{}", parts.host, parts.port)))
        .map_err(|()| argument_error(mrb, "invalid host"))?;
    request
        .set_path_with_query(Some(parts.path))
        .map_err(|()| argument_error(mrb, "invalid path"))?;
    // A body the host takes at once leaves whole, framed by its length as
    // CRuby's is; a longer one streams after the request leaves, since the
    // host holds only so much of it before the server takes it.
    let out = request
        .body()
        .map_err(|()| io_error("request body taken"))?;
    let body_stream = match &parts.body {
        Some(body) => {
            let stream = out.write().map_err(|()| io_error("request body taken"))?;
            let room = stream
                .check_write()
                .map_err(|err| socket::from_stream(mrb, err, None))?;
            if usize::try_from(room).is_ok_and(|room| room >= body.len()) {
                stream
                    .write(body)
                    .map_err(|err| socket::from_stream(mrb, err, None))?;
                None
            } else {
                Some((stream, body))
            }
        }
        None => None,
    };
    let options = parts.timeouts.options();
    let (future, early_answer) = match body_stream {
        None => {
            OutgoingBody::finish(out, None).map_err(|code| to_error(mrb, parts, &code))?;
            let future =
                handle(request, Some(options)).map_err(|code| to_error(mrb, parts, &code))?;
            (future, None)
        }
        Some((stream, body)) => {
            let future =
                handle(request, Some(options)).map_err(|code| to_error(mrb, parts, &code))?;
            let early_answer = match write_within(&stream, body, parts.timeouts.write) {
                Ok(true) => {
                    drop(stream);
                    OutgoingBody::finish(out, None).map_err(|code| to_error(mrb, parts, &code))?;
                    None
                }
                Ok(false) => return Err(net_error(mrb, c"WriteTimeout", "Net::WriteTimeout")),
                // A request that ended before its body answers for itself,
                // as a refused connect is why nothing took the body.
                Err(err) => match future.get() {
                    Some(answer) => Some(answer),
                    None => return Err(socket::from_stream(mrb, err, None)),
                },
            };
            (future, early_answer)
        }
    };
    let response = match early_answer {
        Some(answer) => answer,
        None => loop {
            match future.get() {
                Some(answer) => break answer,
                None => {
                    wait_within(&future.subscribe(), None);
                }
            }
        },
    };
    let response = response
        .map_err(|()| io_error("response taken"))?
        .map_err(|code| to_error(mrb, parts, &code))?;
    let status = response.status();
    let carried = parts.response_body && carries_body(status);
    reserve(MAX_RESPONSE_HEAD);
    let headers = response.headers().entries();
    let has_header = |name: &str| {
        headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case(name))
    };
    let sized = has_header("content-length") && !has_header("transfer-encoding");
    let body = response
        .consume()
        .map_err(|()| io_error("response body taken"))?;
    let stream = body
        .stream()
        .map_err(|()| io_error("response body taken"))?;
    Ok(Answer {
        status,
        headers,
        body: UnreadBody {
            stream: Some(stream),
            body: Some(body),
            carried,
            sized,
            failure: None,
        },
    })
}

/// The room made for a response's headers, as long as the host lets a head be.
const MAX_RESPONSE_HEAD: usize = 128 * 1024;

/// Whether a response of `status` carries a body, as CRuby's `HAS_BODY`
/// answers none for 1xx, 204, 205, 304, and 305.
fn carries_body(status: u16) -> bool {
    !matches!(status, 100..=199 | 204 | 205 | 304 | 305)
}

/// The `ArgumentError` for a header `name` WASI refuses as `refused` says.
fn header_error(mrb: &Mrb, name: &str, error: HeaderError) -> Error {
    let message = match error {
        HeaderError::Forbidden => format!("header {name} cannot be set, as the host writes it"),
        HeaderError::InvalidSyntax | HeaderError::Immutable => {
            format!("header {name} is not a valid HTTP field")
        }
    };
    argument_error(mrb, &message)
}

/// What CRuby raises for a request that found no response, wrapped as its
/// `Net::HTTP#connect` wraps a failed open.
fn to_error(mrb: &Mrb, parts: &RequestParts<'_>, code: &ErrorCode) -> Error {
    let (host, port) = (parts.host, parts.port);
    let open_message =
        |detail: &str| format!("Failed to open TCP connection to {host}:{port} ({detail})");
    let connect = |name: &core::ffi::CStr| {
        let detail = errno::message_of(name, &format!("connect(2) for \"{host}\" port {port}"));
        errno::error_with_message(mrb, name, &open_message(&detail))
    };
    match code {
        ErrorCode::HttpRequestDenied => connect(c"EACCES"),
        ErrorCode::ConnectionRefused => connect(c"ECONNREFUSED"),
        ErrorCode::DestinationUnavailable => connect(c"EHOSTUNREACH"),
        ErrorCode::ConnectionLimitReached => connect(c"EAGAIN"),
        ErrorCode::DestinationNotFound | ErrorCode::DnsError(_) => {
            let (code, words) = socket::EAI_NONAME;
            socket::to_resolution_error(mrb, code, &open_message(&format!("getaddrinfo: {words}")))
        }
        ErrorCode::ConnectionTimeout => {
            net_error(mrb, c"OpenTimeout", &open_message("execution expired"))
        }
        ErrorCode::ConnectionReadTimeout => net_error(mrb, c"ReadTimeout", "Net::ReadTimeout"),
        ErrorCode::ConnectionTerminated | ErrorCode::HttpResponseIncomplete => {
            errno::eof_error(mrb)
        }
        ErrorCode::HttpProtocolError => net_error(mrb, c"HTTPBadResponse", "wrong status line"),
        ErrorCode::TlsCertificateError => ssl_error(mrb, "certificate verify failed"),
        ErrorCode::TlsProtocolError | ErrorCode::TlsAlertReceived(_) => {
            ssl_error(mrb, "SSL_connect returned=1 errno=0 state=error")
        }
        _ => errno::io_error(mrb, "the HTTP request failed"),
    }
}

/// The `OpenSSL::SSL::SSLError` CRuby raises for TLS that failed, here ended on
/// the host.
fn ssl_error(mrb: &Mrb, message: &str) -> Error {
    let class = mrb
        .module_get(c"OpenSSL")
        .and_then(|openssl| openssl.const_get::<_, RModule>(mrb, c"SSL"))
        .and_then(|ssl| ssl.const_get::<_, ExceptionClass>(mrb, c"SSLError"));
    errno::to_error(mrb, class, message)
}

fn net_error(mrb: &Mrb, name: &core::ffi::CStr, message: &str) -> Error {
    let class = mrb
        .module_get(c"Net")
        .and_then(|net| net.const_get::<_, ExceptionClass>(mrb, name));
    errno::to_error(mrb, class, message)
}

/// The reason phrase HTTP/1.1 gives `status`, as CRuby reads it from the
/// status line; WASI carries only the code.
fn reason_of(status: u16) -> &'static str {
    STATUSES
        .iter()
        .find(|(code, ..)| *code == status)
        .map_or("", |(_, _, reason)| reason)
}

/// The statuses CRuby gives a class of their own, as net-http's
/// `CODE_TO_OBJ` names them, each with the reason phrase RFC 9110 and the
/// IANA registry give it.
const STATUSES: &[(u16, &core::ffi::CStr, &str)] = &[
    (100, c"HTTPContinue", "Continue"),
    (101, c"HTTPSwitchProtocol", "Switching Protocols"),
    (102, c"HTTPProcessing", "Processing"),
    (103, c"HTTPEarlyHints", "Early Hints"),
    (200, c"HTTPOK", "OK"),
    (201, c"HTTPCreated", "Created"),
    (202, c"HTTPAccepted", "Accepted"),
    (
        203,
        c"HTTPNonAuthoritativeInformation",
        "Non-Authoritative Information",
    ),
    (204, c"HTTPNoContent", "No Content"),
    (205, c"HTTPResetContent", "Reset Content"),
    (206, c"HTTPPartialContent", "Partial Content"),
    (207, c"HTTPMultiStatus", "Multi-Status"),
    (208, c"HTTPAlreadyReported", "Already Reported"),
    (226, c"HTTPIMUsed", "IM Used"),
    (300, c"HTTPMultipleChoices", "Multiple Choices"),
    (301, c"HTTPMovedPermanently", "Moved Permanently"),
    (302, c"HTTPFound", "Found"),
    (303, c"HTTPSeeOther", "See Other"),
    (304, c"HTTPNotModified", "Not Modified"),
    (305, c"HTTPUseProxy", "Use Proxy"),
    (307, c"HTTPTemporaryRedirect", "Temporary Redirect"),
    (308, c"HTTPPermanentRedirect", "Permanent Redirect"),
    (400, c"HTTPBadRequest", "Bad Request"),
    (401, c"HTTPUnauthorized", "Unauthorized"),
    (402, c"HTTPPaymentRequired", "Payment Required"),
    (403, c"HTTPForbidden", "Forbidden"),
    (404, c"HTTPNotFound", "Not Found"),
    (405, c"HTTPMethodNotAllowed", "Method Not Allowed"),
    (406, c"HTTPNotAcceptable", "Not Acceptable"),
    (
        407,
        c"HTTPProxyAuthenticationRequired",
        "Proxy Authentication Required",
    ),
    (408, c"HTTPRequestTimeout", "Request Timeout"),
    (409, c"HTTPConflict", "Conflict"),
    (410, c"HTTPGone", "Gone"),
    (411, c"HTTPLengthRequired", "Length Required"),
    (412, c"HTTPPreconditionFailed", "Precondition Failed"),
    (413, c"HTTPPayloadTooLarge", "Content Too Large"),
    (414, c"HTTPURITooLong", "URI Too Long"),
    (415, c"HTTPUnsupportedMediaType", "Unsupported Media Type"),
    (416, c"HTTPRangeNotSatisfiable", "Range Not Satisfiable"),
    (417, c"HTTPExpectationFailed", "Expectation Failed"),
    (421, c"HTTPMisdirectedRequest", "Misdirected Request"),
    (422, c"HTTPUnprocessableEntity", "Unprocessable Content"),
    (423, c"HTTPLocked", "Locked"),
    (424, c"HTTPFailedDependency", "Failed Dependency"),
    (426, c"HTTPUpgradeRequired", "Upgrade Required"),
    (428, c"HTTPPreconditionRequired", "Precondition Required"),
    (429, c"HTTPTooManyRequests", "Too Many Requests"),
    (
        431,
        c"HTTPRequestHeaderFieldsTooLarge",
        "Request Header Fields Too Large",
    ),
    (
        451,
        c"HTTPUnavailableForLegalReasons",
        "Unavailable For Legal Reasons",
    ),
    (500, c"HTTPInternalServerError", "Internal Server Error"),
    (501, c"HTTPNotImplemented", "Not Implemented"),
    (502, c"HTTPBadGateway", "Bad Gateway"),
    (503, c"HTTPServiceUnavailable", "Service Unavailable"),
    (504, c"HTTPGatewayTimeout", "Gateway Timeout"),
    (
        505,
        c"HTTPVersionNotSupported",
        "HTTP Version Not Supported",
    ),
    (506, c"HTTPVariantAlsoNegotiates", "Variant Also Negotiates"),
    (507, c"HTTPInsufficientStorage", "Insufficient Storage"),
    (508, c"HTTPLoopDetected", "Loop Detected"),
    (510, c"HTTPNotExtended", "Not Extended"),
    (
        511,
        c"HTTPNetworkAuthenticationRequired",
        "Network Authentication Required",
    ),
];

/// The older names net-http keeps for a status class, each the same class.
const STATUS_ALIASES: &[(&core::ffi::CStr, &core::ffi::CStr)] = &[
    (c"HTTPMultipleChoice", c"HTTPMultipleChoices"),
    (c"HTTPMovedTemporarily", c"HTTPFound"),
    (c"HTTPRequestTimeOut", c"HTTPRequestTimeout"),
    (c"HTTPRequestEntityTooLarge", c"HTTPPayloadTooLarge"),
    (c"HTTPRequestURITooLong", c"HTTPURITooLong"),
    (c"HTTPRequestURITooLarge", c"HTTPURITooLong"),
    (
        c"HTTPRequestedRangeNotSatisfiable",
        c"HTTPRangeNotSatisfiable",
    ),
    (c"HTTPGatewayTimeOut", c"HTTPGatewayTimeout"),
];

/// The family class a status falls in, as `Net::HTTPSuccess` holds the 2xx.
fn family_of(status: u16) -> &'static core::ffi::CStr {
    match status {
        100..=199 => c"HTTPInformation",
        200..=299 => c"HTTPSuccess",
        300..=399 => c"HTTPRedirection",
        400..=499 => c"HTTPClientError",
        500..=599 => c"HTTPServerError",
        _ => c"HTTPUnknownResponse",
    }
}

/// The `Net::HTTPResponse` subclass a status stands for: its own, or its
/// family's.
fn response_class_of(mrb: &Mrb, status: u16) -> Result<RClass, Error> {
    let name = STATUSES
        .iter()
        .find(|(code, ..)| *code == status)
        .map_or(family_of(status), |(_, name, _)| name);
    mrb.module_get(c"Net")?.const_get(mrb, name)
}

/// A response's `@body`: the bytes read, or `nil` for none.
fn to_body(mrb: &Mrb, body: Option<&[u8]>) -> Result<Value, Error> {
    Ok(match body {
        Some(body) => str_from_read(mrb, body)?.as_value(),
        None => qnil().as_value(),
    })
}

/// The `Net::HTTPResponse` for `status` and `headers`, holding `body` once it
/// was read; one a block still streams holds none yet.
fn to_response(
    mrb: &Mrb,
    status: u16,
    headers: Vec<(String, Vec<u8>)>,
    body: Option<&[u8]>,
) -> Result<Value, Error> {
    let response: Value = response_class_of(mrb, status)?.funcall(mrb, c"new", ())?;
    let header = mrb.hash_new();
    for (name, value) in headers {
        let key = mrb.str_new(name.to_ascii_lowercase().as_bytes())?;
        let values = match header.aref::<_, Value>(mrb, key)? {
            values if values.is_nil() => {
                let values = mrb.ary_new();
                header.aset(mrb, key, values)?;
                values
            }
            values => RArray::try_convert(values, mrb)?,
        };
        values.push(mrb, mrb.str_new(&value)?.as_value())?;
    }
    ivar_set(
        mrb,
        response,
        c"@code",
        status.to_string().try_into_value(mrb)?,
    )?;
    ivar_set(
        mrb,
        response,
        c"@message",
        reason_of(status).try_into_value(mrb)?,
    )?;
    ivar_set(mrb, response, c"@header", header.as_value())?;
    ivar_set(mrb, response, c"@body", to_body(mrb, body)?)?;
    Ok(response)
}

fn response_code(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@code")
}

fn response_message(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@message")
}

/// `body`: the body, read to the end, as net-http's `body` calls `read_body`
/// with neither a `dest` nor the block it was given.
fn response_body(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    read_body_into(mrb, self_, None)
}

/// `read_body(dest = nil) { |chunk| }`: the body, read to the end, each chunk
/// of it handed to a block as it arrives, as CRuby streams it, or appended to
/// `dest`, which then stands as the body.
fn response_read_body(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let block = current_block(mrb)?;
    match dest_of(mrb, args, (0, 0), block.is_some())? {
        Some(dest) => read_body_once_to(mrb, self_, dest),
        None => read_body_into(mrb, self_, block),
    }
}

/// `read_body(dest)` as a script calls it: the body appended to `dest` once, as
/// it arrives, and `IOError` once it was read, as net-http's `@read` refuses a
/// second `dest`. With no body, `dest` stays as it was and the answer is `nil`.
fn read_body_once_to(mrb: &Mrb, response: Value, dest: Value) -> Result<Value, Error> {
    let body = read_streaming_body(mrb, response, |unread| {
        if !unread.carried {
            unread.finish();
            return Ok(qnil().as_value());
        }
        unread.each_chunk(mrb, |chunk| {
            dest.funcall::<_, _, Value>(mrb, c"<<", [chunk]).map(drop)
        })?;
        Ok(dest)
    })?;
    let Some(body) = body else {
        return Err(called_twice(mrb, response)?);
    };
    ivar_set(mrb, response, c"@body", body)?;
    Ok(body)
}

/// The `IOError` net-http raises when a read of a body already read names
/// somewhere to put it.
fn called_twice(mrb: &Mrb, response: Value) -> Result<Error, Error> {
    let class: Value = response.funcall(mrb, c"class", ())?;
    let message = format!("{}#read_body called twice", to_text(mrb, class)?);
    Ok(errno::io_error(mrb, &message))
}

/// The `dest` at `at` among `args`, the last a call takes past its
/// `required` ones, `nil` naming none; one given beside a block raises
/// `ArgumentError`, as net-http's `read_body` refuses both.
fn dest_of(
    mrb: &Mrb,
    args: &[Value],
    (at, required): (usize, usize),
    block: bool,
) -> Result<Option<Value>, Error> {
    mrb.check_arity(args.len(), required..=at + 1)?;
    let dest = args.get(at).copied().filter(|dest| !dest.is_nil());
    if dest.is_some() && block {
        return Err(argument_error(
            mrb,
            "both arg and block given for HTTP method",
        ));
    }
    Ok(dest)
}

/// The body of `response`, or each chunk of it handed to `block`. Once the
/// body is read, a block raises `IOError`, as CRuby's second `read_body` does.
fn read_body_into(mrb: &Mrb, response: Value, block: Option<Proc>) -> Result<Value, Error> {
    let body = read_streaming_body(mrb, response, |unread| {
        let Some(block) = block.filter(|_| unread.carried) else {
            return to_body(mrb, unread.read_body(mrb)?.as_deref());
        };
        unread.each_chunk(mrb, |chunk| block.call::<_, Value>(mrb, [chunk]).map(drop))?;
        Ok(qnil().as_value())
    })?;
    match body {
        Some(body) => {
            ivar_set(mrb, response, c"@body", body)?;
            Ok(body)
        }
        None if block.is_some() => Err(called_twice(mrb, response)?),
        None => ivar_get(mrb, response, c"@body"),
    }
}

/// `value`: `nil` for a success, else the error CRuby raises for the
/// response's family, carrying it as `response`.
fn response_value(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let code = to_text(mrb, ivar_get(mrb, self_, c"@code")?)?;
    let name: &core::ffi::CStr = match code.as_bytes().first() {
        Some(b'2') => return Ok(qnil().as_value()),
        Some(b'3') => c"HTTPRetriableError",
        Some(b'4') => c"HTTPClientException",
        Some(b'5') => c"HTTPFatalError",
        _ => c"HTTPError",
    };
    let message = to_text(mrb, ivar_get(mrb, self_, c"@message")?)?;
    let class: ExceptionClass = mrb.module_get(c"Net")?.const_get(mrb, name)?;
    let exception = class.new_str(mrb, mrb.str_new(format!("{code} {message:?}").as_bytes())?);
    exception.ivar_set(mrb, c"@response", self_)?;
    Err(Error::Exception(exception.as_value()))
}

/// `response` on an error `value` raised: the response it was raised for.
fn exception_response(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    self_.funcall(
        mrb,
        c"instance_variable_get",
        [Symbol::new(mrb, "@response")?.as_value()],
    )
}

/// `content_length`: the first run of digits in the `content-length` header
/// as an Integer, or `nil`, as CRuby's `slice(/\d+/)` reads it.
fn response_content_length(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let length = header_aref(mrb, self_, mrb.str_new_static(b"content-length").as_value())?;
    if length.is_nil() {
        return Ok(length);
    }
    let text = to_text(mrb, length)?;
    let digits = text
        .split(|c: char| !c.is_ascii_digit())
        .find(|run| !run.is_empty());
    match digits.map(|run| run.parse::<i64>().unwrap_or(i64::MAX)) {
        Some(length) => Ok(length.into_value(mrb)),
        None => Err(net_error(
            mrb,
            c"HTTPHeaderSyntaxError",
            "wrong Content-Length format",
        )),
    }
}

/// `inspect`: the class, the code, the message, and whether the body was
/// read, as CRuby's `#<Net::HTTPOK 200 OK readbody=true>`; a body a block
/// still streams is not read yet.
fn response_inspect(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let class = to_text(mrb, self_.funcall(mrb, c"class", ())?)?;
    let code = to_text(mrb, ivar_get(mrb, self_, c"@code")?)?;
    let message = to_text(mrb, ivar_get(mrb, self_, c"@message")?)?;
    let id = self_.object_id();
    let read = !ivar_get(mrb, self_, UNFINISHED)?.to_bool()
        && !STREAMING_BODIES.with_borrow(|open| open.iter().any(|(other, _)| *other == id));
    format!("#<{class} {code} {message} readbody={read}>").try_into_value(mrb)
}

/// `header`: the response itself, as CRuby answers it.
fn response_header(_mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(self_)
}

/// `http_version`: the HTTP/1.1 the host speaks, as WASI carries none.
fn response_http_version(mrb: &Mrb, _self: Value) -> Result<Value, Error> {
    Ok(mrb.str_new_static(b"1.1").as_value())
}

/// `code_type`: the response's own class, as CRuby's maps its code.
fn response_code_type(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    self_.funcall(mrb, c"class", ())
}

/// The longest header name and value CRuby's `initialize_http_header` takes.
const MAX_KEY_LENGTH: usize = 1024;
const MAX_FIELD_LENGTH: usize = 65536;

/// `Net::HTTP::Get.new(path, initheader = nil)` and its kin: a generic
/// request of the class's `METHOD`, `REQUEST_HAS_BODY`, and
/// `RESPONSE_HAS_BODY`, as net-http's `HTTPRequest#initialize` builds one.
fn request_initialize(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 1..=2)?;
    let path = args[0];
    let header = args.get(1).copied().unwrap_or(qnil().as_value());
    let class: RClass = self_.funcall(mrb, c"class", ())?;
    let request_has_body: Value = class.const_get(mrb, c"REQUEST_HAS_BODY")?;
    let response_has_body: Value = class.const_get(mrb, c"RESPONSE_HAS_BODY")?;
    let method = class.const_get(mrb, c"METHOD")?;
    let permits = (request_has_body.to_bool(), response_has_body.to_bool());
    initialize_request(mrb, self_, method, permits, path, header)
}

/// `Net::HTTPGenericRequest.new(m, reqbody, resbody, path, initheader = nil)`,
/// a request of any method, as net-http's.
fn generic_initialize(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 4..=5)?;
    let [method, request_has_body, response_has_body, path] = [args[0], args[1], args[2], args[3]];
    let header = args.get(4).copied().unwrap_or(qnil().as_value());
    let permits = (request_has_body.to_bool(), response_has_body.to_bool());
    initialize_request(mrb, self_, method, permits, path, header)
}

/// A request of `method` for `uri_or_path` and `header`, permitting a
/// request and a response body as `permits` says, as CRuby's
/// `HTTPGenericRequest#initialize` takes them: a path or an HTTP URI with a
/// host is required, each header value is stripped and a `nil` one skipped,
/// and `accept` and `user-agent` take CRuby's `*/*` and `Ruby` unless
/// written. The guest decodes no content, so no `accept-encoding` is added,
/// and the host frames `host`, so a URI writes none.
fn initialize_request(
    mrb: &Mrb,
    self_: Value,
    method: Value,
    permits: (bool, bool),
    uri_or_path: Value,
    header: Value,
) -> Result<Value, Error> {
    let (uri, path) = request_target(mrb, uri_or_path)?;
    ivar_set(mrb, self_, c"@method", method)?;
    let [request_has_body, response_has_body] =
        <[bool; 2]>::from(permits).map(|permit| permit.into_value(mrb));
    ivar_set(mrb, self_, c"@request_has_body", request_has_body)?;
    ivar_set(mrb, self_, c"@response_has_body", response_has_body)?;
    ivar_set(mrb, self_, c"@uri", uri)?;
    ivar_set(mrb, self_, c"@path", path.try_into_value(mrb)?)?;
    let hash = mrb.hash_new();
    ivar_set(mrb, self_, c"@header", hash.as_value())?;
    if !header.is_nil() {
        RHash::try_convert(header, mrb)?.foreach(mrb, |name: Value, value: Value| {
            initialize_field(mrb, hash, name, value)?;
            Ok(ForEach::Continue)
        })?;
    }
    for (name, default) in [("accept", "*/*"), ("user-agent", "Ruby")] {
        let key = mrb.str_new(name.as_bytes())?;
        if hash.aref::<_, Value>(mrb, key)?.is_nil() {
            let values = mrb.ary_new();
            values.push(mrb, default.try_into_value(mrb)?)?;
            hash.aset(mrb, key, values)?;
        }
    }
    Ok(qnil().as_value())
}

/// The URI a request keeps and the path it sends: a copy of an HTTP URI and
/// its `request_uri`, or no URI and the path, as CRuby's checks them.
fn request_target(mrb: &Mrb, uri_or_path: Value) -> Result<(Value, String), Error> {
    if !uri_or_path.is_kind_of(mrb, crate::uri::generic_class(mrb)?) {
        if uri_or_path.is_nil() {
            return Err(argument_error(mrb, "no HTTP request path given"));
        }
        let path = to_text(mrb, uri_or_path)?;
        if path.is_empty() {
            return Err(argument_error(mrb, "HTTP request path is empty"));
        }
        return Ok((qnil().as_value(), path));
    }
    if !uri_or_path.is_kind_of(mrb, uri_class(mrb, c"HTTP")?) {
        return Err(argument_error(mrb, "not an HTTP URI"));
    }
    let hostname: Value = uri_or_path.funcall(mrb, c"hostname", ())?;
    if hostname.is_nil() || to_text(mrb, hostname)?.is_empty() {
        return Err(argument_error(mrb, "no host component for URI"));
    }
    let path: Value = uri_or_path.funcall(mrb, c"request_uri", ())?;
    if path.is_nil() {
        return Err(argument_error(mrb, "no HTTP request path given"));
    }
    Ok((uri_or_path.funcall(mrb, c"dup", ())?, to_text(mrb, path)?))
}

/// `URI::<name>`.
fn uri_class(mrb: &Mrb, name: &core::ffi::CStr) -> Result<RClass, Error> {
    crate::uri::uri_module(mrb)?.const_get(mrb, name)
}

/// The URI `request` keeps, made to name the session `http` sends it over,
/// as CRuby's `update_uri`: its host, else the session's address, the
/// session's port, and `https` over TLS.
fn update_uri(mrb: &Mrb, request: Value, http: Value) -> Result<(), Error> {
    let uri = ivar_get(mrb, request, c"@uri")?;
    if uri.is_nil() {
        return Ok(());
    }
    let (scheme, class) = if uses_ssl(mrb, http)? {
        ("https", uri_class(mrb, c"HTTPS")?)
    } else {
        ("http", uri_class(mrb, c"HTTP")?)
    };
    let mut host: Value = uri.funcall(mrb, c"host", ())?;
    if host.is_nil() {
        host = ivar_get(mrb, http, c"@address")?;
    }
    let port: Value = http.funcall(mrb, c"port", ())?;
    if uri.is_kind_of(mrb, class) {
        uri.funcall::<_, _, Value>(mrb, c"host=", [host])?;
        uri.funcall::<_, _, Value>(mrb, c"port=", [port])?;
        return Ok(());
    }
    let nil = qnil().as_value();
    let userinfo: Value = uri.funcall(mrb, c"userinfo", ())?;
    let path: Value = uri.funcall(mrb, c"path", ())?;
    let query: Value = uri.funcall(mrb, c"query", ())?;
    let components = [
        scheme.try_into_value(mrb)?,
        userinfo,
        host,
        port,
        nil,
        path,
        nil,
        query,
        nil,
    ];
    let rebuilt: Value = class.funcall(mrb, c"new", components.as_slice())?;
    ivar_set(mrb, request, c"@uri", rebuilt)
}

/// `uri`: the URI a request was built from, or the one a response answers.
fn uri_of(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@uri")
}

/// One `initheader` entry, as CRuby's `initialize_http_header` takes it.
fn initialize_field(mrb: &Mrb, hash: RHash, name: Value, value: Value) -> Result<(), Error> {
    if value.is_nil() {
        return Ok(());
    }
    let value: Value = value.funcall(mrb, c"strip", ())?;
    let label = to_text(mrb, name.funcall(mrb, c"to_s", ())?)?;
    if label.len() > MAX_KEY_LENGTH {
        let head: String = label.chars().take(30).collect();
        let message = format!("too long ({} bytes) header: {head:?}...", label.len());
        return Err(argument_error(mrb, &message));
    }
    let bytes = obj_as_bytes(mrb, value)?;
    if bytes.len() > MAX_FIELD_LENGTH {
        let message = format!("header {label} has too long field value: {}", bytes.len());
        return Err(argument_error(mrb, &message));
    }
    if bytes.iter().any(|b| matches!(b, b'\r' | b'\n')) {
        let inspection = value.inspect(mrb);
        let message =
            format!("header {label} has field value {inspection}, this cannot include CR/LF");
        return Err(argument_error(mrb, &message));
    }
    let values = mrb.ary_new();
    values.push(mrb, value)?;
    hash.aset(mrb, to_field_key(mrb, name)?, values)
}

/// The key a header `name` is held by, as CRuby's `key.downcase.to_s`.
fn to_field_key(mrb: &Mrb, name: Value) -> Result<Value, Error> {
    name.funcall::<_, _, Value>(mrb, c"downcase", ())?
        .funcall(mrb, c"to_s", ())
}

/// `inspect`: the class and method, as CRuby's `#<Net::HTTP::Get GET>`.
fn request_inspect(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let class = to_text(mrb, self_.funcall(mrb, c"class", ())?)?;
    let method = to_text(mrb, ivar_get(mrb, self_, c"@method")?)?;
    format!("#<{class} {method}>").try_into_value(mrb)
}

fn request_method(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@method")
}

fn request_body_permitted_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(ivar_get(mrb, self_, c"@request_has_body")?.to_bool())
}

fn response_body_permitted_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    Ok(ivar_get(mrb, self_, c"@response_has_body")?.to_bool())
}

fn request_path(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@path")
}

fn request_body(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@body")
}

fn request_set_body(mrb: &Mrb, self_: Value, body: Value) -> Result<Value, Error> {
    ivar_set(mrb, self_, c"@body", body)?;
    Ok(body)
}

/// `req[name] = value` sets the header, case-insensitively, as CRuby's
/// `set_field` does: each of an Enumerable's values, or the value's `to_s`;
/// `nil` or `false` removes it.
fn request_aset(mrb: &Mrb, self_: Value, name: Value, value: Value) -> Result<Value, Error> {
    let header = RHash::try_convert(ivar_get(mrb, self_, c"@header")?, mrb)?;
    let key = to_field_key(mrb, name)?;
    if !value.to_bool() {
        header.delete::<_, Value>(mrb, key)?;
        return Ok(value);
    }
    let values = mrb.ary_new();
    append_field_value(mrb, values, value)?;
    header.aset(mrb, key, values)?;
    Ok(value)
}

/// Push `value` onto `values`, each of an Enumerable's in turn, refusing
/// CR or LF, as CRuby's `append_field_value` does. The ones being taken apart
/// are held here rather than on the guest's stack, so no depth of nesting uses
/// it up, and one that holds itself raises as CRuby's recursion does.
fn append_field_value(mrb: &Mrb, values: RArray, value: Value) -> Result<(), Error> {
    let enumerable = mrb.module_get(c"Enumerable")?.as_value();
    let mut within: Vec<(i64, LiveElements)> = Vec::new();
    let mut next = Some(value);
    loop {
        if let Some(value) = next {
            if value.funcall::<_, _, bool>(mrb, c"is_a?", [enumerable])? {
                let id = value.object_id();
                if within.iter().any(|(outer, _)| *outer == id) {
                    return Err(errno::system_stack_error(mrb));
                }
                let elements = value.funcall(mrb, c"to_a", ())?;
                within.push((id, LiveElements::new(mrb, elements)));
            } else {
                values.push(mrb, field_text_of(mrb, value)?)?;
            }
        }
        let Some((_, elements)) = within.last_mut() else {
            return Ok(());
        };
        next = elements.next();
        if next.is_none() {
            within.pop();
        }
    }
}

/// The text a header holds for `value`, refusing CR or LF.
fn field_text_of(mrb: &Mrb, value: Value) -> Result<Value, Error> {
    let text: Value = value.funcall(mrb, c"to_s", ())?;
    if obj_as_bytes(mrb, text)?
        .iter()
        .any(|b| matches!(b, b'\r' | b'\n'))
    {
        return Err(argument_error(
            mrb,
            "header field value cannot include CR/LF",
        ));
    }
    Ok(text)
}

/// `[name]`: the header's values joined, as CRuby joins them, or `nil`.
fn header_aref(mrb: &Mrb, self_: Value, name: Value) -> Result<Value, Error> {
    let header = RHash::try_convert(ivar_get(mrb, self_, c"@header")?, mrb)?;
    let key = to_field_key(mrb, name)?.try_into_value(mrb)?;
    join_values(mrb, header, key)
}

/// The values `header` holds at `key`, joined as CRuby joins them, or `nil`.
fn join_values(mrb: &Mrb, header: RHash, key: Value) -> Result<Value, Error> {
    let values = header.aref::<_, Value>(mrb, key)?;
    if values.is_nil() {
        return Ok(values);
    }
    RArray::try_convert(values, mrb)?.funcall(mrb, c"join", [mrb.str_new_static(b", ").as_value()])
}

/// `each_header { |name, value| }` over each header, its values joined as its
/// turn comes, so one the block deletes ahead is passed over; with no block,
/// what `to_enum` answers, as CRuby's does.
fn header_each(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let Some(block) = current_block(mrb)? else {
        return self_.funcall(
            mrb,
            c"to_enum",
            [Symbol::new(mrb, "each_header")?.as_value()],
        );
    };
    let header = RHash::try_convert(ivar_get(mrb, self_, c"@header")?, mrb)?;
    for name in header.keys(mrb)?.iter(mrb) {
        let joined = join_values(mrb, header, name)?;
        if !joined.is_nil() {
            block.call::<_, Value>(mrb, [name, joined])?;
        }
    }
    Ok(header.as_value())
}

/// `to_hash`: each header's name to its values.
fn header_to_hash(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let header = RHash::try_convert(ivar_get(mrb, self_, c"@header")?, mrb)?;
    Ok(header.dup(mrb).as_value())
}

/// The header hash and the lowercase key `name` stands for in it.
fn header_key_of(mrb: &Mrb, self_: Value, name: Value) -> Result<(RHash, Value), Error> {
    let header = RHash::try_convert(ivar_get(mrb, self_, c"@header")?, mrb)?;
    Ok((header, to_field_key(mrb, name)?))
}

/// `key?(name)`: whether the header is present, case-insensitively.
fn header_key_p(mrb: &Mrb, self_: Value, name: Value) -> Result<bool, Error> {
    let (header, key) = header_key_of(mrb, self_, name)?;
    Ok(!header.aref::<_, Value>(mrb, key)?.is_nil())
}

/// `delete(name)`: remove the header, answering its values, or `nil`.
fn header_delete(mrb: &Mrb, self_: Value, name: Value) -> Result<Value, Error> {
    let (header, key) = header_key_of(mrb, self_, name)?;
    header.delete(mrb, key)
}

/// `content_type`: the media type without its parameters, or `nil`, its main
/// and sub types each stripped, as CRuby's `main_type` and `sub_type` are.
fn header_content_type(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let value = header_aref(mrb, self_, mrb.str_new_static(b"content-type").as_value())?;
    if value.is_nil() {
        return Ok(value);
    }
    let value = to_text(mrb, value)?;
    let mut parts: Vec<&str> = value
        .split(';')
        .next()
        .unwrap_or_default()
        .split('/')
        .collect();
    while parts.last().is_some_and(|part| part.is_empty()) {
        parts.pop();
    }
    let main = parts.first().copied().unwrap_or_default().trim();
    match parts.get(1) {
        Some(sub) => format!("{main}/{}", sub.trim()),
        None => main.to_string(),
    }
    .try_into_value(mrb)
}

/// `content_type = type`: set the `content-type` header; `nil` raises
/// `NoMethodError`, as CRuby's `set_content_type` adds to it.
fn request_set_content_type(mrb: &Mrb, self_: Value, media: Value) -> Result<Value, Error> {
    if media.is_nil() {
        return Err(Error::new(
            mrb,
            mrb.exc_get(c"NoMethodError")?,
            "undefined method '+' for nil",
        ));
    }
    request_aset(
        mrb,
        self_,
        mrb.str_new_static(b"content-type").as_value(),
        media,
    )
}

/// `basic_auth(user, password)`: an `authorization` header of the Basic
/// scheme, as CRuby writes it, answering the header's values as CRuby's.
fn request_basic_auth(
    mrb: &Mrb,
    self_: Value,
    user: Value,
    password: Value,
) -> Result<Value, Error> {
    let mut credentials = obj_as_bytes(mrb, user)?;
    credentials.push(b':');
    credentials.extend(obj_as_bytes(mrb, password)?);
    let value = format!("Basic {}", to_base64(&credentials)).try_into_value(mrb)?;
    request_aset(
        mrb,
        self_,
        mrb.str_new_static(b"authorization").as_value(),
        value,
    )?;
    let values = mrb.ary_new();
    values.push(mrb, value)?;
    Ok(values.as_value())
}

/// `set_form_data(params, sep = "&")` and `form_data = params`: the params as
/// `application/x-www-form-urlencoded`, encoded as CRuby's
/// `URI.encode_www_form` encodes them, answering the content type as CRuby's
/// `set_form_data` does.
fn request_set_form_data(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 1..=2)?;
    let separator = match args.get(1) {
        Some(separator) => to_text(mrb, *separator)?,
        None => "&".to_string(),
    };
    let body = crate::uri::encode_www_form(mrb, args[0])?.replace('&', &separator);
    request_set_body(mrb, self_, body.try_into_value(mrb)?)?;
    let media = mrb
        .str_new_static(b"application/x-www-form-urlencoded")
        .as_value();
    request_set_content_type(mrb, self_, media)?;
    Ok(media)
}

/// `bytes` in standard Base64 with padding, as `pack("m0")` writes it.
fn to_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut base64 = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let triple = group
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, &b)| acc | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= group.len() {
                base64.push(char::from(ALPHABET[(triple >> (18 - 6 * i) & 63) as usize]));
            } else {
                base64.push('=');
            }
        }
    }
    base64
}
