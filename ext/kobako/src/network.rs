//! The Ruby face of the Network: `Kobako::Network`'s functions, which its
//! values ask where they are written, and a Sandbox's network entries as
//! contract Grants. Each entry's endpoints are
//! read from Ruby as an invocation starts, on the guest thread holding the
//! GVL, so the runtime judges them as data on any thread; its policies are
//! asked on the guest thread, re-entering Ruby as a mount's block does. A
//! `Kobako::Network::Builder` only collects what its block declares; the
//! runtime's `Builder` composes it with the object given beside it.

mod mock;

use std::sync::Arc;

use magnus::value::{Lazy, Opaque, ReprValue};
use magnus::{
    function, prelude::*, Error as MagnusError, RArray, RClass, RHash, RModule, RString, Ruby,
    Symbol, Value,
};

use kobako_runtime::grant::Grant;
use kobako_runtime::network::{
    Action, Addresses, Builder, Connection, Credential, CredentialSource, CredentialUnavailable,
    Endpoint, Entry, EntryError, HttpRule, Name, Network, Placement, Policies, Protocol, Request,
    Secret,
};
use kobako_runtime::policy::Policy;
use kobako_runtime::trace::{Key, Value as TraceValue};

pub(super) use mock::MockNet;

use super::pinned_value::PinnedValue;
use super::{escape, gvl, name_of, symbol_name_of, value_by_name};

/// A Ruby entry as one invocation reads it: its endpoints, its own
/// `resolve?`, `connect?`, and `request?` for each it plays, and its
/// credentials.
struct RubyEntry {
    endpoints: Vec<Endpoint>,
    resolve: Option<Arc<RubyPolicy>>,
    connect: Option<Arc<RubyPolicy>>,
    request: Option<Arc<RubyPolicy>>,
    credentials: Vec<Credential>,
}

impl Entry for RubyEntry {
    fn endpoints(&self) -> Vec<Endpoint> {
        self.endpoints.clone()
    }

    fn credentials(&self) -> Vec<Credential> {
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
/// the name, a `Kobako::Network::Connection`, or a
/// `Kobako::Network::Request`. A falsy answer or a raised StandardError
/// refuses, so the guest's call fails and its script goes on; anything else
/// it raises is held for the host.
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

    /// Ask the `decision` this policy judges, `resolve`, `connect`, or
    /// `request`, of what `asked` builds.
    fn ask(
        &self,
        decision: &'static str,
        asked: impl FnOnce(&Ruby) -> Result<Value, MagnusError>,
    ) -> bool {
        let entry = [
            (Key::Borrowed("decision"), TraceValue::text(decision)),
            (Key::Borrowed("method"), TraceValue::text(self.method)),
        ];
        let called = || {
            let ruby = Ruby::get().expect("Ruby handle unavailable in an entry's policy");
            let receiver: Value = ruby.get_inner(self.receiver);
            asked(&ruby)
                .and_then(|asked| receiver.funcall::<_, _, Value>(self.method, (asked,)))
                .map(|answer| answer.to_bool())
                .unwrap_or_else(|error| {
                    let _ = escape::hold(&ruby, error);
                    false
                })
        };
        gvl::callback("network:policy", &entry, called, |allowed| {
            vec![(Key::Borrowed("allowed"), TraceValue::Bool(*allowed))]
        })
        .unwrap_or(false)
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

/// A Ruby credential's `value(request)`, asked as a bound request leaves. A
/// String answers the value and `nil` sends nothing. A raised StandardError
/// refuses the request, so the guest's call fails and its script goes on;
/// anything else it raises is held for the host and refuses it too.
struct RubyCredential {
    credential: Opaque<Value>,
}

impl CredentialSource for RubyCredential {
    fn value_of(&self, request: &Request<'_>) -> Result<Option<Secret>, CredentialUnavailable> {
        let called = || {
            let ruby = Ruby::get().expect("Ruby handle unavailable in a credential's value");
            let credential: Value = ruby.get_inner(self.credential);
            let answer = to_request(&ruby, request).and_then(|request| {
                credential.funcall::<_, _, Option<RString>>("value", (request,))
            });
            answer
                .map(|value| value.map(|value| Secret::new(crate::to_bytes(value))))
                .map_err(|error| {
                    let _ = escape::hold(&ruby, error);
                    CredentialUnavailable
                })
        };
        // The exit never carries the value, only whether one came.
        gvl::callback(
            "network:credential",
            &[],
            called,
            |answered| match answered {
                Ok(value) => vec![(Key::Borrowed("sent"), TraceValue::Bool(value.is_some()))],
                Err(_) => vec![(
                    Key::Borrowed("exception"),
                    TraceValue::exception("CredentialUnavailable", ""),
                )],
            },
        )
        .unwrap_or(Err(CredentialUnavailable))
    }
}

/// Defines `Kobako::Network`, whose values ask these functions where they
/// are written, so a mistake raises there by the rules an invocation reads
/// the value with, and a value holds what those rules make of it.
pub(super) fn register(kobako: RModule) -> Result<(), MagnusError> {
    let network = kobako.define_module("Network")?;
    network.define_singleton_method("normalize_endpoint", function!(normalize_endpoint, 3))?;
    network.define_singleton_method("normalize_rule", function!(normalize_rule, 3))?;
    network.define_singleton_method("normalize_credential", function!(normalize_credential, 2))?;
    network.define_singleton_method("validate_name", function!(validate_name, 1))?;
    mock::register(network)
}

/// The endpoint at `host` and `port` with the `protocol`, `addresses`, and
/// `rules` `written` of it, as `[host, port, protocol, addresses, rules]`:
/// each one left out takes the contract's default, and `addresses` and
/// `rules` stay as written.
fn normalize_endpoint(
    ruby: &Ruby,
    host: Value,
    port: Value,
    written: RHash,
) -> Result<(RString, u16, Symbol, RArray, RArray), MagnusError> {
    let [protocol, addresses, rules] =
        ["protocol", "addresses", "rules"].map(|name| written.get(ruby.to_symbol(name)));
    let addresses = addresses.map(RArray::try_convert).transpose()?;
    let rules = rules.map(RArray::try_convert).transpose()?;
    let endpoint = build_endpoint(ruby, host, port, protocol, addresses, rules)?;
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
    let rule = build_rule(ruby, allow, method, path)?;
    Ok((rule.action == Action::Allow, rule.method, rule.path))
}

/// The rule taking `allow` on `method`, or any when `nil`, on paths `path`
/// matches, each read as a Symbol or a String.
fn build_rule(
    ruby: &Ruby,
    allow: bool,
    method: Option<Value>,
    path: Value,
) -> Result<HttpRule, MagnusError> {
    let method = method
        .map(|method| to_text(ruby, method, "a rule's method"))
        .transpose()?;
    let path = to_text(ruby, path, "a rule's path")?;
    let action = if allow { Action::Allow } else { Action::Deny };
    Ok(HttpRule::new(action, method.as_deref(), path))
}

/// The placeholder text of a credential at `placement`, as
/// `Kobako::Network::Credential.new` takes them, by the rules an invocation
/// reads them with.
fn normalize_credential(
    ruby: &Ruby,
    placement: Value,
    placeholder: Value,
) -> Result<String, MagnusError> {
    to_placement(ruby, placement)?;
    to_placeholder(ruby, placeholder)
}

/// The text a credential's `placeholder` names.
fn to_placeholder(ruby: &Ruby, placeholder: Value) -> Result<String, MagnusError> {
    to_text(ruby, placeholder, "a credential's placeholder")
}

/// Refuse an entry's name as `Sandbox#network` takes it, by the rule an
/// invocation names its Grant with.
fn validate_name(ruby: &Ruby, name: RString) -> Result<(), MagnusError> {
    Network::new(name.to_string()?, Arc::new(Builder::default()))
        .map(drop)
        .map_err(|err| MagnusError::new(ruby.exception_arg_error(), err.to_string()))
}

/// Each protocol an endpoint speaks beside the Symbol Ruby names it by.
const PROTOCOL_NAMES: [(Protocol, &str); 3] = [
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
fn to_protocol_name(ruby: &Ruby, protocol: Protocol) -> Result<Symbol, MagnusError> {
    name_of(&PROTOCOL_NAMES, &protocol)
        .map(|name| ruby.to_symbol(name))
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
        return Ok(ruby.to_symbol(name).as_value());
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

/// The credential a Ruby object answering `placement`, `placeholder`, and
/// `value` stands for, pinned while the guest may ask it for a value.
fn to_credential(
    ruby: &Ruby,
    credential: Value,
    pins: &mut Vec<PinnedValue>,
) -> Result<Credential, MagnusError> {
    let placement = to_placement(ruby, credential.funcall("placement", ())?)?;
    let placeholder = to_placeholder(ruby, credential.funcall("placeholder", ())?)?;
    pins.push(PinnedValue::new(credential));
    let source = Arc::new(RubyCredential {
        credential: Opaque::from(credential),
    });
    Ok(Credential::new(placement, placeholder, source))
}

/// Each element of the Ruby Array `values`, as `convert` reads it.
fn each_of<T>(
    values: RArray,
    mut convert: impl FnMut(Value) -> Result<T, MagnusError>,
) -> Result<Vec<T>, MagnusError> {
    (0..values.len() as isize)
        .map(|index| convert(values.entry(index)?))
        .collect()
}

/// `request` as the `Kobako::Network::Request` a Ruby policy reads.
fn to_request(ruby: &Ruby, request: &Request<'_>) -> Result<Value, MagnusError> {
    let (host, port) = request.authority;
    let names = ruby.ary_from_iter(request.header_names.iter().map(|name| ruby.str_new(name)));
    ruby.get_inner(&REQUEST).funcall(
        "new",
        (
            ruby.ary_from_iter([
                ruby.str_new(host).as_value(),
                ruby.integer_from_i64(i64::from(port)).as_value(),
            ]),
            ruby.str_new(request.method),
            ruby.str_new(request.scheme),
            ruby.str_new(request.path),
            names,
        ),
    )
}

static REQUEST: Lazy<RClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["Network", "Request"]));

static CONNECTION: Lazy<RClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["Network", "Connection"]));

static BUILDER: Lazy<RClass> =
    Lazy::new(|ruby| crate::constant_by_path(ruby, &["Network", "Builder"]));

/// `connection` as the `Kobako::Network::Connection` a Ruby policy reads.
fn to_connection(ruby: &Ruby, connection: &Connection<'_>) -> Result<Value, MagnusError> {
    let protocol = to_protocol_name(ruby, connection.protocol)?;
    ruby.get_inner(&CONNECTION).funcall(
        "new",
        (ruby.str_new(connection.host), connection.port, protocol),
    )
}

/// One invocation's network Grants, from the Sandbox's entries as
/// `[name, entry]` pairs, beside the pins keeping each entry playing a policy
/// in place while the guest may ask it; the caller holds both until the
/// invocation returns.
pub(super) fn to_grants(
    ruby: &Ruby,
    entries: RArray,
) -> Result<(Vec<Grant>, Vec<PinnedValue>), MagnusError> {
    let to_arg_error =
        |err: EntryError| MagnusError::new(ruby.exception_arg_error(), err.to_string());
    let mut grants = Vec::with_capacity(entries.len());
    let mut pins = Vec::new();
    for index in 0..entries.len() as isize {
        let pair: RArray = entries.entry(index)?;
        let name = RString::try_convert(pair.entry(0)?)?.to_string()?;
        let entry = to_entry(ruby, pair.entry(1)?, &mut pins)?;
        grants.push(Grant::Network(
            Network::new(name, entry).map_err(to_arg_error)?,
        ));
    }
    Ok((grants, pins))
}

/// The entry a Ruby object stands for. A `Kobako::Network::Builder` is the
/// object given beside it, then its own endpoints, credentials, and policy
/// blocks, composed by the runtime's `Builder`; any other object plays the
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
    let (given, endpoints, credentials, policies): (Value, RArray, RArray, RHash) =
        entry.funcall("to_native", ())?;
    let mut builder = match given.is_nil() {
        true => Builder::default(),
        false => Builder::new(to_entry(ruby, given, pins)?),
    };
    for endpoint in each_of(endpoints, |endpoint| to_endpoint(ruby, endpoint))? {
        builder.endpoint(endpoint);
    }
    for credential in each_of(credentials, |credential| {
        to_credential(ruby, credential, pins)
    })? {
        builder.credential(credential);
    }
    let blocks_of = |hook: &str| -> Result<RArray, MagnusError> {
        RArray::try_convert(policies.aref::<_, Value>(ruby.to_symbol(hook))?)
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
    let answered = |role: &str| -> Result<RArray, MagnusError> {
        match entry.respond_to(role, false)? {
            true => RArray::try_convert(entry.funcall::<_, _, Value>(role, ())?),
            false => Ok(ruby.ary_new()),
        }
    };
    let endpoints = each_of(answered("endpoints")?, |endpoint| {
        to_endpoint(ruby, endpoint)
    })?;
    let credentials = each_of(answered("credentials")?, |credential| {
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
        credentials,
    })
}

/// The endpoint a Ruby object answering `host` and `port` stands for, and
/// `protocol`, `addresses`, and `rules` where it answers them; one it leaves
/// out takes the contract's default.
fn to_endpoint(ruby: &Ruby, object: Value) -> Result<Endpoint, MagnusError> {
    let answer = |role: &str| -> Result<Option<Value>, MagnusError> {
        match object.respond_to(role, false)? {
            true => object.funcall(role, ()).map(Some),
            false => Ok(None),
        }
    };
    build_endpoint(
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
fn build_endpoint(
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
            to_addresses(address).ok_or_else(|| {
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
fn to_rule(ruby: &Ruby, rule: Value) -> Result<HttpRule, MagnusError> {
    build_rule(
        ruby,
        rule.funcall::<_, _, Value>("allow?", ())?.to_bool(),
        rule.funcall("method", ())?,
        rule.funcall("path", ())?,
    )
}

/// An address set's symbol, a CIDR as `address/prefix`, or an `IPAddr`, which
/// carries its prefix apart from its address; the runtime reads the CIDR as
/// it reads an endpoint's host.
fn to_addresses(value: Value) -> Option<Addresses> {
    if let Some(name) = symbol_name_of(value).ok()? {
        return value_by_name(&ADDRESS_SET_NAMES, &name);
    }
    let cidr = match RString::try_convert(value) {
        Ok(text) => text.to_string().ok()?,
        Err(_) if value.respond_to("prefix", false).ok()? => {
            let address: String = value.funcall("to_s", ()).ok()?;
            let prefix: u8 = value.funcall("prefix", ()).ok()?;
            format!("{address}/{prefix}")
        }
        Err(_) => return None,
    };
    Addresses::from_cidr(&cidr)
}
