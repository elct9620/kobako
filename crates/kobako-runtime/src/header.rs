//! The headers a guest may set: the names and values HTTP takes, less the names
//! kobako writes itself. An egress entry is refused by the same rule a request
//! is, as Envoy's configuration and its requests share one header utility.

/// The headers no guest sets: wasmtime's `DEFAULT_FORBIDDEN_HEADERS`, and
/// `content-length` and `te`, since kobako frames the body and its encoding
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
    /// The list would outgrow `net::MAX_FIELD_SIZE`.
    TooLarge,
}

/// Whether `text` is an HTTP token, as a method or a header name must be.
pub fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
}

/// The header name a guest may set, lowercase: a token, and none kobako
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
