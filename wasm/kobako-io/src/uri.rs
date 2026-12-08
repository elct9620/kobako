//! `URI` as CRuby's uri library defines it: the RFC 3986 parser `iri-string`
//! validates, `URI::Generic` and the scheme classes a guest client speaks,
//! and the form and component codecs. What answers a Regexp or an Encoding
//! the guest lacks is left out, as are the obsolete RFC 2396 parser and
//! `find_proxy`, since a request reaches no proxy.

mod generic;
mod schemes;

use beni::prelude::*;
use beni::value::{qnil, Lazy};
use beni::{
    ArgList, Error, ExceptionClass, IntoValue, Module, Mrb, RArray, RClass, RHash, RModule,
    RString, Symbol, TryConvert, Value,
};
use iri_string::spec::UriSpec;
use iri_string::types::UriReferenceStr;

use crate::convert::{bytes_of, check_funcall, check_string_type, obj_as_bytes, string_value_of};
use crate::errno::{argument_error, to_error};
use crate::io::split_options;

/// Where `register_scheme` keeps each scheme's class, out of any script's
/// reach, as CRuby keeps them under its private constant `URI::Schemes`.
static SCHEMES: Lazy<RHash> = Lazy::new(|mrb| mrb.hash_new());

pub(crate) fn init(mrb: &Mrb) -> Result<(), Error> {
    let uri = mrb.define_module(c"URI")?;
    let error = uri.define_error(mrb, c"Error", mrb.exception_standard_error())?;
    for name in [c"InvalidURIError", c"InvalidComponentError", c"BadURIError"] {
        uri.define_error(mrb, name, error)?;
    }

    let parser = uri.define_class(mrb, c"RFC3986_Parser", mrb.class_object())?;
    parser.define_method(mrb, c"split", beni::method!(parser_split, 1))?;
    parser.define_method(mrb, c"parse", beni::method!(parser_parse, 1))?;
    parser.define_method(mrb, c"join", beni::method!(parser_join, -1))?;
    parser.define_private_method(mrb, c"convert_to_uri", beni::method!(convert_to_uri, 1))?;
    let default = parser.new_instance(mrb, ())?;
    default.freeze(mrb);
    uri.const_set(mrb, c"RFC3986_PARSER", default)?;
    uri.const_set(mrb, c"DEFAULT_PARSER", default)?;

    for (name, func) in [
        (c"split", beni::method!(uri_split, 1)),
        (c"parse", beni::method!(uri_parse, 1)),
        (c"join", beni::method!(uri_join, -1)),
        (c"for", beni::method!(uri_for, -1)),
        (c"register_scheme", beni::method!(uri_register_scheme, 2)),
        (c"scheme_list", beni::method!(uri_scheme_list, 0)),
        (c"encode_www_form", beni::method!(uri_encode_www_form, -1)),
        (c"decode_www_form", beni::method!(uri_decode_www_form, -1)),
        (
            c"encode_www_form_component",
            beni::method!(uri_encode_www_form_component, -1),
        ),
        (
            c"decode_www_form_component",
            beni::method!(uri_decode_www_form_component, -1),
        ),
        (
            c"encode_uri_component",
            beni::method!(uri_encode_uri_component, -1),
        ),
        (
            c"decode_uri_component",
            beni::method!(uri_decode_uri_component, -1),
        ),
    ] {
        uri.define_singleton_method(mrb, name, func)?;
    }
    generic::init(mrb, uri)?;
    schemes::init(mrb, uri)?;

    mrb.module_kernel()
        .define_module_function(mrb, c"URI", beni::method!(kernel_uri, 1))?;
    Ok(())
}

/// `value`'s text, `None` for `nil`, a String through its `to_str`.
pub(super) fn text_of(mrb: &Mrb, value: Value) -> Result<Option<String>, Error> {
    if value.is_nil() {
        return Ok(None);
    }
    Ok(Some(string_value_of(mrb, value)?.to_string(mrb)?))
}

/// `text` as a String, or `nil`.
pub(super) fn text(mrb: &Mrb, text: Option<&str>) -> Value {
    match text {
        Some(text) => text.into_value(mrb),
        None => qnil().as_value(),
    }
}

/// `receiver.name(*args)`, whatever its visibility, as CRuby's `__send__`.
pub(super) fn send<A: ArgList>(
    mrb: &Mrb,
    receiver: Value,
    name: &core::ffi::CStr,
    args: A,
) -> Result<Value, Error> {
    receiver.funcall(mrb, name, args)
}

/// An exception of `URI::<class>` carrying `message`.
pub(super) fn uri_error(mrb: &Mrb, class: &core::ffi::CStr, message: &str) -> Error {
    let class = mrb
        .module_get(c"URI")
        .and_then(|uri| uri.const_get::<_, ExceptionClass>(mrb, class));
    to_error(mrb, class, message)
}

/// `value.inspect`, as CRuby interpolates `#{value.inspect}`.
pub(super) fn inspect_of(mrb: &Mrb, value: Value) -> Result<String, Error> {
    RString::try_convert(send(mrb, value, c"inspect", ())?, mrb)?.to_string(mrb)
}

/// `URI::DEFAULT_PARSER`.
pub(super) fn default_parser(mrb: &Mrb) -> Result<Value, Error> {
    mrb.module_get(c"URI")?.const_get(mrb, c"DEFAULT_PARSER")
}

/// `URI::Generic`.
pub(super) fn generic_class(mrb: &Mrb) -> Result<RClass, Error> {
    mrb.module_get(c"URI")?.const_get(mrb, c"Generic")
}

fn scheme_registry(mrb: &Mrb) -> RHash {
    mrb.get_inner(&SCHEMES)
}

/// The nine components CRuby's `RFC3986_Parser#split` answers, in its order:
/// scheme, userinfo, host, port, registry, path, opaque, query, and fragment.
struct Components {
    scheme: Option<String>,
    userinfo: Option<String>,
    host: Option<String>,
    port: Option<String>,
    path: Option<String>,
    opaque: Option<String>,
    query: Option<String>,
    fragment: Option<String>,
}

impl Components {
    fn into_values(self, mrb: &Mrb) -> [Value; 9] {
        [
            text(mrb, self.scheme.as_deref()),
            text(mrb, self.userinfo.as_deref()),
            text(mrb, self.host.as_deref()),
            text(mrb, self.port.as_deref()),
            qnil().as_value(),
            text(mrb, self.path.as_deref()),
            text(mrb, self.opaque.as_deref()),
            text(mrb, self.query.as_deref()),
            text(mrb, self.fragment.as_deref()),
        ]
    }
}

/// `uri` split as CRuby's RFC 3986 parser splits it. A query takes any
/// character but `#`, as CRuby's leaves it for `query=` to escape; the rest
/// must be an RFC 3986 URI reference. A scheme followed by a rootless path
/// makes the path and query opaque.
fn split(mrb: &Mrb, uri: Value) -> Result<Components, Error> {
    let Some(string) = check_string_type(mrb, uri)? else {
        let shown = inspect_of(mrb, uri)?;
        return Err(uri_error(
            mrb,
            c"InvalidURIError",
            &format!("bad URI (is not URI?): {shown}"),
        ));
    };
    let bytes = bytes_of(string);
    if !bytes.is_ascii() {
        let dumped = RString::try_convert(send(mrb, string.as_value(), c"dump", ())?, mrb)?;
        let message = format!("URI must be ascii only {}", dumped.to_string(mrb)?);
        return Err(uri_error(mrb, c"InvalidURIError", &message));
    }
    let whole = String::from_utf8(bytes).expect("ASCII is UTF-8");
    let bad = || {
        let shown = inspect_of(mrb, string.as_value())?;
        Err(uri_error(
            mrb,
            c"InvalidURIError",
            &format!("bad URI (is not URI?): {shown}"),
        ))
    };
    let (rest, fragment) = match whole.split_once('#') {
        Some((rest, fragment)) => (rest, Some(fragment)),
        None => (whole.as_str(), None),
    };
    let (hierarchy, query) = match rest.split_once('?') {
        Some((hierarchy, query)) => (hierarchy, Some(query)),
        None => (rest, None),
    };
    let checked = match fragment {
        Some(fragment) => format!("{hierarchy}#{fragment}"),
        None => hierarchy.to_string(),
    };
    let Ok(reference) = UriReferenceStr::new(&checked) else {
        return bad();
    };
    let scheme = reference.scheme_str().map(str::to_string);
    let path = reference.path_str();
    let authority = reference.authority_components();
    let owned = |text: Option<&str>| text.map(str::to_string);
    if scheme.is_some() && authority.is_none() && !path.is_empty() && !path.starts_with('/') {
        let opaque = match query {
            Some(query) => format!("{path}?{query}"),
            None => path.to_string(),
        };
        return Ok(Components {
            scheme,
            userinfo: None,
            host: None,
            port: None,
            path: None,
            opaque: Some(opaque),
            query: None,
            fragment: owned(fragment),
        });
    }
    Ok(Components {
        scheme,
        userinfo: owned(authority.as_ref().and_then(|a| a.userinfo())),
        host: owned(authority.as_ref().map(|a| a.host())),
        port: owned(authority.as_ref().and_then(|a| a.port())),
        path: Some(path.to_string()),
        opaque: None,
        query: owned(query),
        fragment: owned(fragment),
    })
}

/// Whether `text` is an RFC 3986 host, as CRuby's `HOST` pattern reads one.
pub(super) fn is_host(text: &str) -> bool {
    iri_string::validate::host::<UriSpec>(text).is_ok()
}

/// Whether `text` is an RFC 3986 userinfo, as CRuby's `USERINFO` reads one.
pub(super) fn is_userinfo(text: &str) -> bool {
    iri_string::validate::userinfo::<UriSpec>(text).is_ok()
}

/// Whether `text` is an RFC 3986 scheme, as CRuby's `SCHEME` reads one.
pub(super) fn is_scheme(text: &str) -> bool {
    iri_string::validate::scheme(text).is_ok()
}

fn parser_split(mrb: &Mrb, _self: Value, uri: Value) -> Result<Value, Error> {
    let parts = split(mrb, uri)?.into_values(mrb);
    Ok(mrb.ary_new_from_values(&parts).as_value())
}

/// `parse(uri)`: the class `URI.for` picks for its scheme, built from its
/// components and this parser.
fn parser_parse(mrb: &Mrb, self_: Value, uri: Value) -> Result<Value, Error> {
    let parts = split(mrb, uri)?.into_values(mrb);
    let mut arguments = parts.to_vec();
    arguments.push(self_);
    uri_for(mrb, mrb.module_get(c"URI")?.as_value(), &arguments)
}

/// `join(*uris)`: the first as a URI, each later one merged onto it.
fn parser_join(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let first = args.first().copied().unwrap_or(qnil().as_value());
    let mut joined = send(mrb, self_, c"convert_to_uri", [first])?;
    for uri in args.iter().skip(1) {
        joined = send(mrb, joined, c"merge", [*uri])?;
    }
    Ok(joined)
}

/// A URI as itself, a String parsed, anything else refused.
fn convert_to_uri(mrb: &Mrb, self_: Value, uri: Value) -> Result<Value, Error> {
    if uri.is_kind_of(mrb, generic_class(mrb)?) {
        return Ok(uri);
    }
    match check_string_type(mrb, uri)? {
        Some(string) => send(mrb, self_, c"parse", [string.as_value()]),
        None => Err(argument_error(
            mrb,
            "bad argument (expected URI object or URI string)",
        )),
    }
}

fn uri_split(mrb: &Mrb, _self: Value, uri: Value) -> Result<Value, Error> {
    send(mrb, default_parser(mrb)?, c"split", [uri])
}

fn uri_parse(mrb: &Mrb, _self: Value, uri: Value) -> Result<Value, Error> {
    send(mrb, default_parser(mrb)?, c"parse", [uri])
}

fn uri_join(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    send(mrb, default_parser(mrb)?, c"join", args)
}

/// `Kernel#URI(uri)`: a URI as itself, a String parsed.
fn kernel_uri(mrb: &Mrb, _self: Value, uri: Value) -> Result<Value, Error> {
    convert_to_uri(mrb, default_parser(mrb)?, uri)
}

/// `URI.for(scheme, *arguments, default: Generic)`: a new URI of the class
/// registered for `scheme`, else `default`. A scheme no constant takes raises
/// `NameError`, as CRuby's `const_defined?` lookup does.
fn uri_for(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    let (args, options) = split_options(args);
    let Some((&scheme, arguments)) = args.split_first() else {
        return Err(Error::argnum(mrb, 0, 1, -1));
    };
    let mut default = generic_class(mrb)?.as_value();
    if let Some(options) = options {
        for key in options.keys(mrb).entries(mrb).collect::<Vec<_>>() {
            match Symbol::from_value(key)
                .map(|name| name.name(mrb))
                .transpose()?
            {
                Some(name) if name == "default" => default = options.aref(mrb, key)?,
                _ => {
                    let shown = inspect_of(mrb, key)?;
                    return Err(argument_error(mrb, &format!("unknown keyword: {shown}")));
                }
            }
        }
    }
    let mut class = qnil().as_value();
    if let Some(name) = scheme_name(mrb, scheme)? {
        check_constant_name(mrb, &name)?;
        class = scheme_registry(mrb).aref(mrb, name.as_str())?;
    }
    if class.is_nil() {
        class = default;
    }
    let mut new_args = vec![scheme];
    new_args.extend_from_slice(arguments);
    send(mrb, class, c"new", new_args.as_slice())
}

/// `scheme.to_s.upcase`, the name a scheme registers under, or `None` for
/// none or one outside ASCII, which CRuby's `URI::Schemes.escape` refuses.
fn scheme_name(mrb: &Mrb, scheme: Value) -> Result<Option<String>, Error> {
    if scheme.is_nil() {
        return Ok(None);
    }
    let bytes = obj_as_bytes(mrb, scheme)?;
    Ok(bytes
        .is_ascii()
        .then(|| String::from_utf8_lossy(&bytes).to_ascii_uppercase()))
}

/// `NameError` unless `name` takes a constant once CRuby escapes `.`, `+`,
/// and `-` into letters: an uppercase letter, then word characters.
fn check_constant_name(mrb: &Mrb, name: &str) -> Result<(), Error> {
    let mut chars = name.chars();
    let admitted = chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '+' | '-'));
    if admitted {
        return Ok(());
    }
    let escaped: String = name
        .chars()
        .map(|c| match c {
            '.' => '\u{1C0}',
            '+' => '\u{1C1}',
            '-' => '\u{1C2}',
            c => c,
        })
        .collect();
    let message = format!("wrong constant name {escaped}");
    Err(to_error(mrb, mrb.exception_name_error(), &message))
}

/// `URI.register_scheme(scheme, klass)`: `klass` for `scheme`, upcased. A
/// scheme outside ASCII raises `ArgumentError`, and one no constant takes
/// `NameError`, as CRuby's `URI::Schemes.register` does.
fn uri_register_scheme(
    mrb: &Mrb,
    _self: Value,
    scheme: Value,
    class: Value,
) -> Result<Value, Error> {
    let Some(name) = scheme_name(mrb, scheme)? else {
        let shown = String::from_utf8_lossy(&obj_as_bytes(mrb, scheme)?).into_owned();
        let message = format!("invalid character as scheme - {shown}");
        return Err(argument_error(mrb, &message));
    };
    check_constant_name(mrb, &name)?;
    scheme_registry(mrb).aset(mrb, name.as_str(), class)?;
    Ok(class)
}

/// `URI.scheme_list`: each registered scheme's name and class.
fn uri_scheme_list(mrb: &Mrb, _self: Value) -> Result<Value, Error> {
    Ok(scheme_registry(mrb).dup(mrb).as_value())
}

/// Takes the codecs' optional encoding, which the guest's byte strings leave
/// as it was.
fn component_and_encoding(mrb: &Mrb, args: &[Value]) -> Result<Value, Error> {
    match args {
        [component] | [component, _] => Ok(*component),
        _ => Err(Error::argnum(mrb, args.len(), 1, 2)),
    }
}

fn uri_encode_www_form_component(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    let component = component_and_encoding(mrb, args)?;
    Ok(escape_component(&obj_as_bytes(mrb, component)?, true).into_value(mrb))
}

fn uri_encode_uri_component(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    let component = component_and_encoding(mrb, args)?;
    Ok(escape_component(&obj_as_bytes(mrb, component)?, false).into_value(mrb))
}

fn uri_decode_www_form_component(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    let component = component_and_encoding(mrb, args)?;
    decode_component(mrb, component, true)
}

fn uri_decode_uri_component(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    let component = component_and_encoding(mrb, args)?;
    decode_component(mrb, component, false)
}

/// `str` with each `%XX` decoded, and each `+` as a space for a form, as
/// CRuby's `_decode_uri_component`; a `%` no two hex digits follow raises
/// `ArgumentError`.
pub(super) fn decode_component(mrb: &Mrb, component: Value, form: bool) -> Result<Value, Error> {
    let bytes = bytes_of(string_value_of(mrb, component)?);
    if invalid_escape_at(&bytes).is_some() {
        let shown = String::from_utf8_lossy(&bytes);
        return Err(argument_error(
            mrb,
            &format!("invalid %-encoding ({shown})"),
        ));
    }
    Ok(mrb.str_new(&unescape(&bytes, form)).as_value())
}

/// Where a `%` no two hex digits follow sits in `bytes`.
fn invalid_escape_at(bytes: &[u8]) -> Option<usize> {
    (0..bytes.len()).find(|&at| bytes[at] == b'%' && !is_escape(&bytes[at..]))
}

/// Whether `bytes` opens with `%` and two hex digits.
pub(super) fn is_escape(bytes: &[u8]) -> bool {
    bytes.len() >= 3
        && bytes[0] == b'%'
        && bytes[1].is_ascii_hexdigit()
        && bytes[2].is_ascii_hexdigit()
}

/// `bytes` with each `%XX` decoded, and each `+` as a space for a form.
fn unescape(bytes: &[u8], form: bool) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if is_escape(&bytes[at..]) {
            let hex = core::str::from_utf8(&bytes[at + 1..at + 3]).expect("hex digits are ASCII");
            decoded.push(u8::from_str_radix(hex, 16).expect("two hex digits"));
            at += 3;
            continue;
        }
        decoded.push(match bytes[at] {
            b'+' if form => b' ',
            byte => byte,
        });
        at += 1;
    }
    decoded
}

/// One component as CRuby's `encode_www_form_component` and
/// `encode_uri_component` write it: `*-._` and alphanumerics kept, a space as
/// `+` for a form, every other byte as `%XX`.
fn escape_component(bytes: &[u8], form: bool) -> String {
    let mut component = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                component.push(char::from(byte))
            }
            b' ' if form => component.push('+'),
            _ => component.push_str(&format!("%{byte:02X}")),
        }
    }
    component
}

/// `URI.encode_www_form(enum, enc = nil)`.
fn uri_encode_www_form(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    let params = component_and_encoding(mrb, args)?;
    Ok(encode_www_form(mrb, params)?.into_value(mrb))
}

/// `params` as `URI.encode_www_form` writes them: each pair as `name=value`,
/// a `nil` value as the name alone, and each of an Array's values as a pair
/// of its own, a `nil` among them as an empty field.
pub(crate) fn encode_www_form(mrb: &Mrb, params: Value) -> Result<String, Error> {
    let pairs: RArray = params.funcall(mrb, c"to_a", ())?;
    let mut parts = Vec::new();
    for i in 0..pairs.len() {
        let pair = RArray::try_convert(pairs.entry(mrb, i as isize)?, mrb)?;
        let name = to_www_form_component(mrb, pair.entry(mrb, 0)?)?;
        let value: Value = pair.entry(mrb, 1)?;
        if value.is_nil() {
            parts.push(name);
        } else if let Some(values) = to_ary(mrb, value)? {
            let mut each = Vec::new();
            for j in 0..values.len() {
                let value: Value = values.entry(mrb, j as isize)?;
                each.push(match value.is_nil() {
                    true => String::new(),
                    false => format!("{name}={}", to_www_form_component(mrb, value)?),
                });
            }
            parts.push(each.join("&"));
        } else {
            parts.push(format!("{name}={}", to_www_form_component(mrb, value)?));
        }
    }
    Ok(parts.join("&"))
}

/// `value` as an Array when it is one or answers `to_ary`, as CRuby's
/// `respond_to?(:to_ary)` finds an Array's own.
fn to_ary(mrb: &Mrb, value: Value) -> Result<Option<RArray>, Error> {
    if let Some(array) = RArray::from_value(value) {
        return Ok(Some(array));
    }
    check_funcall(mrb, value, c"to_ary")?
        .map(|array| RArray::try_convert(array, mrb))
        .transpose()
}

/// `value.to_s` as `encode_www_form_component` writes it.
fn to_www_form_component(mrb: &Mrb, value: Value) -> Result<String, Error> {
    let text = value.funcall(mrb, c"to_s", ())?;
    Ok(escape_component(&obj_as_bytes(mrb, text)?, true))
}

/// `URI.decode_www_form(str, enc = Encoding::UTF_8, separator: "&",
/// use__charset_: false, isindex: false)`: each `name=value` pair decoded,
/// invalid UTF-8 replaced, as CRuby's `scrub!` replaces it. The guest's
/// strings carry no encoding, so `enc` and `use__charset_` change nothing.
fn uri_decode_www_form(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (args, options) = split_options(args);
    let form = component_and_encoding(mrb, args)?;
    let mut separator = b"&".to_vec();
    let mut isindex = false;
    if let Some(options) = options {
        for key in options.keys(mrb).entries(mrb).collect::<Vec<_>>() {
            let value: Value = options.aref(mrb, key)?;
            match Symbol::from_value(key)
                .map(|name| name.name(mrb))
                .transpose()?
                .as_deref()
            {
                Some("separator") => separator = bytes_of(string_value_of(mrb, value)?),
                Some("isindex") => isindex = value.to_bool(),
                Some("use__charset_") => {}
                _ => {
                    let shown = inspect_of(mrb, key)?;
                    return Err(argument_error(mrb, &format!("unknown keyword: {shown}")));
                }
            }
        }
    }
    let bytes = bytes_of(string_value_of(mrb, form)?);
    if !bytes.is_ascii() {
        let name = RString::try_convert(send(mrb, self_, c"to_s", ())?, mrb)?.to_string(mrb)?;
        let message = format!("the input of {name}.decode_www_form must be ASCII only string");
        return Err(argument_error(mrb, &message));
    }
    let pairs = mrb.ary_new();
    for line in lines_of(&bytes, &separator) {
        let (mut name, mut value) = match line.iter().position(|&b| b == b'=') {
            Some(at) => (&line[..at], Some(&line[at + 1..])),
            None => (line, None),
        };
        if isindex {
            if value.is_none() {
                value = Some(name);
                name = b"";
            }
            isindex = false;
        }
        let pair = [
            scrubbed(mrb, &unescape(name, true)),
            scrubbed(mrb, &unescape(value.unwrap_or(b""), true)),
        ];
        pairs.push(mrb, mrb.ary_new_from_values(&pair))?;
    }
    Ok(pairs.as_value())
}

/// `bytes` as `each_line(separator)` and `chomp!(separator)` cut it: each piece
/// up to a separator, and the last one when text follows the final separator.
fn lines_of<'a>(bytes: &'a [u8], separator: &[u8]) -> Vec<&'a [u8]> {
    let mut lines = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        match find(rest, separator) {
            Some(at) => {
                lines.push(&rest[..at]);
                rest = &rest[at + separator.len()..];
            }
            None => {
                lines.push(rest);
                break;
            }
        }
    }
    lines
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// `bytes` as a String, each invalid UTF-8 sequence replaced by U+FFFD, as
/// CRuby's `scrub!` replaces it.
fn scrubbed(mrb: &Mrb, bytes: &[u8]) -> Value {
    String::from_utf8_lossy(bytes).as_ref().into_value(mrb)
}

/// The `URI` module.
pub(super) fn uri_module(mrb: &Mrb) -> Result<RModule, Error> {
    mrb.module_get(c"URI")
}
