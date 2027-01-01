//! `URI::Generic`, as CRuby's uri library defines it: components kept in the
//! instance variables CRuby keeps them in, each setter checking what it is
//! given, and `merge` and `route_from` following CRuby's own algorithms. A
//! method CRuby calls on `self` is sent, so a scheme class's own answers.

use std::fmt::Write as _;

use beni::prelude::*;
use beni::value::qnil;
use beni::{
    Error, Integer, IntoValue, Module, Mrb, RArray, RClass, RHash, RModule, RString, Symbol,
    TryConvert, TryIntoValue, Value,
};

use super::{
    default_parser, generic_class, inspect_of, is_escape, is_host, is_scheme, is_userinfo, send,
    text_of, uri_error,
};
use crate::convert::{bytes_of, string_bytes_of, string_value_of};
use crate::errno::{argument_error, to_error};
use crate::values::{ivar_get, ivar_set};

/// `URI::Generic::COMPONENT`.
const COMPONENT: [&str; 9] = [
    "scheme", "userinfo", "host", "port", "registry", "path", "opaque", "query", "fragment",
];

pub(super) fn init(mrb: &Mrb, uri: RModule) -> Result<RClass, Error> {
    let generic = uri.define_class(mrb, c"Generic", mrb.class_object())?;
    generic.include_module(mrb, uri)?;
    generic.const_set(mrb, c"DEFAULT_PORT", qnil())?;
    generic.const_set(mrb, c"COMPONENT", frozen_symbols(mrb, &COMPONENT)?)?;
    generic.define_singleton_method(mrb, c"default_port", beni::method!(s_default_port, 0))?;
    generic.define_singleton_method(mrb, c"component", beni::method!(s_component, 0))?;
    generic.define_singleton_method(mrb, c"build", beni::method!(s_build, 1))?;
    generic.define_singleton_method(mrb, c"build2", beni::method!(s_build2, 1))?;
    for (name, func) in [
        (c"initialize", beni::method!(initialize, -1)),
        (c"default_port", beni::method!(default_port, 0)),
        (c"component", beni::method!(component, 0)),
        (c"parser", beni::method!(parser, 0)),
        (c"scheme", beni::method!(scheme, 0)),
        (c"scheme=", beni::method!(assign_scheme, 1)),
        (c"userinfo", beni::method!(userinfo, 0)),
        (c"userinfo=", beni::method!(assign_userinfo, 1)),
        (c"user", beni::method!(user, 0)),
        (c"user=", beni::method!(assign_user, 1)),
        (c"password", beni::method!(password, 0)),
        (c"password=", beni::method!(assign_password, 1)),
        (c"decoded_user", beni::method!(decoded_user, 0)),
        (c"decoded_password", beni::method!(decoded_password, 0)),
        (c"authority", beni::method!(authority, 0)),
        (c"host", beni::method!(host, 0)),
        (c"host=", beni::method!(assign_host, 1)),
        (c"hostname", beni::method!(hostname, 0)),
        (c"hostname=", beni::method!(assign_hostname, 1)),
        (c"port", beni::method!(port, 0)),
        (c"port=", beni::method!(assign_port, 1)),
        (c"registry", beni::method!(registry, 0)),
        (c"registry=", beni::method!(refuse_registry, 1)),
        (c"path", beni::method!(path, 0)),
        (c"path=", beni::method!(assign_path, 1)),
        (c"query", beni::method!(query, 0)),
        (c"query=", beni::method!(assign_query, 1)),
        (c"opaque", beni::method!(opaque, 0)),
        (c"opaque=", beni::method!(assign_opaque, 1)),
        (c"fragment", beni::method!(fragment, 0)),
        (c"fragment=", beni::method!(assign_fragment, 1)),
        (c"hierarchical?", beni::method!(hierarchical_p, 0)),
        (c"absolute?", beni::method!(absolute_p, 0)),
        (c"absolute", beni::method!(absolute_p, 0)),
        (c"relative?", beni::method!(relative_p, 0)),
        (c"merge", beni::method!(merge, 1)),
        (c"+", beni::method!(merge, 1)),
        (c"merge!", beni::method!(merge_bang, 1)),
        (c"route_from", beni::method!(route_from, 1)),
        (c"-", beni::method!(route_from, 1)),
        (c"route_to", beni::method!(route_to, 1)),
        (c"normalize", beni::method!(normalize, 0)),
        (c"normalize!", beni::method!(normalize_bang, 0)),
        (c"to_s", beni::method!(to_s, 0)),
        (c"to_str", beni::method!(to_s, 0)),
        (c"==", beni::method!(eq, 1)),
        (c"hash", beni::method!(hash, 0)),
        (c"eql?", beni::method!(eql_p, 1)),
        (c"select", beni::method!(select, -1)),
        (c"inspect", beni::method!(inspect, 0)),
        (c"coerce", beni::method!(coerce, 1)),
        (c"set_scheme", beni::method!(set_scheme, 1)),
        (c"set_userinfo", beni::method!(set_userinfo, -1)),
        (c"set_user", beni::method!(set_user, 1)),
        (c"set_password", beni::method!(set_password, 1)),
        (c"set_host", beni::method!(set_host, 1)),
        (c"set_authority", beni::method!(set_authority, -1)),
        (c"set_port", beni::method!(set_port, 1)),
        (c"set_registry", beni::method!(refuse_registry, 1)),
        (c"set_path", beni::method!(set_path, 1)),
        (c"set_opaque", beni::method!(set_opaque, 1)),
        (c"component_ary", beni::method!(component_ary, 0)),
        (c"check_scheme", beni::method!(check_scheme, 1)),
        (c"check_userinfo", beni::method!(check_userinfo, -1)),
        (c"check_user", beni::method!(check_user, 1)),
        (c"check_password", beni::method!(check_password, -1)),
        (c"check_host", beni::method!(check_host, 1)),
        (c"check_port", beni::method!(check_port, 1)),
        (c"check_registry", beni::method!(refuse_registry, 1)),
        (c"check_path", beni::method!(check_path, 1)),
        (c"check_opaque", beni::method!(check_opaque, 1)),
        (c"replace!", beni::method!(replace_bang, 1)),
    ] {
        generic.define_method(mrb, name, func)?;
    }
    // What `initialize` and `merge` send, protected as CRuby's are.
    restrict(
        mrb,
        generic,
        c"protected",
        &[
            "set_scheme",
            "set_userinfo",
            "set_user",
            "set_password",
            "set_host",
            "set_authority",
            "set_port",
            "set_registry",
            "set_path",
            "set_opaque",
            "component_ary",
        ],
    )?;
    // What each setter checks first, private as CRuby's are.
    let private = [
        "check_scheme",
        "check_userinfo",
        "check_user",
        "check_password",
        "check_host",
        "check_port",
        "check_registry",
        "check_path",
        "check_opaque",
        "replace!",
    ];
    restrict(mrb, generic, c"private", &private)?;
    Ok(generic)
}

/// `class.visibility(*names)`, as CRuby marks a method protected or private.
pub(super) fn restrict(
    mrb: &Mrb,
    class: RClass,
    visibility: &core::ffi::CStr,
    names: &[&str],
) -> Result<(), Error> {
    let symbols = names
        .iter()
        .map(|name| Symbol::new(mrb, name).map(|symbol| symbol.as_value()))
        .collect::<Result<Vec<_>, _>>()?;
    send(mrb, class.as_value(), visibility, symbols.as_slice())?;
    Ok(())
}

/// `names` as a frozen Array of Symbols, as CRuby's `COMPONENT` lists.
pub(super) fn frozen_symbols(mrb: &Mrb, names: &[&str]) -> Result<Value, Error> {
    let symbols = mrb.ary_new();
    for name in names {
        symbols.push(mrb, Symbol::new(mrb, name)?)?;
    }
    symbols.as_value().freeze(mrb);
    Ok(symbols.as_value())
}

/// `value` as `#{value}` interpolates it.
pub(super) fn to_s_of(mrb: &Mrb, value: Value) -> Result<String, Error> {
    RString::try_convert(send(mrb, value, c"to_s", ())?, mrb)?.to_string(mrb)
}

/// Whether `a == b`, as Ruby compares them.
pub(super) fn same(mrb: &Mrb, a: Value, b: Value) -> Result<bool, Error> {
    Ok(send(mrb, a, c"==", [b])?.to_bool())
}

/// Whether `a.class == b.class`.
fn same_class(mrb: &Mrb, a: Value, b: Value) -> Result<bool, Error> {
    same(mrb, a.class(mrb).as_value(), b.class(mrb).as_value())
}

fn s_default_port(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    send(
        mrb,
        self_,
        c"const_get",
        [Symbol::new(mrb, "DEFAULT_PORT")?.as_value()],
    )
}

fn s_component(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    send(
        mrb,
        self_,
        c"const_get",
        [Symbol::new(mrb, "COMPONENT")?.as_value()],
    )
}

/// `build(args)`: a URI of this class from the nine components as an Array or
/// a Hash, each checked as its setter checks it.
pub(super) fn s_build(mrb: &Mrb, self_: Value, args: Value) -> Result<Value, Error> {
    let mut components: Vec<Value> = if let Some(array) =
        RArray::from_value(args).filter(|array| array.len() == COMPONENT.len())
    {
        array.iter(mrb).collect::<Vec<_>>()
    } else if let Some(hash) = RHash::from_value(args) {
        let mut components = Vec::with_capacity(COMPONENT.len());
        for name in COMPONENT {
            let key = Symbol::new(mrb, name)?.as_value();
            components.push(if hash.has_key(mrb, key)? {
                hash.aref(mrb, key)?
            } else {
                qnil().as_value()
            });
        }
        components
    } else {
        // `self.class.component` fails on a Class, so CRuby names
        // `Class` and Generic's components.
        let message = format!(
            "expected Array of or Hash of components of Class ({})",
            COMPONENT.join(", ")
        );
        return Err(argument_error(mrb, &message));
    };
    components.push(qnil().as_value());
    components.push(true.into_value(mrb));
    send(mrb, self_, c"new", components.as_slice())
}

/// `build2(args)`: `build`, and once a component is refused, `build` again
/// with each String escaped as CRuby's RFC 2396 parser escapes it.
fn s_build2(mrb: &Mrb, self_: Value, args: Value) -> Result<Value, Error> {
    let error = match send(mrb, self_, c"build", [args]) {
        Ok(uri) => return Ok(uri),
        Err(error) => error,
    };
    let error_class: RClass = super::uri_module(mrb)?.const_get(mrb, c"InvalidComponentError")?;
    if !error.is_kind_of(mrb, error_class) {
        return Err(error);
    }
    if let Some(array) = RArray::from_value(args) {
        let args = mrb.ary_new();
        for value in array.iter(mrb).collect::<Vec<_>>() {
            args.push(
                mrb,
                match RString::from_value(value) {
                    Some(string) => escape_rfc2396(&bytes_of(mrb, string)).try_into_value(mrb)?,
                    None => value,
                },
            )?;
        }
        return send(mrb, self_, c"build", [args.as_value()]);
    }
    if let Some(hash) = RHash::from_value(args) {
        let args = mrb.hash_new();
        for key in hash.keys(mrb)?.iter(mrb).collect::<Vec<_>>() {
            let value: Value = hash.aref(mrb, key)?;
            let value = if value.to_bool() {
                escape_rfc2396(&string_bytes_of(mrb, value)?).try_into_value(mrb)?
            } else {
                value
            };
            args.aset(mrb, key, value)?;
        }
        return send(mrb, self_, c"build", [args.as_value()]);
    }
    Ok(qnil().as_value())
}

/// `bytes` with each byte RFC 2396 leaves unreserved or reserved kept and
/// every other as `%XX`, as CRuby's `RFC2396_PARSER.escape` writes it.
fn escape_rfc2396(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            b'a'..=b'z'
            | b'A'..=b'Z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')'
            | b';'
            | b'/'
            | b'?'
            | b':'
            | b'@'
            | b'&'
            | b'='
            | b'+'
            | b'$'
            | b','
            | b'['
            | b']' => output.push(char::from(byte)),
            _ => {
                let _ = write!(output, "%{byte:02X}");
            }
        }
    }
    output
}

/// `initialize(scheme, userinfo, host, port, registry, path, opaque, query,
/// fragment, parser = DEFAULT_PARSER, arg_check = false)`: each component set
/// through its checked setter with `arg_check`, through the bare one
/// without; a registry raises, as no scheme accepts one.
pub(super) fn initialize(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 9..=11)?;
    let [
        scheme,
        userinfo,
        host,
        port,
        registry,
        path,
        opaque,
        query,
        fragment,
    ] = <[Value; 9]>::try_from(&args[..9]).expect("nine components");
    let default = default_parser(mrb)?;
    let parser = args.get(9).copied().unwrap_or(default);
    let arg_check = args.get(10).is_some_and(|check| check.to_bool());
    for name in [
        c"@scheme",
        c"@user",
        c"@password",
        c"@host",
        c"@port",
        c"@path",
        c"@query",
        c"@opaque",
        c"@fragment",
    ] {
        ivar_set(mrb, self_, name, qnil().as_value())?;
    }
    let parser = if same(mrb, parser, default)? {
        qnil().as_value()
    } else {
        parser
    };
    ivar_set(mrb, self_, c"@parser", parser)?;
    let setters: [(&core::ffi::CStr, Value); 8] = if arg_check {
        [
            (c"scheme=", scheme),
            (c"hostname=", host),
            (c"port=", port),
            (c"userinfo=", userinfo),
            (c"path=", path),
            (c"query=", query),
            (c"opaque=", opaque),
            (c"fragment=", fragment),
        ]
    } else {
        [
            (c"set_scheme", scheme),
            (c"set_host", host),
            (c"set_port", port),
            (c"set_userinfo", userinfo),
            (c"set_path", path),
            (c"query=", query),
            (c"set_opaque", opaque),
            (c"fragment=", fragment),
        ]
    };
    for (setter, value) in setters {
        send(mrb, self_, setter, [value])?;
    }
    if registry.to_bool() {
        let scheme = to_s_of(mrb, ivar_get(mrb, self_, c"@scheme")?)?;
        let registry = to_s_of(mrb, registry)?;
        let message = format!(
            "the scheme {scheme} does not accept registry part: {registry} (or bad hostname?)"
        );
        return Err(uri_error(mrb, c"InvalidURIError", &message));
    }
    let scheme = ivar_get(mrb, self_, c"@scheme")?;
    if !scheme.is_nil() {
        scheme.freeze(mrb);
    }
    if ivar_get(mrb, self_, c"@path")?.is_nil() && ivar_get(mrb, self_, c"@opaque")?.is_nil() {
        send(
            mrb,
            self_,
            c"set_path",
            [mrb.str_new_static(b"").as_value()],
        )?;
    }
    let default_port = send(mrb, self_, c"default_port", ())?;
    if default_port.to_bool() && ivar_get(mrb, self_, c"@port")?.is_nil() {
        send(mrb, self_, c"set_port", [default_port])?;
    }
    Ok(qnil().as_value())
}

fn default_port(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    send(mrb, self_.class(mrb).as_value(), c"default_port", ())
}

fn component(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    send(mrb, self_.class(mrb).as_value(), c"component", ())
}

fn parser(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let parser = ivar_get(mrb, self_, c"@parser")?;
    if parser.to_bool() {
        Ok(parser)
    } else {
        default_parser(mrb)
    }
}

fn scheme(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@scheme")
}

fn check_scheme(mrb: &Mrb, _self: Value, scheme: Value) -> Result<Value, Error> {
    if let Some(scheme) = text_of(mrb, scheme)?
        && !is_scheme(&scheme)
    {
        let message = format!("bad component(expected scheme component): {scheme}");
        return Err(uri_error(mrb, c"InvalidComponentError", &message));
    }
    Ok(true.into_value(mrb))
}

/// `set_scheme(v)`: `v` downcased.
fn set_scheme(mrb: &Mrb, self_: Value, scheme: Value) -> Result<Value, Error> {
    let scheme = if scheme.is_nil() {
        qnil().as_value()
    } else {
        send(mrb, scheme, c"downcase", ())?
    };
    ivar_set(mrb, self_, c"@scheme", scheme)?;
    Ok(scheme)
}

fn assign_scheme(mrb: &Mrb, self_: Value, scheme: Value) -> Result<Value, Error> {
    send(mrb, self_, c"check_scheme", [scheme])?;
    send(mrb, self_, c"set_scheme", [scheme])?;
    Ok(scheme)
}

/// `userinfo` split at its first `:` into user and password.
fn split_userinfo(mrb: &Mrb, userinfo: Value) -> Result<(Value, Value), Error> {
    let Some(userinfo) = text_of(mrb, userinfo)? else {
        return Ok((qnil().as_value(), qnil().as_value()));
    };
    if userinfo.is_empty() {
        return Ok((qnil().as_value(), qnil().as_value()));
    }
    Ok(match userinfo.split_once(':') {
        Some((user, password)) => (user.try_into_value(mrb)?, password.try_into_value(mrb)?),
        None => (userinfo.try_into_value(mrb)?, qnil().as_value()),
    })
}

/// `(user, password = nil)`, the user split at its first `:` with no
/// password.
fn user_and_password(mrb: &Mrb, args: &[Value]) -> Result<(Value, Value), Error> {
    mrb.check_arity(args.len(), 1..=2)?;
    match args.get(1).copied().filter(|password| !password.is_nil()) {
        Some(password) => Ok((args[0], password)),
        None => split_userinfo(mrb, args[0]),
    }
}

/// `check_userinfo(user, password = nil)`.
fn check_userinfo(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (user, password) = user_and_password(mrb, args)?;
    send(mrb, self_, c"check_user", [user])?;
    send(mrb, self_, c"check_password", [password, user])?;
    Ok(true.into_value(mrb))
}

fn check_user(mrb: &Mrb, self_: Value, user: Value) -> Result<Value, Error> {
    if ivar_get(mrb, self_, c"@opaque")?.to_bool() {
        return Err(uri_error(
            mrb,
            c"InvalidURIError",
            "cannot set user with opaque",
        ));
    }
    let Some(text) = text_of(mrb, user)? else {
        return Ok(user);
    };
    if !is_userinfo(&text) {
        let message =
            format!("bad component(expected userinfo component or user component): {text}");
        return Err(uri_error(mrb, c"InvalidComponentError", &message));
    }
    Ok(true.into_value(mrb))
}

/// `check_password(v, user = @user)`.
fn check_password(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 1..=2)?;
    let password = args[0];
    let user = match args.get(1) {
        Some(user) => *user,
        None => ivar_get(mrb, self_, c"@user")?,
    };
    if ivar_get(mrb, self_, c"@opaque")?.to_bool() {
        return Err(uri_error(
            mrb,
            c"InvalidURIError",
            "cannot set password with opaque",
        ));
    }
    let Some(text) = text_of(mrb, password)? else {
        return Ok(password);
    };
    if !user.to_bool() {
        let message = "password component depends user component";
        return Err(uri_error(mrb, c"InvalidURIError", message));
    }
    if !is_userinfo(&text) {
        return Err(uri_error(
            mrb,
            c"InvalidComponentError",
            "bad password component",
        ));
    }
    Ok(true.into_value(mrb))
}

/// `userinfo=(userinfo)`: a String, or an Array of user and password.
fn assign_userinfo(mrb: &Mrb, self_: Value, userinfo: Value) -> Result<Value, Error> {
    if userinfo.is_nil() {
        return Ok(qnil().as_value());
    }
    let parts = match RArray::from_value(userinfo) {
        Some(array) => array.iter(mrb).collect::<Vec<_>>(),
        None => vec![userinfo],
    };
    send(mrb, self_, c"check_userinfo", parts.as_slice())?;
    send(mrb, self_, c"set_userinfo", parts.as_slice())
}

fn assign_user(mrb: &Mrb, self_: Value, user: Value) -> Result<Value, Error> {
    send(mrb, self_, c"check_user", [user])?;
    send(mrb, self_, c"set_user", [user])
}

fn assign_password(mrb: &Mrb, self_: Value, password: Value) -> Result<Value, Error> {
    send(mrb, self_, c"check_password", [password])?;
    send(mrb, self_, c"set_password", [password])
}

/// `set_userinfo(user, password = nil)`.
fn set_userinfo(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (user, password) = user_and_password(mrb, args)?;
    ivar_set(mrb, self_, c"@user", user)?;
    ivar_set(mrb, self_, c"@password", password)?;
    Ok(mrb.ary_new_from_values(&[user, password])?.as_value())
}

fn set_user(mrb: &Mrb, self_: Value, user: Value) -> Result<Value, Error> {
    send(mrb, self_, c"set_userinfo", [user, qnil().as_value()])?;
    Ok(user)
}

fn set_password(mrb: &Mrb, self_: Value, password: Value) -> Result<Value, Error> {
    ivar_set(mrb, self_, c"@password", password)?;
    Ok(password)
}

fn userinfo(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let user = ivar_get(mrb, self_, c"@user")?;
    let password = ivar_get(mrb, self_, c"@password")?;
    if user.is_nil() || password.is_nil() {
        return Ok(user);
    }
    let userinfo = string_value_of(mrb, user)?.dup(mrb);
    userinfo.cat(mrb, b":")?;
    userinfo.concat(mrb, password)?;
    Ok(userinfo.as_value())
}

fn user(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@user")
}

fn password(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@password")
}

/// `authority`: user, password, host, and port, or `nil` with none of them.
fn authority(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let mut parts = Vec::with_capacity(4);
    for name in [c"@user", c"@password", c"@host", c"@port"] {
        parts.push(ivar_get(mrb, self_, name)?);
    }
    if parts.iter().any(|part| part.to_bool()) {
        Ok(mrb.ary_new_from_values(&parts)?.as_value())
    } else {
        Ok(qnil().as_value())
    }
}

fn decoded_user(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    decode_optional(mrb, ivar_get(mrb, self_, c"@user")?)
}

fn decoded_password(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    decode_optional(mrb, ivar_get(mrb, self_, c"@password")?)
}

fn decode_optional(mrb: &Mrb, component: Value) -> Result<Value, Error> {
    if component.to_bool() {
        super::decode_component(mrb, component, false)
    } else {
        Ok(qnil().as_value())
    }
}

fn host(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@host")
}

fn check_host(mrb: &Mrb, self_: Value, host: Value) -> Result<Value, Error> {
    let Some(text) = text_of(mrb, host)? else {
        return Ok(host);
    };
    if ivar_get(mrb, self_, c"@opaque")?.to_bool() {
        let message = "cannot set host with registry or opaque";
        return Err(uri_error(mrb, c"InvalidURIError", message));
    }
    if !is_host(&text) {
        let message = format!("bad component(expected host component): {text}");
        return Err(uri_error(mrb, c"InvalidComponentError", &message));
    }
    Ok(true.into_value(mrb))
}

fn set_host(mrb: &Mrb, self_: Value, host: Value) -> Result<Value, Error> {
    ivar_set(mrb, self_, c"@host", host)?;
    Ok(host)
}

/// `set_authority(user, password, host, port = nil)`: the port defaulting to
/// the scheme's.
fn set_authority(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 3..=4)?;
    let (user, password, host) = (args[0], args[1], args[2]);
    let port = args.get(3).copied().unwrap_or(qnil().as_value());
    let port = if port.to_bool() {
        port
    } else {
        send(mrb, self_, c"default_port", ())?
    };
    ivar_set(mrb, self_, c"@user", user)?;
    ivar_set(mrb, self_, c"@password", password)?;
    ivar_set(mrb, self_, c"@host", host)?;
    ivar_set(mrb, self_, c"@port", port)?;
    Ok(mrb
        .ary_new_from_values(&[user, password, host, port])?
        .as_value())
}

/// `host=(v)`: the host checked and set, and the userinfo cleared.
fn assign_host(mrb: &Mrb, self_: Value, host: Value) -> Result<Value, Error> {
    send(mrb, self_, c"check_host", [host])?;
    send(mrb, self_, c"set_host", [host])?;
    send(mrb, self_, c"set_userinfo", [qnil().as_value()])?;
    Ok(host)
}

/// `hostname`: the host, an IPv6 address without its brackets.
fn hostname(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let host = send(mrb, self_, c"host", ())?;
    match text_of(mrb, host)? {
        Some(text) if text.len() >= 2 && text.starts_with('[') && text.ends_with(']') => {
            text[1..text.len() - 1].try_into_value(mrb)
        }
        _ => Ok(host),
    }
}

/// `hostname=(v)`: an address holding `:` bracketed as IPv6, then `host=`.
fn assign_hostname(mrb: &Mrb, self_: Value, hostname: Value) -> Result<Value, Error> {
    let host = match text_of(mrb, hostname)? {
        Some(text) if !(text.starts_with('[') && text.ends_with(']')) && text.contains(':') => {
            format!("[{text}]").try_into_value(mrb)?
        }
        _ => hostname,
    };
    send(mrb, self_, c"host=", [host])?;
    Ok(hostname)
}

fn port(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@port")
}

/// Whether `text` is digits wrapped in whitespace, as CRuby's `PORT` reads it.
fn is_port(text: &str) -> bool {
    let space = |c: char| matches!(c, '\t' | '\n' | '\x0c' | '\r' | ' ');
    text.trim_matches(space).chars().all(|c| c.is_ascii_digit())
}

fn check_port(mrb: &Mrb, self_: Value, port: Value) -> Result<Value, Error> {
    if !port.to_bool() {
        return Ok(port);
    }
    if ivar_get(mrb, self_, c"@opaque")?.to_bool() {
        let message = "cannot set port with registry or opaque";
        return Err(uri_error(mrb, c"InvalidURIError", message));
    }
    if Integer::from_value(port).is_none() && !is_port(&string_value_of(mrb, port)?.to_string(mrb)?)
    {
        let text = inspect_of(mrb, port)?;
        let message = format!("bad component(expected port component): {text}");
        return Err(uri_error(mrb, c"InvalidComponentError", &message));
    }
    Ok(true.into_value(mrb))
}

/// `set_port(v)`: a String as its Integer, an empty one as `nil`.
fn set_port(mrb: &Mrb, self_: Value, port: Value) -> Result<Value, Error> {
    let port = if !port.to_bool() || Integer::from_value(port).is_some() {
        port
    } else if send(mrb, port, c"empty?", ())?.to_bool() {
        qnil().as_value()
    } else {
        send(mrb, port, c"to_i", ())?
    };
    ivar_set(mrb, self_, c"@port", port)?;
    Ok(port)
}

/// `port=(v)`: the port checked and set, and the userinfo cleared.
fn assign_port(mrb: &Mrb, self_: Value, port: Value) -> Result<Value, Error> {
    send(mrb, self_, c"check_port", [port])?;
    send(mrb, self_, c"set_port", [port])?;
    send(mrb, self_, c"set_userinfo", [qnil().as_value()])?;
    send(mrb, self_, c"port", ())
}

fn registry(_mrb: &Mrb, _self: Value) -> Result<Value, Error> {
    Ok(qnil().as_value())
}

fn refuse_registry(mrb: &Mrb, _self: Value, _registry: Value) -> Result<Value, Error> {
    Err(uri_error(mrb, c"InvalidURIError", "cannot set registry"))
}

fn path(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@path")
}

/// Whether `bytes` are each a path character, `/` included, or `%XX`, as
/// CRuby's `SEG` reads them.
fn is_segments(bytes: &[u8]) -> bool {
    let mut at = 0;
    while at < bytes.len() {
        if is_escape(&bytes[at..]) {
            at += 3;
            continue;
        }
        match bytes[at] {
            b'!'
            | b'$'
            | b'&'..=b'.'
            | b'0'..=b'9'
            | b':'
            | b';'
            | b'='
            | b'@'
            | b'A'..=b'Z'
            | b'_'
            | b'a'..=b'z'
            | b'~'
            | b'/' => at += 1,
            _ => return false,
        }
    }
    true
}

fn check_path(mrb: &Mrb, self_: Value, path: Value) -> Result<Value, Error> {
    if path.to_bool() && ivar_get(mrb, self_, c"@opaque")?.to_bool() {
        return Err(uri_error(
            mrb,
            c"InvalidURIError",
            "path conflicts with opaque",
        ));
    }
    let Some(text) = text_of(mrb, path)?.filter(|text| !text.is_empty()) else {
        return Ok(true.into_value(mrb));
    };
    let absolute = text.starts_with('/') && is_segments(text.as_bytes());
    let scheme = text_of(mrb, ivar_get(mrb, self_, c"@scheme")?)?;
    if scheme.is_some_and(|scheme| scheme != "ftp") {
        if !absolute {
            let message = format!("bad component(expected absolute path component): {text}");
            return Err(uri_error(mrb, c"InvalidComponentError", &message));
        }
    } else if !absolute && !is_segments(text.as_bytes()) {
        let message = format!("bad component(expected relative path component): {text}");
        return Err(uri_error(mrb, c"InvalidComponentError", &message));
    }
    Ok(true.into_value(mrb))
}

fn set_path(mrb: &Mrb, self_: Value, path: Value) -> Result<Value, Error> {
    ivar_set(mrb, self_, c"@path", path)?;
    Ok(path)
}

fn assign_path(mrb: &Mrb, self_: Value, path: Value) -> Result<Value, Error> {
    send(mrb, self_, c"check_path", [path])?;
    send(mrb, self_, c"set_path", [path])?;
    Ok(path)
}

fn query(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@query")
}

/// `query=(v)`: tabs and line breaks dropped, a `%` two non-hex characters
/// follow raising, and each character a query may not hold escaped, as
/// CRuby's.
fn assign_query(mrb: &Mrb, self_: Value, query: Value) -> Result<Value, Error> {
    if query.is_nil() {
        ivar_set(mrb, self_, c"@query", query)?;
        return Ok(query);
    }
    if ivar_get(mrb, self_, c"@opaque")?.to_bool() {
        return Err(uri_error(
            mrb,
            c"InvalidURIError",
            "query conflicts with opaque",
        ));
    }
    let bytes = strip_line_breaks(mrb, query)?;
    let bad = (0..bytes.len()).find(|&at| {
        bytes[at] == b'%'
            && bytes.len() >= at + 3
            && !bytes[at + 1].is_ascii_hexdigit()
            && !bytes[at + 2].is_ascii_hexdigit()
    });
    if let Some(at) = bad {
        let escape = String::from_utf8_lossy(&bytes[at..at + 3]).into_owned();
        let message = format!("invalid percent escape: {escape}");
        return Err(uri_error(mrb, c"InvalidURIError", &message));
    }
    let value = escape_except(
        &bytes,
        |byte| matches!(byte, b'!' | b'$'..=b'&' | b'('..=b';' | b'=' | b'?'..=b'_' | b'a'..=b'~'),
    )
    .try_into_value(mrb)?;
    ivar_set(mrb, self_, c"@query", value)?;
    Ok(query)
}

/// `value`'s bytes through `to_str`, tabs and line breaks dropped.
fn strip_line_breaks(mrb: &Mrb, value: Value) -> Result<Vec<u8>, Error> {
    let mut bytes = string_bytes_of(mrb, value)?;
    bytes.retain(|byte| !matches!(byte, b'\t' | b'\r' | b'\n'));
    Ok(bytes)
}

/// `bytes` with each `%XX` and each byte `keeps` takes kept, every other as
/// `%XX`.
fn escape_except(bytes: &[u8], keeps: impl Fn(u8) -> bool) -> String {
    let mut output = String::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if is_escape(&bytes[at..]) {
            output.push_str(core::str::from_utf8(&bytes[at..at + 3]).expect("ASCII"));
            at += 3;
            continue;
        }
        if keeps(bytes[at]) {
            output.push(char::from(bytes[at]));
        } else {
            let _ = write!(output, "%{:02X}", bytes[at]);
        }
        at += 1;
    }
    output
}

fn opaque(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@opaque")
}

fn check_opaque(mrb: &Mrb, self_: Value, opaque: Value) -> Result<Value, Error> {
    if !opaque.to_bool() {
        return Ok(opaque);
    }
    for name in [c"@host", c"@port", c"@user", c"@path"] {
        if ivar_get(mrb, self_, name)?.to_bool() {
            let message = "cannot set opaque with host, port, userinfo or path";
            return Err(uri_error(mrb, c"InvalidURIError", message));
        }
    }
    let bytes = string_bytes_of(mrb, opaque)?;
    // `\A(?:[^/].*)?\z`: any first character but `/`, then no line break.
    if bytes.first() == Some(&b'/') || bytes.iter().skip(1).any(|&byte| byte == b'\n') {
        let text = String::from_utf8_lossy(&bytes);
        let message = format!("bad component(expected opaque component): {text}");
        return Err(uri_error(mrb, c"InvalidComponentError", &message));
    }
    Ok(true.into_value(mrb))
}

fn set_opaque(mrb: &Mrb, self_: Value, opaque: Value) -> Result<Value, Error> {
    ivar_set(mrb, self_, c"@opaque", opaque)?;
    Ok(opaque)
}

fn assign_opaque(mrb: &Mrb, self_: Value, opaque: Value) -> Result<Value, Error> {
    send(mrb, self_, c"check_opaque", [opaque])?;
    send(mrb, self_, c"set_opaque", [opaque])?;
    Ok(opaque)
}

fn fragment(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    ivar_get(mrb, self_, c"@fragment")
}

/// `fragment=(v)`: tabs and line breaks dropped, each byte past printable
/// ASCII escaped, as CRuby's.
fn assign_fragment(mrb: &Mrb, self_: Value, fragment: Value) -> Result<Value, Error> {
    if fragment.is_nil() {
        ivar_set(mrb, self_, c"@fragment", fragment)?;
        return Ok(fragment);
    }
    let bytes = strip_line_breaks(mrb, fragment)?;
    let value = escape_except(&bytes, |byte| (b'!'..=b'~').contains(&byte)).try_into_value(mrb)?;
    ivar_set(mrb, self_, c"@fragment", value)?;
    Ok(fragment)
}

fn hierarchical_p(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(ivar_get(mrb, self_, c"@path")?.to_bool().into_value(mrb))
}

fn absolute_p(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(ivar_get(mrb, self_, c"@scheme")?.to_bool().into_value(mrb))
}

fn relative_p(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok((!send(mrb, self_, c"absolute?", ())?.to_bool()).into_value(mrb))
}

/// `path`'s segments as `split("/", -1)` cuts them: none for an empty path.
fn split_path(path: &str) -> Vec<String> {
    if path.is_empty() {
        return Vec::new();
    }
    path.split('/').map(str::to_string).collect()
}

/// `base` and `rel` merged as CRuby's `merge_path` merges them: `rel`'s
/// segments, `.` and `..` resolved, after `base`'s directory.
fn merge_path(base: &str, rel: &str) -> String {
    let mut base_path = split_path(base);
    let mut rel_path = split_path(rel);
    if base_path.last().is_some_and(|last| last == "..") {
        base_path.push(String::new());
    }
    // `slice!(i - 1, 2)`: from the end when `..` leads, as Ruby counts -1.
    while let Some(at) = base_path.iter().position(|segment| segment == "..") {
        let from = at.checked_sub(1).unwrap_or(base_path.len() - 1);
        base_path.drain(from..(from + 2).min(base_path.len()));
    }
    if rel_path.first().is_some_and(|first| first.is_empty()) {
        base_path.clear();
        rel_path.remove(0);
    }
    if rel_path
        .last()
        .is_some_and(|last| last == "." || last == "..")
    {
        rel_path.push(String::new());
    }
    rel_path.retain(|segment| segment != ".");
    let mut tmp: Vec<String> = Vec::new();
    for segment in rel_path {
        if segment == ".." && !(tmp.is_empty() || tmp.last().is_some_and(|last| last == "..")) {
            tmp.pop();
        } else {
            tmp.push(segment);
        }
    }
    let mut add_trailer_slash = !tmp.is_empty();
    if base_path.is_empty() {
        base_path = vec![String::new()];
    } else if add_trailer_slash {
        base_path.pop();
    }
    let mut rest = tmp.into_iter();
    while let Some(segment) = rest.next() {
        if segment == ".." {
            if base_path.len() > 1 {
                base_path.pop();
            }
        } else {
            base_path.push(segment);
            base_path.extend(rest.by_ref());
            add_trailer_slash = false;
            break;
        }
    }
    if add_trailer_slash {
        base_path.push(String::new());
    }
    base_path.join("/")
}

/// `merge(oth)`: `oth` resolved against this URI, as CRuby's `merge`.
pub(super) fn merge(mrb: &Mrb, self_: Value, oth: Value) -> Result<Value, Error> {
    let parser = send(mrb, self_, c"parser", ())?;
    let rel = send(mrb, parser, c"convert_to_uri", [oth])?;
    if send(mrb, rel, c"absolute?", ())?.to_bool() {
        return Ok(rel);
    }
    if !send(mrb, self_, c"absolute?", ())?.to_bool() {
        return Err(uri_error(mrb, c"BadURIError", "both URI are relative"));
    }
    let base = send(mrb, self_, c"dup", ())?;
    let authority = send(mrb, rel, c"authority", ())?;
    let rel_path = send(mrb, rel, c"path", ())?;
    let rel_query = send(mrb, rel, c"query", ())?;
    let rel_fragment = send(mrb, rel, c"fragment", ())?;
    let path_empty = rel_path.is_nil() || send(mrb, rel_path, c"empty?", ())?.to_bool();
    if path_empty && !authority.to_bool() && !rel_query.to_bool() {
        if rel_fragment.to_bool() {
            send(mrb, base, c"fragment=", [rel_fragment])?;
        }
        return Ok(base);
    }
    send(mrb, base, c"query=", [qnil().as_value()])?;
    send(mrb, base, c"fragment=", [qnil().as_value()])?;
    let base_path = send(mrb, base, c"path", ())?;
    if authority.to_bool() {
        let parts = match RArray::from_value(authority) {
            Some(array) => array.iter(mrb).collect::<Vec<_>>(),
            None => vec![authority],
        };
        send(mrb, base, c"set_authority", parts.as_slice())?;
        send(mrb, base, c"set_path", [rel_path])?;
    } else if base_path.to_bool() && rel_path.to_bool() {
        let path = merge_path(
            &string_value_of(mrb, base_path)?.to_string(mrb)?,
            &string_value_of(mrb, rel_path)?.to_string(mrb)?,
        );
        send(mrb, base, c"set_path", [path.try_into_value(mrb)?])?;
    }
    if rel_query.to_bool() {
        send(mrb, base, c"query=", [rel_query])?;
    }
    if rel_fragment.to_bool() {
        send(mrb, base, c"fragment=", [rel_fragment])?;
    }
    Ok(base)
}

/// `merge!(oth)`: `self` replaced by the merge, `nil` when nothing changed.
fn merge_bang(mrb: &Mrb, self_: Value, oth: Value) -> Result<Value, Error> {
    let uri = send(mrb, self_, c"merge", [oth])?;
    if same(mrb, self_, uri)? {
        return Ok(qnil().as_value());
    }
    send(mrb, self_, c"replace!", [uri])?;
    Ok(self_)
}

/// `replace!(oth)`: each of `oth`'s components set through its setter.
fn replace_bang(mrb: &Mrb, self_: Value, oth: Value) -> Result<Value, Error> {
    let class = self_.class(mrb).as_value();
    if !same(mrb, oth.class(mrb).as_value(), class)? {
        let message = format!("expected {} object", to_s_of(mrb, class)?);
        return Err(argument_error(mrb, &message));
    }
    let names = RArray::try_convert(send(mrb, self_, c"component", ())?, mrb)?;
    let mut last = qnil().as_value();
    for name in names.iter(mrb).collect::<Vec<_>>() {
        let name = Symbol::try_convert(name, mrb)?.name(mrb)?;
        let value = send(mrb, oth, c"__send__", [Symbol::new(mrb, &name)?.as_value()])?;
        let setter = Symbol::new(mrb, format!("{name}="))?.as_value();
        last = send(mrb, self_, c"__send__", [setter, value])?;
    }
    Ok(last)
}

/// The path from `src` to `dst`, as CRuby's `route_from_path` writes it.
fn route_from_path(src: &str, dst: &str) -> String {
    if dst == src {
        return String::new();
    }
    if dst
        .split('/')
        .any(|segment| segment == "." || segment == "..")
    {
        return dst.to_string();
    }
    let mut src_path = scan_segments(src, false);
    let mut dst_path = scan_segments(dst, true);
    while !dst_path.is_empty() && src_path.first() == dst_path.first() {
        src_path.remove(0);
        dst_path.remove(0);
    }
    let tmp = dst_path.concat();
    if src_path.is_empty() {
        if tmp.is_empty() {
            return "./".to_string();
        }
        if dst_path[0].contains(':') {
            return format!("./{tmp}");
        }
        return tmp;
    }
    format!("{}{tmp}", "../".repeat(src_path.len()))
}

/// `path` as `scan(%r{[^/]*/})` cuts it, each segment with its `/`; with
/// `last`, as `scan(%r{[^/]*/?})` cuts it, the text past the last `/` and an
/// empty match at the end included.
fn scan_segments(path: &str, last: bool) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut rest = path;
    while let Some(at) = rest.find('/') {
        segments.push(&rest[..=at]);
        rest = &rest[at + 1..];
    }
    if last {
        if !rest.is_empty() {
            segments.push(rest);
        }
        segments.push("");
    }
    segments
}

/// `route_from(oth)`: the relative URI that leads from `oth` to this one.
fn route_from(mrb: &Mrb, self_: Value, oth: Value) -> Result<Value, Error> {
    let (oth, rel) = route_from0(mrb, self_, oth)?;
    if same(mrb, oth, rel)? {
        return Ok(rel);
    }
    let oth_path = string_value_of(mrb, send(mrb, oth, c"path", ())?)?.to_string(mrb)?;
    let path = string_value_of(mrb, send(mrb, self_, c"path", ())?)?.to_string(mrb)?;
    let rel_path = route_from_path(&oth_path, &path);
    send(
        mrb,
        rel,
        c"set_path",
        [rel_path.as_str().try_into_value(mrb)?],
    )?;
    if rel_path == "./" && send(mrb, self_, c"query", ())?.to_bool() {
        send(mrb, rel, c"set_path", [mrb.str_new_static(b"").as_value()])?;
    }
    Ok(rel)
}

/// The URI `route_from` routes from and the relative one it builds, as
/// CRuby's `route_from0` answers them.
fn route_from0(mrb: &Mrb, self_: Value, oth: Value) -> Result<(Value, Value), Error> {
    let parser = send(mrb, self_, c"parser", ())?;
    let oth = send(mrb, parser, c"convert_to_uri", [oth])?;
    for uri in [self_, oth] {
        if send(mrb, uri, c"relative?", ())?.to_bool() {
            let message = format!("relative URI: {}", to_s_of(mrb, uri)?);
            return Err(uri_error(mrb, c"BadURIError", &message));
        }
    }
    let read = |uri: Value, name: &core::ffi::CStr| send(mrb, uri, name, ());
    if !same(mrb, read(self_, c"scheme")?, read(oth, c"scheme")?)? {
        return Ok((self_, read(self_, c"dup")?));
    }
    let userinfo = read(self_, c"userinfo")?;
    let components = [
        qnil().as_value(),
        userinfo,
        read(self_, c"host")?,
        read(self_, c"port")?,
        qnil().as_value(),
        read(self_, c"path")?,
        read(self_, c"opaque")?,
        read(self_, c"query")?,
        read(self_, c"fragment")?,
        parser,
    ];
    let rel = send(
        mrb,
        generic_class(mrb)?.as_value(),
        c"new",
        components.as_slice(),
    )?;
    let host_of = |uri: Value| -> Result<String, Error> {
        Ok(to_s_of(mrb, read(uri, c"host")?)?.to_ascii_lowercase())
    };
    let differs = !same(mrb, read(rel, c"userinfo")?, read(oth, c"userinfo")?)?
        || host_of(rel)? != host_of(oth)?
        || !same(mrb, read(rel, c"port")?, read(oth, c"port")?)?;
    if differs {
        if userinfo.is_nil() && read(self_, c"host")?.is_nil() {
            return Ok((self_, read(self_, c"dup")?));
        }
        if same(mrb, read(rel, c"port")?, read(oth, c"default_port")?)? {
            send(mrb, rel, c"set_port", [qnil().as_value()])?;
        }
        return Ok((rel, rel));
    }
    for setter in [c"set_userinfo", c"set_host", c"set_port"] {
        send(mrb, rel, setter, [qnil().as_value()])?;
    }
    let same_query = || same(mrb, read(rel, c"query")?, read(oth, c"query")?);
    let rel_path = read(rel, c"path")?;
    if rel_path.to_bool() && same(mrb, rel_path, read(oth, c"path")?)? {
        send(mrb, rel, c"set_path", [mrb.str_new_static(b"").as_value()])?;
        if same_query()? {
            send(mrb, rel, c"query=", [qnil().as_value()])?;
        }
        return Ok((rel, rel));
    }
    let rel_opaque = read(rel, c"opaque")?;
    if rel_opaque.to_bool() && same(mrb, rel_opaque, read(oth, c"opaque")?)? {
        send(
            mrb,
            rel,
            c"set_opaque",
            [mrb.str_new_static(b"").as_value()],
        )?;
        if same_query()? {
            send(mrb, rel, c"query=", [qnil().as_value()])?;
        }
        return Ok((rel, rel));
    }
    Ok((oth, rel))
}

fn route_to(mrb: &Mrb, self_: Value, oth: Value) -> Result<Value, Error> {
    let parser = send(mrb, self_, c"parser", ())?;
    let oth = send(mrb, parser, c"convert_to_uri", [oth])?;
    send(mrb, oth, c"route_from", [self_])
}

fn normalize(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let uri = send(mrb, self_, c"dup", ())?;
    send(mrb, uri, c"normalize!", ())?;
    Ok(uri)
}

/// `normalize!`: an empty path as `/`, the scheme and host downcased.
fn normalize_bang(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let path = send(mrb, self_, c"path", ())?;
    if path.to_bool() && send(mrb, path, c"empty?", ())?.to_bool() {
        send(
            mrb,
            self_,
            c"set_path",
            [mrb.str_new_static(b"/").as_value()],
        )?;
    }
    let mut last = qnil().as_value();
    for (reader, writer) in [(c"scheme", c"set_scheme"), (c"host", c"set_host")] {
        last = qnil().as_value();
        let value = send(mrb, self_, reader, ())?;
        if !value.to_bool() {
            continue;
        }
        let lower = send(mrb, value, c"downcase", ())?;
        if !same(mrb, value, lower)? {
            last = send(mrb, self_, writer, [lower])?;
        }
    }
    Ok(last)
}

/// `to_s`: the components written back, as CRuby's.
pub(super) fn to_s(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let scheme = text_of(mrb, ivar_get(mrb, self_, c"@scheme")?)?;
    let mut uri = String::new();
    if let Some(scheme) = &scheme {
        uri.push_str(scheme);
        uri.push(':');
    }
    if let Some(opaque) = text_of(mrb, ivar_get(mrb, self_, c"@opaque")?)? {
        uri.push_str(&opaque);
    } else {
        let host = text_of(mrb, ivar_get(mrb, self_, c"@host")?)?;
        if host.is_some() || matches!(scheme.as_deref(), Some("file" | "postgres")) {
            uri.push_str("//");
        }
        if let Some(userinfo) = text_of(mrb, send(mrb, self_, c"userinfo", ())?)? {
            uri.push_str(&userinfo);
            uri.push('@');
        }
        if let Some(host) = &host {
            uri.push_str(host);
        }
        let port = ivar_get(mrb, self_, c"@port")?;
        if port.to_bool() && !same(mrb, port, send(mrb, self_, c"default_port", ())?)? {
            uri.push(':');
            uri.push_str(&to_s_of(mrb, port)?);
        }
        let path = text_of(mrb, ivar_get(mrb, self_, c"@path")?)?.unwrap_or_default();
        if (host.is_some() || port.to_bool()) && !path.is_empty() && !path.starts_with('/') {
            uri.push('/');
        }
        uri.push_str(&path);
        if let Some(query) = text_of(mrb, ivar_get(mrb, self_, c"@query")?)? {
            uri.push('?');
            uri.push_str(&query);
        }
    }
    if let Some(fragment) = text_of(mrb, ivar_get(mrb, self_, c"@fragment")?)? {
        uri.push('#');
        uri.push_str(&fragment);
    }
    uri.try_into_value(mrb)
}

fn component_ary(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let names = RArray::try_convert(send(mrb, self_, c"component", ())?, mrb)?;
    let values = mrb.ary_new();
    for name in names.iter(mrb).collect::<Vec<_>>() {
        values.push(mrb, send(mrb, self_, c"__send__", [name])?)?;
    }
    Ok(values.as_value())
}

/// `==(oth)`: the same class, and the same components once normalized.
fn eq(mrb: &Mrb, self_: Value, oth: Value) -> Result<Value, Error> {
    if !same_class(mrb, self_, oth)? {
        return Ok(false.into_value(mrb));
    }
    let mine = send(
        mrb,
        send(mrb, self_, c"normalize", ())?,
        c"component_ary",
        (),
    )?;
    let theirs = send(mrb, send(mrb, oth, c"normalize", ())?, c"component_ary", ())?;
    Ok(same(mrb, mine, theirs)?.into_value(mrb))
}

fn hash(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    send(mrb, send(mrb, self_, c"component_ary", ())?, c"hash", ())
}

/// `eql?(oth)`: the same class, parser, and components.
fn eql_p(mrb: &Mrb, self_: Value, oth: Value) -> Result<Value, Error> {
    if !same_class(mrb, self_, oth)? {
        return Ok(false.into_value(mrb));
    }
    let parser = send(mrb, self_, c"parser", ())?;
    if !same(mrb, parser, send(mrb, oth, c"parser", ())?)? {
        return Ok(false.into_value(mrb));
    }
    let mine = send(mrb, self_, c"component_ary", ())?;
    send(mrb, mine, c"eql?", [send(mrb, oth, c"component_ary", ())?])
}

/// `select(*components)`: each named component, one this class lacks
/// raising `ArgumentError`.
fn select(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let names = send(mrb, self_, c"component", ())?;
    let values = mrb.ary_new();
    for name in args {
        if !send(mrb, names, c"include?", [*name])?.to_bool() {
            let class = self_.class(mrb).as_value();
            let components = send(
                mrb,
                send(mrb, class, c"component", ())?,
                c"join",
                [mrb.str_new_static(b", ").as_value()],
            )?;
            let message = format!(
                "expected of components of {} ({})",
                to_s_of(mrb, class)?,
                to_s_of(mrb, components)?
            );
            return Err(argument_error(mrb, &message));
        }
        values.push(mrb, send(mrb, self_, c"__send__", [*name])?)?;
    }
    Ok(values.as_value())
}

/// `inspect`: `#<URI::HTTP http://example.com/>`.
fn inspect(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let class = to_s_of(mrb, self_.class(mrb).as_value())?;
    format!("#<{class} {}>", to_s_of(mrb, self_)?).try_into_value(mrb)
}

/// `coerce(oth)`: a String parsed, paired with this URI; anything else finds
/// no `coerce` above `Generic`'s, as CRuby's `super` finds none.
fn coerce(mrb: &Mrb, self_: Value, oth: Value) -> Result<Value, Error> {
    let Some(string) = RString::from_value(oth) else {
        let class = to_s_of(mrb, self_.class(mrb).as_value())?;
        let message = format!("super: no superclass method 'coerce' for an instance of {class}");
        return Err(to_error(mrb, mrb.exception_no_method_error(), &message));
    };
    let parser = send(mrb, self_, c"parser", ())?;
    let uri = send(mrb, parser, c"parse", [string.as_value()])?;
    Ok(mrb.ary_new_from_values(&[uri, self_])?.as_value())
}
