//! The Ruby face of the egress rules: `Kobako::Egress`'s functions, which its
//! values ask where they are written, and a Sandbox's egress entries as
//! contract Grants. Each entry's endpoints are
//! read from Ruby as an invocation starts, on the guest thread holding the
//! GVL, so the runtime judges them as data on any thread; its policies are
//! asked on the guest thread, re-entering Ruby as a mount's block does. A
//! `Kobako::Egress::Builder` only collects what its block declares; the
//! runtime's `Builder` composes it with the object given beside it. An
//! entry's header rewrites and credentials are asked as a bound request
//! leaves, re-entering Ruby the same way.

use std::sync::Arc;

use std::sync::OnceLock;

use magnus::scan_args::{get_kwargs, scan_args};
use magnus::typed_data::DataTypeFunctions;
use magnus::value::{Lazy, Opaque, ReprValue};
use magnus::{
    Error as MagnusError, RArray, RClass, RHash, RModule, RString, Ruby, StaticSymbol, TypedData,
    Value, function, gc, method, prelude::*,
};

use kobako_runtime::dispatch::Exception;
use kobako_runtime::egress::{
    Action, Addresses, Builder, Connection, Credential, CredentialUnavailable, Egress, Endpoint,
    Entry, EntryError, HeaderEdit, HeaderRewrite, HttpRule, Name, Placement, Policies, Protocol,
    Request, RewriteError, Secret, replace,
};
use kobako_runtime::grant::Grant;
use kobako_runtime::policy::Policy;
use kobako_runtime::trace::{EXCEPTION, Key, Value as TraceValue};

use super::pinned_value::PinnedValue;
use super::{gvl, name_of, symbol_name_of, value_by_name};

/// A Ruby entry as one invocation reads it: its endpoints, its own
/// `resolve?`, `connect?`, and `request?` for each it plays, its header
/// rewrites, and its credentials.
struct RubyEntry {
    endpoints: Vec<Endpoint>,
    resolve: Option<Arc<RubyPolicy>>,
    connect: Option<Arc<RubyPolicy>>,
    request: Option<Arc<RubyPolicy>>,
    headers: Vec<Arc<dyn HeaderRewrite>>,
    credentials: Vec<Arc<dyn Credential>>,
}

impl Entry for RubyEntry {
    fn endpoints(&self) -> Vec<Endpoint> {
        self.endpoints.clone()
    }

    fn headers(&self) -> Vec<Arc<dyn HeaderRewrite>> {
        self.headers.clone()
    }

    fn credentials(&self) -> Vec<Arc<dyn Credential>> {
        self.credentials.clone()
    }

    fn policies(&self) -> Policies {
        let mut policies = Policies::default();
        if let Some(resolve) = &self.resolve {
            policies = policies.with_resolve_policy(resolve.clone());
        }
        if let Some(connect) = &self.connect {
            policies = policies.with_connect_policy(connect.clone());
        }
        if let Some(request) = &self.request {
            policies = policies.with_request_policy(request.clone());
        }
        policies
    }
}

/// A Ruby object judging one decision when sent `method`: an entry's
/// `resolve?`, `connect?`, or `request?`, or a policy block's `call`, handed
/// the name, a `Kobako::Egress::Connection`, or a
/// `Kobako::Egress::Request`. A falsy answer or a raised StandardError
/// refuses, so the guest's call fails and its script goes on; anything else
/// it raises is left pending for the host.
struct RubyPolicy {
    receiver: Opaque<Value>,
    method: &'static str,
}

impl RubyPolicy {
    fn new(receiver: Value, method: &'static str) -> Self {
        Self {
            receiver: Opaque::from(receiver),
            method,
        }
    }

    /// Ask the `hook` this policy answers, `resolve`, `connect`, or
    /// `request`, of what `argument` builds.
    fn ask(
        &self,
        hook: &'static str,
        argument: impl FnOnce(&Ruby) -> Result<Value, MagnusError>,
    ) -> bool {
        let entry = [
            (Key::Borrowed("hook"), TraceValue::text(hook)),
            (Key::Borrowed("method"), TraceValue::text(self.method)),
        ];
        gvl::ask_policy("egress:policy", &entry, |ruby| {
            let receiver: Value = ruby.get_inner(self.receiver);
            argument(ruby).and_then(|value| receiver.funcall(self.method, (value,)))
        })
    }
}

impl Policy<Name<'_>> for RubyPolicy {
    fn allows(&self, request: &Name<'_>) -> bool {
        self.ask("resolve", |ruby| Ok(ruby.str_new(request.name).as_value()))
    }
}

impl Policy<Connection<'_>> for RubyPolicy {
    fn allows(&self, request: &Connection<'_>) -> bool {
        self.ask("connect", |ruby| to_connection(ruby, request))
    }
}

impl Policy<Request<'_>> for RubyPolicy {
    fn allows(&self, request: &Request<'_>) -> bool {
        self.ask("request", |ruby| to_request(ruby, request))
    }
}

/// A Ruby header rewrite's `call(request)`, asked as a bound request
/// leaves. It answers a Hash of header names to a String to set or `nil` to
/// remove. A raised StandardError or another answer refuses the request, so
/// the guest's call fails and its script goes on; anything else it raises is
/// held for the host and refuses it too.
struct RubyHeaders {
    rewrite: Opaque<Value>,
}

impl HeaderRewrite for RubyHeaders {
    fn call(&self, request: &Request<'_>) -> Result<Vec<(String, HeaderEdit)>, RewriteError> {
        let ask = || {
            let ruby = Ruby::get().expect("Ruby handle unavailable in a header rewrite");
            let rewrite: Value = ruby.get_inner(self.rewrite);
            to_request(&ruby, request)
                .and_then(|request| rewrite.funcall::<_, _, RHash>("call", (request,)))
                .and_then(|edits| to_edits(&ruby, edits))
                .map_err(|error| gvl::set_pending_raised(&ruby, &error))
        };
        // The exit names what was written, never a value.
        gvl::reenter_as_span("egress:headers", &[], ask, |answer| match answer {
            Ok(edits) => {
                let names_of = |removed: bool| {
                    let names = edits
                        .iter()
                        .filter(|(_, edit)| (*edit == HeaderEdit::Remove) == removed)
                        .map(|(name, _)| TraceValue::text(name.as_str()))
                        .collect();
                    TraceValue::List(names)
                };
                vec![
                    (Key::Borrowed("set"), names_of(false)),
                    (Key::Borrowed("removed"), names_of(true)),
                ]
            }
            Err(exception) => exception
                .iter()
                .map(|exception| (EXCEPTION, TraceValue::from(exception)))
                .collect(),
        })
        .unwrap_or(Err(None))
        .map_err(|_| RewriteError)
    }
}

/// The edits a header rewrite's Hash answers: a String sets its header, and
/// `nil` removes it.
fn to_edits(ruby: &Ruby, edits: RHash) -> Result<Vec<(String, HeaderEdit)>, MagnusError> {
    let mut header_edits = Vec::with_capacity(edits.len());
    edits.foreach(|name: Value, value: Option<RString>| {
        let name = to_text(ruby, name, "a header's name")?;
        let edit = match value {
            Some(value) => HeaderEdit::Set(value.to_string()?),
            None => HeaderEdit::Remove,
        };
        header_edits.push((name, edit));
        Ok(magnus::r_hash::ForEach::Continue)
    })?;
    Ok(header_edits)
}

/// A Ruby credential's `call(request)`, asked as a request bound over HTTPS
/// leaves. It answers a Hash of header names to the secret String each is
/// set to, or `nil` to set none. A raised StandardError or another answer
/// refuses the request, so the guest's call fails and its script goes on;
/// anything else it raises is left pending for the host and refuses it too.
struct RubyCredential {
    credential: Opaque<Value>,
}

impl Credential for RubyCredential {
    fn call(
        &self,
        request: &Request<'_>,
    ) -> Result<Option<Vec<(String, Secret)>>, CredentialUnavailable> {
        let ask = || {
            let ruby = Ruby::get().expect("Ruby handle unavailable in a credential");
            let credential: Value = ruby.get_inner(self.credential);
            to_request(&ruby, request)
                .and_then(|request| credential.funcall::<_, _, Option<RHash>>("call", (request,)))
                .and_then(|headers| {
                    headers
                        .map(|headers| to_secrets(&ruby, headers))
                        .transpose()
                })
                .map_err(|error| gvl::set_pending_raised(&ruby, &error))
        };
        gvl::reenter_as_span("egress:credential", &[], ask, credential_exit)
            .unwrap_or(Err(None))
            .map_err(|_| CredentialUnavailable)
    }
}

/// What a `Kobako::Egress::Credential::Replace`'s block answers for `request`, asked
/// only once the runtime's own `replace` has found the placeholder once, so a
/// request carrying none never re-enters Ruby. A raised StandardError or
/// another answer refuses the request; anything else it raises is left pending
/// for the host and refuses it too.
fn ask_source(
    source: Opaque<Value>,
    request: &Request<'_>,
) -> Result<Option<Secret>, CredentialUnavailable> {
    let ask = || {
        let ruby = Ruby::get().expect("Ruby handle unavailable in a credential");
        let source: Value = ruby.get_inner(source);
        to_request(&ruby, request)
            .and_then(|request| source.funcall::<_, _, Option<RString>>("call", (request,)))
            .map(|value| value.map(|value| Secret::new(crate::to_bytes(value))))
            .map_err(|error| gvl::set_pending_raised(&ruby, &error))
    };
    gvl::reenter_as_span("egress:credential", &[], ask, credential_exit)
        .unwrap_or(Err(None))
        .map_err(|_| CredentialUnavailable)
}

/// An `egress:credential` exit: what came of the ask, and what it raised,
/// never a value.
fn credential_exit<T>(answer: &Result<Option<T>, Option<Exception>>) -> Vec<(Key, TraceValue)> {
    let result = match answer {
        Ok(Some(_)) => "injected",
        Ok(None) => "none",
        Err(_) => "failed",
    };
    let mut exit = vec![(Key::Borrowed("result"), TraceValue::text(result))];
    if let Err(Some(exception)) = answer {
        exit.push((EXCEPTION, TraceValue::from(exception)));
    }
    exit
}

/// The headers a credential's Hash answers, each set to its secret.
fn to_secrets(ruby: &Ruby, headers: RHash) -> Result<Vec<(String, Secret)>, MagnusError> {
    let mut secrets = Vec::with_capacity(headers.len());
    headers.foreach(|name: Value, value: RString| {
        secrets.push((
            to_text(ruby, name, "a header's name")?,
            Secret::new(crate::to_bytes(value)),
        ));
        Ok(magnus::r_hash::ForEach::Continue)
    })?;
    Ok(secrets)
}

/// Defines `Kobako::Egress`, whose values ask these functions where they
/// are written, so a mistake raises there by the rules an invocation reads
/// the value with, and a value holds what those rules make of it.
pub(super) fn register(ruby: &Ruby, kobako: RModule) -> Result<(), MagnusError> {
    let egress = kobako.define_module("Egress")?;
    egress.define_singleton_method("normalize_endpoint", function!(normalize_endpoint, 3))?;
    egress.define_singleton_method("normalize_rule", function!(normalize_rule, 3))?;
    egress.define_singleton_method("validate_name", function!(validate_name, 1))?;
    let credential = egress.define_class("Credential", ruby.class_object())?;
    let replace = crate::define_wrapped_subclass::<ReplaceCredential>(
        ruby, credential, "Replace", credential,
    )?;
    replace.define_alloc_func::<ReplaceCredential>();
    replace.define_method("initialize", method!(ReplaceCredential::initialize, -1))?;
    replace.define_method("call", method!(ReplaceCredential::call, 1))?;
    Ok(())
}

/// The endpoint at `host` and `port` with the `protocol`, `addresses`, and
/// `rules` `options` gives it, as `[host, port, protocol, addresses, rules]`:
/// each one left out takes the contract's default, and `addresses` and
/// `rules` stay as written.
fn normalize_endpoint(
    ruby: &Ruby,
    host: Value,
    port: Value,
    options: RHash,
) -> Result<(RString, u16, StaticSymbol, RArray, RArray), MagnusError> {
    let [protocol, addresses, rules] =
        ["protocol", "addresses", "rules"].map(|name| options.get(ruby.sym_new(name)));
    let addresses = addresses.map(RArray::try_convert).transpose()?;
    let rules = rules.map(RArray::try_convert).transpose()?;
    let endpoint = endpoint(ruby, host, port, protocol, addresses, rules)?;
    let host = ruby.str_new(&endpoint.host);
    host.freeze();
    let addresses = match addresses {
        Some(addresses) => addresses,
        None => {
            let addresses = ruby.ary_new();
            for each in &endpoint.addresses {
                addresses.push(to_addresses_name(ruby, each)?)?;
            }
            addresses.freeze();
            addresses
        }
    };
    let rules = rules.unwrap_or_else(|| {
        let rules = ruby.ary_new();
        rules.freeze();
        rules
    });
    Ok((
        host,
        endpoint.port,
        to_protocol_name(ruby, endpoint.protocol)?,
        addresses,
        rules,
    ))
}

/// The rule taking `allow` on `method`, or any when `nil`, on paths `path`
/// matches, as `[allow, method, path]`.
fn normalize_rule(
    ruby: &Ruby,
    allow: bool,
    method: Option<Value>,
    path: Value,
) -> Result<(bool, Option<String>, String), MagnusError> {
    let rule = rule(ruby, allow, method, path)?;
    Ok((rule.action == Action::Allow, rule.method, rule.path))
}

/// The rule taking `allow` on `method`, or any when `nil` or `any`, on paths
/// `path` matches, each read as a Symbol or a String, refused here when no
/// request could match it, so the mistake shows where it was written.
fn rule(
    ruby: &Ruby,
    allow: bool,
    method: Option<Value>,
    path: Value,
) -> Result<HttpRule, MagnusError> {
    let method = method
        .map(|method| to_text(ruby, method, "a rule's method"))
        .transpose()?
        .filter(|method| !method.eq_ignore_ascii_case("any"));
    let path = to_text(ruby, path, "a rule's path")?;
    let action = if allow { Action::Allow } else { Action::Deny };
    let rule = HttpRule::new(action, method.as_deref(), path);
    rule.validate()
        .map_err(|err| MagnusError::new(ruby.exception_arg_error(), err.to_string()))?;
    Ok(rule)
}

/// `Kobako::Egress::Credential::Replace`: the runtime's own `replace`, built
/// once as the Ruby object is made, and the block it asks. An entry holding
/// one whose `call` is the class's own hands the runtime this `replace`, so a
/// request is looked at without re-entering Ruby. It marks the block, which
/// nothing else keeps alive.
#[derive(Default, TypedData)]
#[magnus(
    class = "Kobako::Egress::Credential::Replace",
    free_immediately,
    size,
    mark
)]
struct ReplaceCredential {
    args: OnceLock<ReplaceArgs>,
}

/// What `Replace.new` makes of its arguments.
struct ReplaceArgs {
    placement: Placement,
    placeholder: String,
    source: Opaque<Value>,
    credential: Arc<dyn Credential>,
}

impl DataTypeFunctions for ReplaceCredential {
    fn mark(&self, marker: &gc::Marker) {
        if let Some(args) = self.args.get() {
            marker.mark(args.source);
        }
    }
}

impl ReplaceCredential {
    /// `initialize(placement, placeholder:, &source)`, by the rules an
    /// invocation reads a credential with.
    fn initialize(ruby: &Ruby, rb_self: &Self, args: &[Value]) -> Result<(), MagnusError> {
        let args = scan_args::<(Value,), (), (), (), RHash, ()>(args)?;
        let kwargs = get_kwargs::<_, (Value,), (), ()>(args.keywords, &["placeholder"], &[])?;
        let source = ruby.block_proc().map_err(|_| {
            MagnusError::new(
                ruby.exception_arg_error(),
                "a credential needs a block answering its value",
            )
        })?;
        let placement = to_placement(ruby, args.required.0)?;
        let placeholder = to_placeholder(ruby, kwargs.required.0)?;
        let source = Opaque::from(source.as_value());
        let credential = replace(
            placement.clone(),
            placeholder.clone(),
            move |request: &Request<'_>| ask_source(source, request),
        )
        .map(Arc::new)
        .map_err(|err| to_arg_error(ruby, &err))?;
        rb_self
            .args
            .set(ReplaceArgs {
                placement,
                placeholder,
                source,
                credential,
            })
            .map_err(|_| {
                MagnusError::new(
                    ruby.exception_runtime_error(),
                    "a credential is initialized once",
                )
            })
    }

    /// What `new` made, or a `RuntimeError` for an object it never set up.
    fn args(&self, ruby: &Ruby) -> Result<&ReplaceArgs, MagnusError> {
        self.args.get().ok_or_else(|| {
            MagnusError::new(
                ruby.exception_runtime_error(),
                "an uninitialized Kobako::Egress::Credential::Replace",
            )
        })
    }

    /// `call(request)`: the header the placement names, its placeholder
    /// replaced with what the block answers, or `nil` when the header
    /// carries no placeholder or the block answers `nil`. The block is
    /// asked only when the header carries the placeholder once; a header
    /// carrying it more raises `ArgumentError`, which refuses the request.
    /// What the block raises reaches the caller as raised, so a subclass's
    /// `super` is asked as any of its own calls.
    fn call(ruby: &Ruby, rb_self: &Self, request: Value) -> Result<Option<RHash>, MagnusError> {
        let args = rb_self.args(ruby)?;
        let authority: (String, u16) = (request.funcall("host", ())?, request.funcall("port", ())?);
        let [method, scheme, path] =
            ["method", "scheme", "path"].map(|name| request.funcall::<_, _, String>(name, ()));
        let (method, scheme, path) = (method?, scheme?, path?);
        let pairs = each_of(request.funcall("headers", ())?, |pair| {
            let pair = RArray::try_convert(pair)?;
            Ok((
                RString::try_convert(pair.entry(0)?)?.to_string()?,
                crate::to_bytes(RString::try_convert(pair.entry(1)?)?),
            ))
        })?;
        let headers: Vec<(&str, &[u8])> = pairs
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_slice()))
            .collect();
        let native = Request::new(
            (&authority.0, authority.1),
            &method,
            &scheme,
            &path,
            &headers,
        );
        let headers_with = |value: Vec<u8>| {
            replace(
                args.placement.clone(),
                args.placeholder.clone(),
                move |_: &Request<'_>| Ok(Some(Secret::new(value.clone()))),
            )
            .map_err(|err| to_arg_error(ruby, &err))?
            .call(&native)
            .map_err(|_| {
                MagnusError::new(
                    ruby.exception_arg_error(),
                    "a credential's header carries its placeholder more than once",
                )
            })
        };
        // The placeholder is found before the block is asked, so a request
        // carrying none, or more than one, never reaches it.
        if headers_with(Vec::new())?.is_none() {
            return Ok(None);
        }
        let source: Value = ruby.get_inner(args.source);
        let Some(value) = source.funcall::<_, _, Option<RString>>("call", (request,))? else {
            return Ok(None);
        };
        let Some(set) = headers_with(crate::to_bytes(value))? else {
            return Ok(None);
        };
        let answer = ruby.hash_new();
        for (name, secret) in set {
            answer.aset(ruby.str_new(&name), ruby.str_from_slice(secret.expose()))?;
        }
        Ok(Some(answer))
    }
}

/// The `ArgumentError` naming why an entry's part is refused.
fn to_arg_error(ruby: &Ruby, err: &EntryError) -> MagnusError {
    MagnusError::new(ruby.exception_arg_error(), err.to_string())
}

/// The text a credential's `placeholder` names.
fn to_placeholder(ruby: &Ruby, placeholder: Value) -> Result<String, MagnusError> {
    to_text(ruby, placeholder, "a credential's placeholder")
}

/// Refuse an entry's name as `Sandbox#egress` takes it, by the rule an
/// invocation names its Grant with.
fn validate_name(ruby: &Ruby, name: RString) -> Result<(), MagnusError> {
    Egress::new(name.to_string()?, Arc::new(Builder::default()))
        .map(drop)
        .map_err(|err| to_arg_error(ruby, &err))
}

/// Each protocol an endpoint speaks beside the Symbol Ruby names it by.
pub(super) const PROTOCOL_NAMES: [(Protocol, &str); 3] = [
    (Protocol::Http, "http"),
    (Protocol::Tcp, "tcp"),
    (Protocol::Udp, "udp"),
];

/// Each address set beside the Symbol Ruby names it by.
const ADDRESS_SET_NAMES: [(Addresses, &str); 3] = [
    (Addresses::Public, "public"),
    (Addresses::Private, "private"),
    (Addresses::Local, "local"),
];

/// `protocol` as the Symbol Ruby names it by.
fn to_protocol_name(ruby: &Ruby, protocol: Protocol) -> Result<StaticSymbol, MagnusError> {
    name_of(&PROTOCOL_NAMES, &protocol)
        .map(|name| ruby.sym_new(name))
        .ok_or_else(|| to_unnamed_error(ruby, protocol))
}

/// A contract value the ext gives no Ruby name.
fn to_unnamed_error(ruby: &Ruby, value: impl std::fmt::Debug) -> MagnusError {
    MagnusError::new(
        ruby.exception_runtime_error(),
        format!("{value:?} has no Ruby name"),
    )
}

/// `addresses` as an endpoint's `addresses` names it: a Symbol for a set,
/// or a CIDR String.
fn to_addresses_name(ruby: &Ruby, addresses: &Addresses) -> Result<Value, MagnusError> {
    if let Some(name) = name_of(&ADDRESS_SET_NAMES, addresses) {
        return Ok(ruby.sym_new(name).as_value());
    }
    match addresses {
        Addresses::Cidr(address, prefix) => {
            Ok(ruby.str_new(&format!("{address}/{prefix}")).as_value())
        }
        other => Err(to_unnamed_error(ruby, other)),
    }
}

/// The text `value` names as `what`: a String, or a Symbol's name, as a
/// registration's name is taken; another class raises `TypeError`.
fn to_text(ruby: &Ruby, value: Value, what: &str) -> Result<String, MagnusError> {
    if let Some(name) = symbol_name_of(value)? {
        return Ok(name);
    }
    match RString::from_value(value) {
        Some(text) => text.to_string(),
        None => Err(MagnusError::new(
            ruby.exception_type_error(),
            format!("{what} must be a Symbol or String, got {}", value.class()),
        )),
    }
}

/// The placement a credential's `placement` names: `:bearer`, `:basic`, or
/// a header's name.
fn to_placement(ruby: &Ruby, placement: Value) -> Result<Placement, MagnusError> {
    match symbol_name_of(placement)?.as_deref() {
        Some("bearer") => Ok(Placement::Bearer),
        Some("basic") => Ok(Placement::Basic),
        Some(_) => Err(MagnusError::new(
            ruby.exception_arg_error(),
            "a credential's placement must be :bearer, :basic, or a header name",
        )),
        None => Ok(Placement::Header(
            RString::try_convert(placement)?.to_string()?,
        )),
    }
}

/// The credential a Ruby object answering `call` stands for, pinned while the
/// guest may ask it. A `Kobako::Egress::Credential::Replace` whose `call` is
/// the class's own is read as the runtime's own `replace`: its placeholder is
/// looked for without re-entering Ruby, and only its block is asked, for a
/// request carrying the placeholder once. Any other object, a subclass
/// answering `call` its own way among them, is asked its `call`.
fn to_credential(
    ruby: &Ruby,
    credential: Value,
    pins: &mut Vec<PinnedValue>,
) -> Result<Arc<dyn Credential>, MagnusError> {
    pins.push(PinnedValue::new(credential));
    if let Ok(replace) = <&ReplaceCredential>::try_convert(credential) {
        let owner: Value = credential
            .funcall::<_, _, Value>("method", (ruby.to_symbol("call"),))?
            .funcall("owner", ())?;
        if owner.equal(ReplaceCredential::class(ruby))? {
            return Ok(replace.args(ruby)?.credential.clone());
        }
    }
    Ok(Arc::new(RubyCredential {
        credential: Opaque::from(credential),
    }))
}

/// The header rewrite a Ruby object answering `call` stands for, pinned while
/// the guest may ask it.
fn to_rewrite(rewrite: Value, pins: &mut Vec<PinnedValue>) -> Arc<dyn HeaderRewrite> {
    pins.push(PinnedValue::new(rewrite));
    Arc::new(RubyHeaders {
        rewrite: Opaque::from(rewrite),
    })
}

/// Each element of the Ruby Array `values`, as `convert` reads it.
fn each_of<T>(
    values: RArray,
    convert: impl FnMut(Value) -> Result<T, MagnusError>,
) -> Result<Vec<T>, MagnusError> {
    values.into_iter().map(convert).collect()
}

/// `request` as the `Kobako::Egress::Request` a Ruby policy, header
/// rewrite, or credential reads: each header a frozen `[name, value]` pair,
/// its value binary as sent, and the body a frozen binary String.
fn to_request(ruby: &Ruby, request: &Request<'_>) -> Result<Value, MagnusError> {
    let (host, port) = request.authority;
    let headers = ruby.ary_new_capa(request.headers.len());
    for (name, value) in request.headers {
        let value = ruby.str_from_slice(value);
        value.freeze();
        let pair = ruby.ary_from_iter([ruby.str_new(name).as_value(), value.as_value()]);
        pair.freeze();
        headers.push(pair)?;
    }
    headers.freeze();
    let body = request.body.map(|body| {
        let body = ruby.str_from_slice(body);
        body.freeze();
        body
    });
    ruby.get_inner(&REQUEST).funcall(
        "new",
        (
            ruby.ary_from_iter([
                ruby.str_new(host).as_value(),
                ruby.integer_from_i64(i64::from(port)).as_value(),
            ]),
            ruby.ary_from_iter([
                ruby.str_new(request.method).as_value(),
                ruby.str_new(request.scheme).as_value(),
                ruby.str_new(request.path).as_value(),
                request.query.map_or_else(
                    || ruby.qnil().as_value(),
                    |query| ruby.str_new(query).as_value(),
                ),
            ]),
            headers,
            body,
        ),
    )
}

static REQUEST: Lazy<RClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["Egress", "Request"]));

static CONNECTION: Lazy<RClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["Egress", "Connection"]));

static BUILDER: Lazy<RClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["Egress", "Builder"]));

/// `connection` as the `Kobako::Egress::Connection` a Ruby policy reads.
fn to_connection(ruby: &Ruby, connection: &Connection<'_>) -> Result<Value, MagnusError> {
    let protocol = to_protocol_name(ruby, connection.protocol)?;
    ruby.get_inner(&CONNECTION).funcall(
        "new",
        (ruby.str_new(connection.host), connection.port, protocol),
    )
}

/// One invocation's egress Grants, from the Sandbox's entries as
/// `[name, entry]` pairs, beside the pins keeping each entry playing a policy
/// in place while the guest may ask it; the caller holds both until the
/// invocation returns.
pub(super) fn to_grants(
    ruby: &Ruby,
    entries: RArray,
) -> Result<(Vec<Grant>, Vec<PinnedValue>), MagnusError> {
    let mut grants = Vec::with_capacity(entries.len());
    let mut pins = Vec::new();
    for pair in entries {
        let pair = RArray::try_convert(pair)?;
        let name = RString::try_convert(pair.entry(0)?)?.to_string()?;
        let entry = to_entry(ruby, pair.entry(1)?, &mut pins)?;
        grants.push(Grant::Egress(
            Egress::new(name, entry).map_err(|err| to_arg_error(ruby, &err))?,
        ));
    }
    Ok((grants, pins))
}

/// The entry a Ruby object stands for. A `Kobako::Egress::Builder` is the
/// object given beside it, then its own endpoints, header rewrites,
/// credentials, and policy blocks, composed by the runtime's `Builder`; any other object plays the
/// roles it answers, and one it does not answer has no opinion, so an entry
/// without endpoints reaches nothing.
fn to_entry(
    ruby: &Ruby,
    entry: Value,
    pins: &mut Vec<PinnedValue>,
) -> Result<Arc<dyn Entry>, MagnusError> {
    if !entry.is_kind_of(ruby.get_inner(&BUILDER)) {
        return to_ruby_entry(ruby, entry, pins).map(|entry| Arc::new(entry) as Arc<dyn Entry>);
    }
    let (base, endpoints, headers, credentials, policies): (Value, RArray, RArray, RArray, RHash) =
        entry.funcall("to_native", ())?;
    let mut builder = if base.is_nil() {
        Builder::default()
    } else {
        Builder::new(to_entry(ruby, base, pins)?)
    };
    for endpoint in each_of(endpoints, |endpoint| to_endpoint(ruby, endpoint))? {
        builder.endpoint(endpoint);
    }
    for rewrite in each_of(headers, |rewrite| Ok(to_rewrite(rewrite, pins)))? {
        builder.rewrite(rewrite);
    }
    for credential in each_of(credentials, |credential| {
        to_credential(ruby, credential, pins)
    })? {
        builder.credential(credential);
    }
    let blocks_of = |hook: &str| -> Result<RArray, MagnusError> {
        RArray::try_convert(policies.aref::<_, Value>(ruby.sym_new(hook))?)
    };
    for (hook, blocks) in [
        ("resolve", blocks_of("resolve")?),
        ("connect", blocks_of("connect")?),
        ("request", blocks_of("request")?),
    ] {
        for block in each_of(blocks, Ok)? {
            pins.push(PinnedValue::new(block));
            let policy = RubyPolicy::new(block, "call");
            match hook {
                "resolve" => builder.resolve_policy(policy),
                "connect" => builder.connect_policy(policy),
                _ => builder.request_policy(policy),
            };
        }
    }
    Ok(Arc::new(builder))
}

/// The entry an object other than a Builder stands for, by each role it
/// answers.
fn to_ruby_entry(
    ruby: &Ruby,
    entry: Value,
    pins: &mut Vec<PinnedValue>,
) -> Result<RubyEntry, MagnusError> {
    let answer_of = |role: &str| -> Result<RArray, MagnusError> {
        if entry.respond_to(role, false)? {
            RArray::try_convert(entry.funcall::<_, _, Value>(role, ())?)
        } else {
            Ok(ruby.ary_new())
        }
    };
    let endpoints = each_of(answer_of("endpoints")?, |endpoint| {
        to_endpoint(ruby, endpoint)
    })?;
    let headers = each_of(answer_of("headers")?, |rewrite| {
        Ok(to_rewrite(rewrite, pins))
    })?;
    let credentials = each_of(answer_of("credentials")?, |credential| {
        to_credential(ruby, credential, pins)
    })?;
    let policy_for = |hook: &'static str| -> Result<Option<Arc<RubyPolicy>>, MagnusError> {
        Ok(entry
            .respond_to(hook, false)?
            .then(|| Arc::new(RubyPolicy::new(entry, hook))))
    };
    let (resolve, connect, request) = (
        policy_for("resolve?")?,
        policy_for("connect?")?,
        policy_for("request?")?,
    );
    if resolve.is_some() || connect.is_some() || request.is_some() {
        pins.push(PinnedValue::new(entry));
    }
    Ok(RubyEntry {
        endpoints,
        resolve,
        connect,
        request,
        headers,
        credentials,
    })
}

/// The endpoint a Ruby object answering `host` and `port` stands for, and
/// `protocol`, `addresses`, and `rules` where it answers them; one it leaves
/// out takes the contract's default.
fn to_endpoint(ruby: &Ruby, object: Value) -> Result<Endpoint, MagnusError> {
    let answer = |role: &str| -> Result<Option<Value>, MagnusError> {
        if object.respond_to(role, false)? {
            object.funcall(role, ()).map(Some)
        } else {
            Ok(None)
        }
    };
    endpoint(
        ruby,
        object.funcall("host", ())?,
        object.funcall("port", ())?,
        answer("protocol")?,
        answer("addresses")?.map(RArray::try_convert).transpose()?,
        answer("rules")?.map(RArray::try_convert).transpose()?,
    )
}

/// The endpoint at `host` and `port`, speaking `protocol`, leading to
/// `addresses`, and judging by `rules` where each is given, and otherwise
/// as the contract's `Endpoint::new` makes it.
fn endpoint(
    ruby: &Ruby,
    host: Value,
    port: Value,
    protocol: Option<Value>,
    addresses: Option<RArray>,
    rules: Option<RArray>,
) -> Result<Endpoint, MagnusError> {
    let to_arg_error = |message: String| MagnusError::new(ruby.exception_arg_error(), message);
    let host = to_text(ruby, host, "an endpoint's host")?;
    let port = i64::try_convert(port)?;
    let port = u16::try_from(port).map_err(|_| {
        to_arg_error(format!(
            "an endpoint's port must be 1 to 65535, got {host}:{port}"
        ))
    })?;
    let mut endpoint = Endpoint::new(host, port).map_err(|err| to_arg_error(err.to_string()))?;
    if let Some(protocol) = protocol {
        let protocol = symbol_name_of(protocol)?
            .and_then(|name| value_by_name(&PROTOCOL_NAMES, &name))
            .ok_or_else(|| to_arg_error("protocol must be :http, :tcp, or :udp".to_string()))?;
        endpoint = endpoint.with_protocol(protocol);
    }
    if let Some(addresses) = addresses {
        let addresses = each_of(addresses, |address| {
            let addresses = match to_addresses(address) {
                Err(error) if error.is_kind_of(ruby.exception_standard_error()) => None,
                addresses => addresses?,
            };
            addresses.ok_or_else(|| {
                to_arg_error(
                    "addresses must be :public, :private, :local, a CIDR, or an IPAddr".to_string(),
                )
            })
        })?;
        endpoint = endpoint.with_addresses(addresses);
    }
    if let Some(rules) = rules {
        endpoint = endpoint.with_rules(each_of(rules, |rule| to_rule(ruby, rule))?);
    }
    Ok(endpoint)
}

/// The rule a Ruby object answering `allow?`, `method`, and `path` stands for.
fn to_rule(ruby: &Ruby, object: Value) -> Result<HttpRule, MagnusError> {
    rule(
        ruby,
        object.funcall::<_, _, Value>("allow?", ())?.to_bool(),
        object.funcall("method", ())?,
        object.funcall("path", ())?,
    )
}

/// An address set's symbol, a CIDR as `address/prefix`, or an `IPAddr`, which
/// carries its prefix apart from its address; the runtime reads the CIDR as
/// it reads an endpoint's host. `None` for any other value.
fn to_addresses(value: Value) -> Result<Option<Addresses>, MagnusError> {
    if let Some(name) = symbol_name_of(value)? {
        return Ok(value_by_name(&ADDRESS_SET_NAMES, &name));
    }
    let cidr = if let Some(text) = RString::from_value(value) {
        text.to_string()?
    } else if value.respond_to("prefix", false)? {
        let address: String = value.funcall("to_s", ())?;
        let prefix: u8 = value.funcall("prefix", ())?;
        format!("{address}/{prefix}")
    } else {
        RString::try_convert(value)?.to_string()?
    };
    Ok(Addresses::from_cidr(&cidr))
}
