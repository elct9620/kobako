# Network

An egress entry hands the guest a set of endpoints. kobako keeps the guest's
sockets to those endpoints and keeps each credential's secret on the host.
Which endpoints, which requests, and which secrets is the host app's choice.

| kobako keeps | The host app chooses |
|---|---|
| each socket to an endpoint you named | which endpoints to name |
| outbound connections only | which requests the rules allow |
| a credential's secret on the host | which credential to set |

What each endpoint lets a script send out is in [Security Model](security.md#network).

## Egress Entries

`egress` gives the guest's `TCPSocket`, `UDPSocket`, and `Net::HTTP` only the
endpoints you name; the guest connects out and never accepts. A credential's
secret [never enters the guest](../../examples/workload-identity/): the host puts it in place of its placeholder on
the way out.

```ruby
sandbox.egress(:api) do |egress|
  egress.endpoint("api.example.com", port: 443) { |rules| rules.allow("GET", "/v1/**") }
  egress.credential(:bearer, placeholder: "API_TOKEN") { ENV.fetch("API_TOKEN") }
end
sandbox.eval(<<~RUBY).value
  http = Net::HTTP.new("api.example.com", 443)
  http.use_ssl = true
  http.get("/v1/status", "Authorization" => "Bearer API_TOKEN").code
RUBY
```

When the guest is refused, the trace [says why](traces.md#refused-access).

| Endpoint part | Default |
|---|---|
| `protocol:` | `:http`; `:tcp` or `:udp` only when written |
| `addresses:` | `[:public]`; `:private`, `:local`, or a CIDR only when written |

## Path Patterns

Each rule reaches as far as its path pattern, so what a pattern leaves out is
the host app's to cover.

| Pattern | Matches | Leaves out |
|---|---|---|
| `/admin` | `/admin` | `/admin/users` |
| `/admin/*` | `/admin/`, `/admin/users` | `/admin`, `/admin/users/1` |
| `/admin/**` | `/admin` and every path beneath | `/admin2` |
| `/admin*` | `/admin`, `/admin2` | `/admin/users` |
| `/files/*.key` | `/files/a.key` | `/files/a/b.key` |

A denial wins over every allow. Write `%2A` for the `*` character. No allow
reaches a path holding an encoded slash, `%2F`, since servers read it apart.

## Test Networks

A test hands `Sandbox.new` a `Kobako::Network::Mock` as `network:`, so names
resolve from a table and dials reach a server the test runs. The rules judge
the mock as they judge the host network.

```ruby
mock = Kobako::Network::Mock.new
mock.resolve("api.example.com", to: "93.184.216.34")
mock.route("93.184.216.34", 80, to: ["127.0.0.1", server.addr[1]])
sandbox = Kobako::Sandbox.new(network: mock)
sandbox.egress(:api) { |egress| egress.endpoint("api.example.com", port: 80, protocol: :tcp) }
mock.hold("slow.example") { sandbox.eval(script) }   # lookups of the name wait for the block
mock.lookups; mock.dialed_addresses                  # what the guest asked, in order
```

A mock given `trusted_ca:` trusts only those CAs. Sign the server's certificate
with one of them: the CA's own certificate, as `openssl req -x509` makes, is
refused.

## Trusted Certificates

HTTPS trusts what the host's OS trusts, read once as the first egress entry is
made. `SSL_CERT_FILE` names another bundle on Linux. A container image without
one refuses every HTTPS request:

| Image | Do |
|---|---|
| Debian, Ubuntu, Alpine | install `ca-certificates` |
| `scratch` | copy a CA bundle in, and set `SSL_CERT_FILE` |

macOS and Windows also ask online whether a certificate was revoked. No `timeout`
ends that wait, and it goes out past your endpoints. Linux does not ask.

## Rust SDK

The Rust SDK builds an entry with `egress::Builder`, or takes any type that
implements `egress::Entry`.

| Ruby | Rust |
|---|---|
| `egress(name) { \|egress\| ... }` | `egress_with(name, \|egress\| ...)` |
| `egress.endpoint(host, port:)` | `Endpoint::new(host, port)` |
| `protocol:`, `addresses:` | `with_protocol`, `with_addresses` |
| `rules.allow(method, path)` | `HttpRule::new(Action::Allow, Some(method), path)` |
| `egress.credential(:bearer, placeholder:)` | `replace(Placement::Bearer, placeholder, source)` |
| `Sandbox.new(network: mock)` | `Mock` as `Options::stack` and `Options::resolver` |

```rust
sandbox.egress_with("api", |egress| {
    let rules = vec![HttpRule::new(Action::Allow, Some("GET"), "/v1/**")];
    let endpoint = Endpoint::new("api.example.com", 443).expect("a host and a port stand");
    egress.endpoint(endpoint.with_rules(rules));
    let credential = replace(Placement::Bearer, "API_TOKEN", |_| {
        Ok(std::env::var("API_TOKEN").ok().map(Secret::new))
    });
    egress.credential(Arc::new(credential.expect("a placeholder and a header stand")));
})?;
```
