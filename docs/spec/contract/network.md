# Network interface

What a Host App writes against to give the Guest its egress. Each named entry
is one Grant, and its endpoints are data the runtime judges on any thread.

## Includes

- `crates/kobako-runtime/src/egress.rs`
- `crates/kobako-runtime/src/egress/builder.rs`

## `Entry::endpoints`

What the Guest may reach through the entry; one playing no such role reaches
nothing.

```rust
pub trait Entry {
    fn endpoints(&self) -> Vec<Endpoint>;
}
```

## `Entry::policies`

The hooks the entry's policies answer; one it leaves out has no opinion.

```rust
pub trait Entry {
    fn policies(&self) -> Policies;
}
```

## `Entry::headers`

The header rewrites applied to a request bound to the entry's own endpoints.

```rust
pub trait Entry {
    fn headers(&self) -> Vec<Arc<dyn HeaderRewrite>>;
}
```

## `Entry::credentials`

The credentials that set headers on a request bound to the entry's own
endpoints.

```rust
pub trait Entry {
    fn credentials(&self) -> Vec<Arc<dyn Credential>>;
}
```

## `Policies`

An entry's policies, one optional hook per decision point. A missing hook has
no opinion, and a policy only narrows.

```rust
pub struct Policies {
    pub resolve: Option<Arc<dyn for<'a> Policy<Name<'a>>>>,
    pub connect: Option<Arc<dyn for<'a> Policy<Connection<'a>>>>,
    pub request: Option<Arc<dyn for<'a> Policy<Request<'a>>>>,
}
```

## `Policies::with_request_policy`

These policies with one judging each HTTP request.

```rust
impl Policies {
    pub fn with_request_policy(self, policy: Arc<dyn for<'a> Policy<Request<'a>>>) -> Self {}
}
```

## `Request`

One HTTP request the Guest sends, with its authority, method, scheme, path with
no query, and query. Its headers are ordered name and value pairs. The body is
there only when the Guest finished it within 64 KiB before the request left.

```rust
pub struct Request<'a> {
    pub authority: (&'a str, u16),
    pub method: &'a str,
    pub scheme: &'a str,
    pub path: &'a str,
    pub query: Option<&'a str>,
    pub headers: &'a [(&'a str, &'a [u8])],
    pub body: Option<&'a [u8]>,
}
```

## `Request::new`

The request to an authority by a method, scheme, path, and headers, with no
query and no body.

```rust
impl<'a> Request<'a> {
    pub fn new(authority: (&'a str, u16), method: &'a str, scheme: &'a str, path: &'a str, headers: &'a [(&'a str, &'a [u8])]) -> Self {}
}
```

## `Request::with_query`

This request with a query, written without its `?`.

```rust
impl<'a> Request<'a> {
    pub fn with_query(self, query: Option<&'a str>) -> Self {}
}
```

## `Request::with_body`

This request with the body the Guest finished.

```rust
impl<'a> Request<'a> {
    pub fn with_body(self, body: Option<&'a [u8]>) -> Self {}
}
```

## `Builder::request_policy`

Judge each HTTP request with one more policy; any refusal wins.

```rust
impl Builder {
    pub fn request_policy(&mut self, policy: impl for<'a> Policy<Request<'a>> + 'static) -> &mut Self {}
}
```

## `Policies::with_resolve_policy`

These policies with one judging each lookup.

```rust
impl Policies {
    pub fn with_resolve_policy(self, policy: Arc<dyn for<'a> Policy<Name<'a>>>) -> Self {}
}
```

## `Name`

One name the Guest asks to look up, lowercase and with no trailing dot, an IDN
as its A-label.

```rust
pub struct Name<'a> {
    pub name: &'a str,
}
```

## `Name::new`

The name to look up.

```rust
impl<'a> Name<'a> {
    pub fn new(name: &'a str) -> Self {}
}
```

## `Policies::with_connect_policy`

These policies with one judging each connect.

```rust
impl Policies {
    pub fn with_connect_policy(self, policy: Arc<dyn for<'a> Policy<Connection<'a>>>) -> Self {}
}
```

## `Builder`

An entry built in code, as Ruby's DSL block builds one. Its endpoints, header
rewrites, credentials, and policies add to those of an entry given beside it.
`Builder::default()` adds to none, as a block given alone does.

```rust
pub struct Builder {}
```

## `Builder::new`

A builder adding to an entry.

```rust
impl Builder {
    pub fn new(entry: Arc<dyn Entry>) -> Self {}
}
```

## `Builder::endpoint`

Let the Guest reach one more endpoint.

```rust
impl Builder {
    pub fn endpoint(&mut self, endpoint: Endpoint) -> &mut Self {}
}
```

## `Builder::resolve_policy`

Judge each lookup with one more policy; any refusal wins.

```rust
impl Builder {
    pub fn resolve_policy(&mut self, policy: impl for<'a> Policy<Name<'a>> + 'static) -> &mut Self {}
}
```

## `Builder::connect_policy`

Judge each connect with one more policy; any refusal wins.

```rust
impl Builder {
    pub fn connect_policy(&mut self, policy: impl for<'a> Policy<Connection<'a>> + 'static) -> &mut Self {}
}
```

## `Connection`

One connection the Guest asks for: the host it named, its port, and its
protocol. The host is never a real address a name resolved to.

```rust
pub struct Connection<'a> {
    pub host: &'a str,
    pub port: u16,
    pub protocol: Protocol,
}
```

## `Connection::new`

The connection to a host, a port, and a protocol.

```rust
impl<'a> Connection<'a> {
    pub fn new(host: &'a str, port: u16, protocol: Protocol) -> Self {}
}
```

## `Endpoint`

What the Guest may reach: a host, a port, a protocol, and where the host's name
may lead.

```rust
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub protocol: Protocol,
    pub addresses: Vec<Addresses>,
    pub rules: Vec<HttpRule>,
}
```

## `Endpoint::with_rules`

This endpoint judging each request by the rules given.

```rust
impl Endpoint {
    pub fn with_rules(self, rules: Vec<HttpRule>) -> Self {}
}
```

## `HttpRule`

One rule an `http` endpoint judges a request by: a method or any, and a path
pattern. `*` stands for any text within one segment, and `**` for any number of
segments.

```rust
pub struct HttpRule {
    pub action: Action,
    pub method: Option<String>,
    pub path: String,
}
```

## `HttpRule::new`

A rule taking an action on a method, or any, on the paths a pattern matches.

```rust
impl HttpRule {
    pub fn new(action: Action, method: Option<&str>, path: impl Into<String>) -> Self {}
}
```

## `HttpRule::validate`

Whether a request could match the rule. An invocation refuses the endpoint of one
none could, and a caller may ask as it builds one.

```rust
impl HttpRule {
    pub fn validate(&self) -> Result<(), EntryError> {}
}
```

## `Action`

What an `HttpRule` does with a request it matches: allow it or deny it.

```rust
pub enum Action {
    Allow,
    Deny,
}
```

## `Endpoint::new`

An endpoint speaking HTTP to public addresses, refused for an empty host or
port zero.

```rust
impl Endpoint {
    pub fn new(host: impl Into<String>, port: u16) -> Result<Self, EntryError> {}
}
```

## `Endpoint::with_protocol`

The endpoint speaking another protocol.

```rust
impl Endpoint {
    pub fn with_protocol(self, protocol: Protocol) -> Self {}
}
```

## `Endpoint::with_addresses`

The endpoint leading to other addresses.

```rust
impl Endpoint {
    pub fn with_addresses(self, addresses: Vec<Addresses>) -> Self {}
}
```

## `Protocol`

What an endpoint speaks: HTTP, TCP, or UDP.

```rust
pub enum Protocol {}
```

## `Addresses`

Where an endpoint's name may lead: an address set, or a CIDR.

```rust
pub enum Addresses {}
```

## `EntryError`

An entry or an endpoint no connection could follow.

```rust
pub struct EntryError {}
```

## `Secret`

A value the Host App hands no Guest. Its `Debug` prints a mask, and its bytes
are zeroed as it drops.

```rust
pub struct Secret {}
```

## `Secret::new`

A secret holding these bytes.

```rust
impl Secret {
    pub fn new(value: impl Into<Vec<u8>>) -> Self {}
}
```

## `Placement`

Where `replace` finds its placeholder: the `authorization` header as a bearer
token or a basic pair, or one named header.

```rust
pub enum Placement {
    Bearer,
    Basic,
    Header(String),
}
```

## `HeaderRewrite`

What rewrites the headers of a request bound to its entry's own endpoints,
over HTTP or HTTPS. Its values are no secret. A closure fits.

```rust
pub trait HeaderRewrite: Send + Sync {}
```

## `HeaderRewrite::call`

The edits for a request, each a header name and what to do with it.
`RewriteError` refuses the request.

```rust
pub trait HeaderRewrite {
    fn call(&self, request: &Request<'_>) -> Result<Vec<(String, HeaderEdit)>, RewriteError>;
}
```

## `HeaderEdit`

What a rewrite does with one header. It sets the header to a value in place of
every value the Guest sent, or removes it.

```rust
pub enum HeaderEdit {
    Set(String),
    Remove,
}
```

## `RewriteError`

A rewrite that refuses its request.

```rust
pub struct RewriteError;
```

## `Builder::rewrite`

Rewrite the headers of requests bound to this entry's endpoints with one more
rewrite.

```rust
impl Builder {
    pub fn rewrite(&mut self, rewrite: Arc<dyn HeaderRewrite>) -> &mut Self {}
}
```

## `Credential`

What sets secret headers on a request bound to its entry's own endpoints over
HTTPS, as the request leaves. A closure fits.

```rust
pub trait Credential: Send + Sync {}
```

## `Credential::call`

The headers to set for a request, `None` to set none, or
`CredentialUnavailable` to refuse the request. It is handed the request as the
rewrites left it.

```rust
pub trait Credential {
    fn call(&self, request: &Request<'_>) -> Result<Option<Vec<(String, Secret)>>, CredentialUnavailable>;
}
```

## `CredentialUnavailable`

A credential that could not answer, so its request is refused.

```rust
pub struct CredentialUnavailable;
```

## `replace`

The credential that replaces a placeholder in the header a placement names
with the value a source answers. It asks the source only when the header
carries the placeholder once. A placeholder no request could carry is refused.

```rust
pub fn replace<F>(placement: Placement, placeholder: impl Into<String>, source: F) -> Result<impl Credential, EntryError>
where
    F: Fn(&Request<'_>) -> Result<Option<Secret>, CredentialUnavailable> + Send + Sync + 'static {}
```

## `Builder::credential`

Set one more credential's headers on requests bound to this entry's endpoints.

```rust
impl Builder {
    pub fn credential(&mut self, credential: Arc<dyn Credential>) -> &mut Self {}
}
```
