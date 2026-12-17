//! The credential `replace` makes: the placeholder the guest wrote replaced by
//! the secret, in the one header its placement names, as OpenShell's egress
//! proxy swaps one.

use crate::egress::{Credential, CredentialUnavailable, Placement, Request, Secret};

/// The scheme an `authorization` header names a basic pair by.
const BASIC: &[u8] = b"Basic ";

/// RFC 4648's standard alphabet, which a basic pair is encoded in.
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode_base64(bytes: &[u8]) -> Vec<u8> {
    let mut encoded = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, byte)| n | u32::from(*byte) << (16 - 8 * i));
        for i in 0..4 {
            encoded.push(if i <= chunk.len() {
                BASE64[(n >> (18 - 6 * i) & 63) as usize]
            } else {
                b'='
            });
        }
    }
    encoded
}

/// The bytes `text` encodes, `None` for text that is no padded base64.
fn decode_base64(text: &[u8]) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let mut decoded = Vec::with_capacity(text.len() / 4 * 3);
    for chunk in text.chunks(4) {
        let padding = chunk.iter().rev().take_while(|byte| **byte == b'=').count();
        if padding > 2 {
            return None;
        }
        let mut n = 0u32;
        for (i, byte) in chunk[..4 - padding].iter().enumerate() {
            let value = u32::try_from(BASE64.iter().position(|b| b == byte)?).ok()?;
            n |= value << (18 - 6 * i);
        }
        decoded.extend(n.to_be_bytes()[1..4 - padding].iter());
    }
    Some(decoded)
}

/// A placement and a placeholder paired with the source of the value that
/// replaces the placeholder there.
pub(crate) struct Replace<F> {
    placement: Placement,
    placeholder: String,
    source: F,
}

impl<F> Replace<F> {
    pub(crate) fn new(placement: Placement, placeholder: String, source: F) -> Self {
        Self {
            placement,
            placeholder,
            source,
        }
    }
}

impl<F> Credential for Replace<F>
where
    F: Fn(&Request<'_>) -> Result<Option<Secret>, CredentialUnavailable> + Send + Sync,
{
    /// The placement's header, its one value carrying the placeholder with
    /// the source's secret in its place. A request carrying no placeholder
    /// sets nothing and one carrying it more than once is refused, the
    /// source asked for neither.
    fn call(
        &self,
        request: &Request<'_>,
    ) -> Result<Option<Vec<(String, Secret)>>, CredentialUnavailable> {
        let header = self.placement.header();
        let placeholder = self.placeholder.as_bytes();
        let mut carrying = request
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(header))
            .map(|(_, value)| (occurrences_of(placeholder, value), *value))
            .filter(|(found, _)| *found > 0);
        let value = match (carrying.next(), carrying.next()) {
            (None, _) => return Ok(None),
            (Some((1, value)), None) => value,
            _ => return Err(CredentialUnavailable),
        };
        let Some(secret) = (self.source)(request)? else {
            return Ok(None);
        };
        let replaced = replace_in(value, placeholder, &secret);
        Ok(Some(vec![(
            header.to_ascii_lowercase(),
            Secret::new(replaced),
        )]))
    }
}

/// `value` with its placeholder replaced by `secret`. A `Basic` value carries
/// its pair encoded, so the placeholder is replaced in the decoded pair,
/// which is encoded again, as OpenShell's does.
fn replace_in(value: &[u8], placeholder: &[u8], secret: &Secret) -> Vec<u8> {
    if let Some(pair) = basic_pair_of(value).filter(|pair| position_of(placeholder, pair).is_some())
    {
        let mut replaced = BASIC.to_vec();
        replaced.extend(encode_base64(&replace_first(&pair, placeholder, secret)));
        return replaced;
    }
    replace_first(value, placeholder, secret)
}

/// `value` with its first `placeholder` replaced by `secret`.
fn replace_first(value: &[u8], placeholder: &[u8], secret: &Secret) -> Vec<u8> {
    match position_of(placeholder, value) {
        Some(at) => [
            &value[..at],
            secret.expose(),
            &value[at + placeholder.len()..],
        ]
        .concat(),
        None => value.to_vec(),
    }
}

/// How many times a header's `value` carries `placeholder`, as sent or inside
/// the pair a `Basic` value encodes, as OpenShell finds one.
fn occurrences_of(placeholder: &[u8], value: &[u8]) -> usize {
    if placeholder.is_empty() {
        return 0;
    }
    match basic_pair_of(value).map(|pair| count_of(placeholder, &pair)) {
        Some(inside) if inside > 0 => inside,
        _ => count_of(placeholder, value),
    }
}

/// The pair a `Basic` value encodes.
fn basic_pair_of(value: &[u8]) -> Option<Vec<u8>> {
    value
        .get(..BASIC.len())
        .filter(|scheme| scheme.eq_ignore_ascii_case(BASIC))
        .and_then(|_| decode_base64(&value[BASIC.len()..]))
}

fn position_of(part: &[u8], value: &[u8]) -> Option<usize> {
    value.windows(part.len()).position(|window| window == part)
}

/// How many times `part` stands in `value`, each after the last one's end.
fn count_of(part: &[u8], value: &[u8]) -> usize {
    let mut rest = value;
    let mut found = 0;
    while let Some(at) = position_of(part, rest) {
        found += 1;
        rest = &rest[at + part.len()..];
    }
    found
}
