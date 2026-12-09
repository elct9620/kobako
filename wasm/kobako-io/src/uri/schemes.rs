//! The scheme classes CRuby's uri library registers, each over
//! `URI::Generic` as CRuby's is: `HTTP` and `HTTPS`, `WS` and `WSS`, and
//! `File`. `FTP`, `MailTo`, and `LDAP` are left out, as the guest has no
//! client that speaks them.

use beni::prelude::*;
use beni::value::qnil;
use beni::{
    Error, Module, Mrb, RArray, RClass, RHash, RModule, Symbol, TryConvert, TryIntoValue, Value,
};

use super::generic::{self, frozen_symbols, same, shown};
use super::{send, text_of, uri_error};
use crate::errno::argument_error;
use crate::values::{ivar_get, ivar_set};

pub(super) fn init(mrb: &Mrb, uri: RModule) -> Result<(), Error> {
    let generic = super::generic_class(mrb)?;
    let register = |name: &str, class: RClass| -> Result<(), Error> {
        send(
            mrb,
            uri.as_value(),
            c"register_scheme",
            [name.try_into_value(mrb)?, class.as_value()],
        )?;
        Ok(())
    };

    let http = uri.define_class(mrb, c"HTTP", generic)?;
    http.const_set(mrb, c"DEFAULT_PORT", 80)?;
    let http_component = [
        "scheme", "userinfo", "host", "port", "path", "query", "fragment",
    ];
    http.const_set(mrb, c"COMPONENT", frozen_symbols(mrb, &http_component)?)?;
    http.define_singleton_method(mrb, c"build", beni::method!(s_build, 1))?;
    http.define_method(mrb, c"request_uri", beni::method!(request_uri, 0))?;
    http.define_method(mrb, c"authority", beni::method!(http_authority, 0))?;
    http.define_method(mrb, c"origin", beni::method!(http_origin, 0))?;
    register("HTTP", http)?;
    let https = uri.define_class(mrb, c"HTTPS", http)?;
    https.const_set(mrb, c"DEFAULT_PORT", 443)?;
    register("HTTPS", https)?;

    let ws = uri.define_class(mrb, c"WS", generic)?;
    ws.const_set(mrb, c"DEFAULT_PORT", 80)?;
    let ws_component = ["scheme", "userinfo", "host", "port", "path", "query"];
    ws.const_set(mrb, c"COMPONENT", frozen_symbols(mrb, &ws_component)?)?;
    ws.define_singleton_method(mrb, c"build", beni::method!(s_build, 1))?;
    ws.define_method(mrb, c"request_uri", beni::method!(request_uri, 0))?;
    register("WS", ws)?;
    let wss = uri.define_class(mrb, c"WSS", ws)?;
    wss.const_set(mrb, c"DEFAULT_PORT", 443)?;
    register("WSS", wss)?;

    register("FILE", init_file(mrb, uri, generic)?)?;
    Ok(())
}

/// The components a scheme class's `build` takes, as CRuby's
/// `Util.make_components_hash` gathers them: an Array in `component` order
/// past the scheme, or a Hash, each value cloned, with the scheme named
/// after the class.
fn components_hash(mrb: &Mrb, class: Value, given: Value) -> Result<RHash, Error> {
    let component = RArray::try_convert(send(mrb, class, c"component", ())?, mrb)?;
    let names = component.entries(mrb).collect::<Vec<_>>();
    let hash = mrb.hash_new();
    match (RArray::from_value(given), RHash::from_value(given)) {
        (Some(array), _) if array.len() + 1 == names.len() => {
            for (name, value) in names[1..]
                .iter()
                .zip(array.entries(mrb).collect::<Vec<_>>())
            {
                hash.aset(mrb, *name, cloned(mrb, value)?)?;
            }
        }
        (_, Some(given)) => {
            for key in given.keys(mrb)?.entries(mrb).collect::<Vec<_>>() {
                let value: Value = given.aref(mrb, key)?;
                hash.aset(mrb, key, cloned(mrb, value)?)?;
            }
        }
        _ => {
            let listed = names[1..]
                .iter()
                .map(|name| Symbol::try_convert(*name, mrb)?.name(mrb))
                .collect::<Result<Vec<_>, _>>()?;
            let message = format!(
                "expected Array of or Hash of components of {} ({})",
                shown(mrb, class)?,
                listed.join(", ")
            );
            return Err(argument_error(mrb, &message));
        }
    }
    let name = shown(mrb, class)?;
    let scheme = name
        .rsplit("::")
        .next()
        .unwrap_or(&name)
        .to_ascii_lowercase();
    hash.aset(mrb, Symbol::new(mrb, "scheme")?, scheme.as_str())?;
    Ok(hash)
}

/// `value.clone`, or `value` itself where cloning raises `TypeError`.
fn cloned(mrb: &Mrb, value: Value) -> Result<Value, Error> {
    match send(mrb, value, c"clone", ()) {
        Ok(clone) => Ok(clone),
        Err(error) if error.is_kind_of(mrb, mrb.exception_type_error()?) => Ok(value),
        Err(error) => Err(error),
    }
}

/// `HTTP.build`, `WS.build`, and `File.build`: `Generic.build` of the
/// components gathered.
fn s_build(mrb: &Mrb, self_: Value, given: Value) -> Result<Value, Error> {
    let hash = components_hash(mrb, self_, given)?;
    generic::s_build(mrb, self_, hash.as_value())
}

/// `request_uri`: the path and query a request line names, from `/`.
fn request_uri(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let Some(path) = text_of(mrb, ivar_get(mrb, self_, c"@path")?)? else {
        return Ok(qnil().as_value());
    };
    let mut uri = match text_of(mrb, ivar_get(mrb, self_, c"@query")?)? {
        Some(query) => format!("{path}?{query}"),
        None => path,
    };
    if !uri.starts_with('/') {
        uri.insert(0, '/');
    }
    uri.try_into_value(mrb)
}

/// `authority`: the host, and its port where it is not the scheme's own.
fn http_authority(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let port = send(mrb, self_, c"port", ())?;
    let host = send(mrb, self_, c"host", ())?;
    if same(mrb, port, send(mrb, self_, c"default_port", ())?)? {
        return Ok(host);
    }
    format!("{}:{}", shown(mrb, host)?, shown(mrb, port)?).try_into_value(mrb)
}

/// `origin`: the scheme and authority.
fn http_origin(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let scheme = shown(mrb, send(mrb, self_, c"scheme", ())?)?;
    let authority = shown(mrb, send(mrb, self_, c"authority", ())?)?;
    format!("{scheme}://{authority}").try_into_value(mrb)
}

fn init_file(mrb: &Mrb, uri: RModule, generic: RClass) -> Result<RClass, Error> {
    let file = uri.define_class(mrb, c"File", generic)?;
    file.const_set(mrb, c"DEFAULT_PORT", qnil())?;
    file.const_set(
        mrb,
        c"COMPONENT",
        frozen_symbols(mrb, &["scheme", "host", "path"])?,
    )?;
    file.define_singleton_method(mrb, c"build", beni::method!(s_build, 1))?;
    for (name, func) in [
        (c"set_host", beni::method!(file_set_host, 1)),
        (c"set_port", beni::method!(ignore, 1)),
        (c"check_userinfo", beni::method!(file_check_userinfo, 1)),
        (c"check_user", beni::method!(file_check_user, 1)),
        (c"check_password", beni::method!(file_check_password, 1)),
        (c"set_userinfo", beni::method!(ignore, 1)),
        (c"set_user", beni::method!(ignore, 1)),
        (c"set_password", beni::method!(ignore, 1)),
    ] {
        file.define_method(mrb, name, func)?;
    }
    Ok(file)
}

/// `set_host(v)`: no host or `localhost` as the empty host.
fn file_set_host(mrb: &Mrb, self_: Value, host: Value) -> Result<Value, Error> {
    let host = match text_of(mrb, host)?.as_deref() {
        None | Some("localhost") => mrb.str_new_static(b"").as_value(),
        Some(_) => host,
    };
    ivar_set(mrb, self_, c"@host", host)?;
    Ok(host)
}

fn ignore(_mrb: &Mrb, _self: Value, _value: Value) -> Result<Value, Error> {
    Ok(qnil().as_value())
}

fn file_check_userinfo(mrb: &Mrb, _self: Value, _user: Value) -> Result<Value, Error> {
    Err(uri_error(
        mrb,
        c"InvalidURIError",
        "cannot set userinfo for file URI",
    ))
}

fn file_check_user(mrb: &Mrb, _self: Value, _user: Value) -> Result<Value, Error> {
    Err(uri_error(
        mrb,
        c"InvalidURIError",
        "cannot set user for file URI",
    ))
}

fn file_check_password(mrb: &Mrb, _self: Value, _user: Value) -> Result<Value, Error> {
    Err(uri_error(
        mrb,
        c"InvalidURIError",
        "cannot set password for file URI",
    ))
}
