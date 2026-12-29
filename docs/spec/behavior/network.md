# Network

How a Host App hands the guest the network. Each named egress entry is one Grant, seals with the Sandbox, and is replaceable for one invocation.

```
sandbox.egress(name, entry) ─ sealed at the first invocation
ctx.egress(name, ...)       ─ replaces it for that invocation only
each invocation ─ Grants ─> runtime ─ wasi:sockets, wasi:http ─> guest
```

### Why these scenarios

An entry is a registration, as a mount is, so it is refused once the Sandbox is sealed. A name means one entry, as a path means one mount. A Context replaces an entry by its name but never adds one. An endpoint is data, so its defaults are what an endpoint written without them reaches.

```
endpoint "api.example.com", port: 443
  protocol  -> :http
  addresses -> [:public]
```

## Includes

- `test/e2e/test_context_replacements_at_once.rb`
- `test/e2e/test_egress.rb`
- `test/e2e/test_egress_builder.rb`
- `test/e2e/test_egress_entry_text.rb`
- `test/e2e/test_egress_wildcard.rb`
- `test/e2e/test_network_tcp.rb`
- `test/e2e/test_network_call_counts.rb`
- `test/e2e/test_network_dial_counts.rb`
- `test/e2e/test_network_tcp_cruby.rb`
- `test/e2e/test_network_tcp_arguments.rb`
- `test/e2e/test_network_tcp_send.rb`
- `test/e2e/test_network_own_end.rb`
- `test/e2e/test_network_socket_io.rb`
- `test/e2e/test_network_socket_numbers.rb`
- `test/e2e/test_network_socket_io_edges.rb`
- `test/e2e/test_network_descriptors.rb`
- `test/e2e/test_network_socket_open.rb`
- `test/e2e/test_network_socket_order_cruby.rb`
- `test/e2e/test_network_frozen_buffer_cruby.rb`
- `test/e2e/test_network_socket_corners_cruby.rb`
- `test/e2e/test_network_lookup_arguments_cruby.rb`
- `test/e2e/test_network_lookup_ints_cruby.rb`
- `test/e2e/test_network_addrinfo_array_cruby.rb`
- `test/e2e/test_network_addrinfo_kinds.rb`
- `test/e2e/test_network_socket_constants_cruby.rb`
- `test/e2e/test_network_socket_args_cruby.rb`
- `test/e2e/test_network_socket_nonblock.rb`
- `test/e2e/test_network_socket_wait.rb`
- `test/e2e/test_network_socket_direct.rb`
- `test/e2e/test_network_socket_lengths.rb`
- `test/e2e/test_network_socket_chars.rb`
- `test/e2e/test_network_to_str.rb`
- `test/e2e/test_network_socket_shutdown.rb`
- `test/e2e/test_network_socket_finished.rb`
- `test/e2e/test_network_socket_ends.rb`
- `test/e2e/test_network_socket_addrinfo.rb`
- `test/e2e/test_network_addrinfo.rb`
- `test/e2e/test_network_addrinfo_hosts.rb`
- `test/e2e/test_network_addrinfo_inspect.rb`
- `test/e2e/test_network_socket_tcp.rb`
- `test/e2e/test_network_socket_edges_cruby.rb`
- `test/e2e/test_network_socket_options.rb`
- `test/e2e/test_network_socket_options_cruby.rb`
- `test/e2e/test_network_names.rb`
- `test/e2e/test_network_exhausted_host.rb`
- `test/e2e/test_network_http.rb`
- `test/e2e/test_network_http_body_failure.rb`
- `test/e2e/test_network_http_response_failure.rb`
- `test/e2e/test_network_http_body_timeout.rb`
- `test/e2e/test_network_http_early_response.rb`
- `test/e2e/test_network_run_end.rb`
- `test/e2e/test_network_http_refused_body.rb`
- `test/e2e/test_network_http_cruby.rb`
- `test/e2e/test_network_http_dest.rb`
- `test/e2e/test_network_http_edges.rb`
- `test/e2e/test_network_http_empty_body.rb`
- `test/e2e/test_network_http_headers.rb`
- `test/e2e/test_network_http_malformed.rb`
- `test/e2e/test_network_http_methods.rb`
- `test/e2e/test_network_http_session.rb`
- `test/e2e/test_network_http_timeout.rb`
- `test/e2e/test_network_http_policy.rb`
- `test/e2e/test_network_header_rewrites.rb`
- `test/e2e/test_network_http_denial.rb`
- `test/e2e/test_network_http_request.rb`
- `test/e2e/test_network_http_uri.rb`
- `test/e2e/test_network_https.rb`
- `test/e2e/test_network_https_credentials.rb`
- `test/e2e/test_network_https_tls_failure.rb`
- `test/e2e/test_network_credential_objects.rb`
- `test/e2e/test_network_udp.rb`
- `test/e2e/test_network_mock.rb`
- `test/e2e/test_network_mock_names.rb`
- `test/e2e/test_network_mock_rebinding.rb`
- `test/e2e/test_network_mock_failures.rb`
- `test/e2e/test_network_mock_udp.rb`
- `test/e2e/test_network_mock_https.rb`
- `test/e2e/test_network_os_trust_store.rb`
- `test/e2e/test_network_mock_pair.rb`
- `test/e2e/test_network_mock_pair_forked.rb`
- `test/e2e/test_network_open_connections.rb`
- `test/e2e/test_network_udp_cruby.rb`
- `test/e2e/test_network_udp_flags.rb`
- `test/e2e/test_network_udp_peerless.rb`
- `test/e2e/test_network_udp_named.rb`
- `test/e2e/test_network_forked.rb`
- `test/e2e/test_network_udp_nonblock.rb`
- `test/e2e/test_network_udp_wait.rb`
- `test/parity/test_network.rb`
- `test/unit/catalog/test_egress.rb`
- `test/unit/catalog/test_egress_credential.rb`
- `test/unit/catalog/test_egress_rule.rb`
- `crates/kobako/tests/integration/egress.rs`
- `crates/kobako-runtime/src/egress.rs`
- `crates/kobako-runtime/src/egress/builder.rs`
- `crates/kobako-runtime/src/egress/ruleset.rs`
- `crates/kobako-runtime/src/errno.rs`
- `crates/kobako-runtime/src/net/socket.rs`
- `crates/kobako-runtime/src/net/tcp.rs`
- `crates/kobako-runtime/src/net/http.rs`
- `crates/kobako-runtime/src/net/namespace.rs`
- `crates/kobako-runtime/src/net/nameserver.rs`
- `crates/kobako-runtime/src/net/l7_proxy.rs`
- `crates/kobako-runtime/src/net/connections.rs`
- `crates/kobako-runtime/src/net/lookup.rs`
- `crates/kobako-runtime/src/net/mock.rs`
- `crates/kobako-runtime/src/net/resolv.rs`
- `crates/kobako-runtime/src/net/resolv/stub/tests.rs`
- `crates/kobako-runtime/src/net/udp.rs`
- `crates/kobako-runtime/src/reactor.rs`
- `crates/kobako-wasmtime/src/preview2/http.rs`
- `crates/kobako-wasmtime/src/preview2/sockets.rs`
- `crates/kobako-wasmtime/tests/integration/network_stack.rs`

## `NW-001` An entry after the first invocation is refused

| Attribute | Value |
| --- | --- |
| relates | `MT-002` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox that has run an invocation |
| When | an egress entry is given to it |
| Then | the entry is refused |

## `NW-002` A name given twice is refused

| Attribute | Value |
| --- | --- |
| relates | `MT-004` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with an egress entry named `github` |
| When | another entry named `github` is given to it |
| Then | the second entry is refused |

## `NW-003` A name and a mount path never meet

| Attribute | Value |
| --- | --- |
| relates | `NW-002`, `MT-004` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a Filesystem mounted at `/data` |
| When | an egress entry named `/data` is given to it |
| Then | both stand, each judged only against its own kind |

## `NW-004` A runtime presenting no network refuses the entry

| Attribute | Value |
| --- | --- |
| relates | `MT-006` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox over a runtime that supports no network |
| When | an egress entry is given to it |
| Then | the entry is refused as a setup failure |

## `NW-005` A Context cannot replace a name the Sandbox never declared

| Attribute | Value |
| --- | --- |
| relates | `MT-010` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with no egress entry named `other` |
| When | an invocation's Context replaces the entry named `other` |
| Then | the override is refused before the guest runs |

## `NW-006` A Context replaces an entry for its invocation only

| Attribute | Value |
| --- | --- |
| relates | `MT-009` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with an egress entry named `api` |
| When | an invocation's Context replaces the entry named `api` |
| Then | that invocation receives the replacement, and the next receives the Sandbox's own |

## `NW-007` An endpoint reaches HTTP and public addresses unless written otherwise

| Step | Statement |
| --- | --- |
| Given | an endpoint written with only a host and a port |
| When | its protocol and its addresses are read |
| Then | the protocol is HTTP and the addresses are the public set |

## `NW-008` An empty name or a malformed endpoint is refused

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an entry is given an empty name. An endpoint is given an empty host or a port outside 1 to 65535 |
| Then | the entry is refused as the Host App's argument error, an endpoint of the Host App's own class too |

## `NW-009` Without the network, creating a socket answers access-denied

| Attribute | Value |
| --- | --- |
| refines | `RT-067` |

| Step | Statement |
| --- | --- |
| Given | a guest with no egress entry |
| When | it creates a TCP socket through `wasi:sockets` |
| Then | the call answers `access-denied` at once, as wasmtime-wasi's host with sockets disallowed does |

## `NW-010` The guest's network is one handle it may drop

| Step | Statement |
| --- | --- |
| Given | a guest |
| When | it asks `instance-network` for its network and drops the handle |
| Then | the drop succeeds, and dropping it again traps |

## `NW-011` Without the network, a TCPSocket raises EACCES

| Attribute | Value |
| --- | --- |
| refines | `NW-009` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with no egress entry |
| When | the script opens a `TCPSocket` to an address, and one to a name |
| Then | the address raises `Errno::EACCES`, as CRuby's does where `socket()` is denied. The name raises `Socket::ResolutionError` for `EAI_FAIL`, as a lookup that fails for good does |

## `NW-012` Each address falls in one address set

| Step | Statement |
| --- | --- |
| Given | an address the guest may reach |
| When | its address set is read |
| Then | IANA's registries class it public, private, local, metadata, or reserved; an IPv6 address carrying an IPv4 one is that IPv4 |

## `NW-013` A literal address passes only an endpoint naming it

| Attribute | Value |
| --- | --- |
| relates | `NW-007` |

| Step | Statement |
| --- | --- |
| Given | entries whose endpoints name an address and a prefix |
| When | the guest connects to a literal address |
| Then | only an address an endpoint's host holds, at its port and protocol, passes; any other is refused |

## `NW-014` Metadata and reserved addresses never open

| Attribute | Value |
| --- | --- |
| refines | `NW-013` |

| Step | Statement |
| --- | --- |
| Given | an endpoint naming a metadata or a reserved address |
| When | the guest connects to that address |
| Then | the connection is refused, since kobako's fixed sets sit in no entry |

## `NW-015` An HTTP endpoint admits no raw TCP

| Attribute | Value |
| --- | --- |
| refines | `NW-013` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming an address |
| When | the guest opens raw TCP to that address and port |
| Then | the connection is refused, so its rules cannot be framed around |

## `NW-016` A TCPSocket to an endpoint's address carries bytes both ways

| Attribute | Value |
| --- | --- |
| relates | `NW-013` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a loopback address and port with a server listening |
| When | the script opens a `TCPSocket` there, writes, closes its write side, and reads |
| Then | the server receives the bytes, and the script reads the server's answer up to its close |

## `NW-017` A TCPSocket no endpoint admits raises Errno::EACCES

| Attribute | Value |
| --- | --- |
| refines | `NW-013` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a different port than the one the script reaches |
| When | the script opens a `TCPSocket` to that address and port |
| Then | it raises `Errno::EACCES`, as a denied `connect` does on Linux |

## `NW-018` Any entry's connect policy refuses what the endpoints allow

| Attribute | Value |
| --- | --- |
| refines | `NW-013` |

| Step | Statement |
| --- | --- |
| Given | an endpoint admitting an address, and entries whose connect policies judge it |
| When | the guest connects to that address |
| Then | each policy sees the host the guest named, its port, and its protocol. One refusal answers `EACCES`, and nothing is dialed |

## `NW-019` A Wasm Driver's security module refuses before an entry's policy

| Attribute | Value |
| --- | --- |
| refines | `NW-018` |

| Step | Statement |
| --- | --- |
| Given | a Wasm Driver built with a security module refusing every connect |
| When | the guest connects to an address an endpoint admits |
| Then | the connect answers `EACCES` before any entry's policy is asked, as Linux stacks its modules |

## `NW-020` A builder adds its endpoints and policies to the entry it is given

| Attribute | Value |
| --- | --- |
| relates | `NW-018` |

| Step | Statement |
| --- | --- |
| Given | an entry, and a builder adding an endpoint and a connect policy to it |
| When | the built entry is read |
| Then | its endpoints are the entry's then the builder's, and either's connect policy refusing refuses |

## `NW-021` A Ruby connect policy refuses a TCPSocket the endpoints allow

| Attribute | Value |
| --- | --- |
| refines | `NW-018` |

| Step | Statement |
| --- | --- |
| Given | an entry's `connect?`, or a `policy(:connect)` block, beside an endpoint admitting an address |
| When | the script opens a `TCPSocket` there |
| Then | the policy is handed a `Kobako::Egress::Connection`. A falsy answer raises `Errno::EACCES` in the script |

## `NW-022` A full open connection limit answers EAGAIN

| Attribute | Value |
| --- | --- |
| relates | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | an invocation whose sockets, requests, and lookups fill its open connection limit, or the process's |
| When | the guest connects once more |
| Then | the connect answers `EAGAIN`, never a Trap, and dials nothing. A socket released gives its place back, and a forked child starts from none. A connection still sending, its request released or its invocation over, keeps its place until it closes |

## `NW-023` A frozen clock beside a socket elapses in host time

| Attribute | Value |
| --- | --- |
| refines | `RT-338` |

| Step | Statement |
| --- | --- |
| Given | a guest at the strongest profile with the network |
| When | it polls a silent socket beside a clock fifty milliseconds out |
| Then | the clock answers once fifty milliseconds of host time pass, since a host-side producer takes host time |

## `NW-024` A name no endpoint names answers as NXDOMAIN unasked

| Attribute | Value |
| --- | --- |
| relates | `NW-013` |

| Step | Statement |
| --- | --- |
| Given | endpoints naming an exact name and a wildcard, and a `resolve?` policy refusing one name |
| When | the guest looks up a name no endpoint names, the refused name, or the wildcard's own apex |
| Then | each answers `name-unresolvable`, as NXDOMAIN does, and no query reaches the resolver |

## `NW-025` A name connects through its virtual address to where its endpoint leads

| Attribute | Value |
| --- | --- |
| relates | `NW-024` |

| Step | Statement |
| --- | --- |
| Given | a name its lookup handed one virtual address for each real address, from the bottom of `198.18.0.0/15`. A real address the resolver repeats takes one |
| When | the guest connects to one of those virtual addresses |
| Then | the one real address it stands for is dialed, as cgroup `connect4` rewrites one destination. A real IPv6 address stands behind a virtual one alike, so the guest reaches it without IPv6. The endpoint's `addresses` must lead to it, so an endpoint leading only to public addresses refuses a local one |

## `NW-026` A virtual address no lookup handed out is refused

| Attribute | Value |
| --- | --- |
| refines | `NW-025` |

| Step | Statement |
| --- | --- |
| Given | a guest that looked up no name |
| When | it connects to an address in the virtual range |
| Then | the connect answers `EACCES`, as any refused destination does, and nothing is dialed |

## `NW-027` A connect dials what the lookup answered

| Attribute | Value |
| --- | --- |
| refines | `NW-025` |

| Step | Statement |
| --- | --- |
| Given | a name whose lookup answered one address, then the resolver changes its answer |
| When | the guest connects to the name's virtual address |
| Then | the address the lookup answered is dialed. The name is never resolved again, so rebinding has no second answer to use |

## `NW-028` The host's own address is local

| Attribute | Value |
| --- | --- |
| refines | `NW-025` |

| Step | Statement |
| --- | --- |
| Given | a name resolving to one of the host's own addresses, whatever registry classes it |
| When | the guest connects through an endpoint leading only to public addresses |
| Then | the connect is refused, since the host's addresses fall in `local`, as Linux's `local` table holds them |

## `NW-029` A wildcard endpoint leads only to public addresses or a CIDR

| Attribute | Value |
| --- | --- |
| relates | `NW-024` |

| Step | Statement |
| --- | --- |
| Given | a wildcard endpoint whose `addresses` name `private` or `local` |
| When | the ruleset compiles |
| Then | it is refused, since a guest-controlled name beneath the wildcard could reach them; `public` and a CIDR stand. The invocation compiling it fails as the Host App's argument error, never a trap. Ruby raises `ArgumentError`, and Rust answers `Error::Argument`. The ruleset compiles once |

## `NW-030` Without the network, a lookup answers permanent-resolver-failure

| Attribute | Value |
| --- | --- |
| refines | `NW-009` |

| Step | Statement |
| --- | --- |
| Given | a guest with no egress entry |
| When | it looks up a name through `wasi:sockets` |
| Then | the call answers `permanent-resolver-failure` at once, as a host with no resolver does |

## `NW-031` A socket connected through a virtual address reads it back as its peer

| Attribute | Value |
| --- | --- |
| refines | `NW-025` |

| Step | Statement |
| --- | --- |
| Given | a name an endpoint names, looked up through `ip-name-lookup` |
| When | the guest connects through a virtual address the lookup hands out |
| Then | `remote-address` answers that virtual address, as cgroup `getpeername4` maps a real peer back |

## `NW-032` A TCPSocket tries each address a name leads to in turn

| Attribute | Value |
| --- | --- |
| refines | `NW-025` |

| Step | Statement |
| --- | --- |
| Given | a name answering two addresses through a `tcp` endpoint leading only to the second, with a server there |
| When | the script opens a `TCPSocket` to the name |
| Then | the lookup hands out a virtual address for each. The socket connects through the second after the first is refused, as CRuby's `TCPSocket.new` tries each address. A single connect dials one destination, as Linux's does |

## `NW-033` A TCPSocket reaches a name and shows its virtual address

| Attribute | Value |
| --- | --- |
| refines | `NW-031` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming `localhost` and leading to `local`, with a server listening |
| When | the script opens a `TCPSocket` to `localhost`, writes, and reads |
| Then | the bytes round-trip, and `peeraddr` shows the virtual address, where CRuby shows the real one |

## `NW-034` A TCPSocket to a name no endpoint names raises Socket::ResolutionError

| Attribute | Value |
| --- | --- |
| refines | `NW-024` |

| Step | Statement |
| --- | --- |
| Given | entries whose endpoints name no such name |
| When | the script opens a `TCPSocket` to it |
| Then | it raises `Socket::ResolutionError`, a `SocketError`, with Linux's `getaddrinfo` words and its `EAI_NONAME` code, as CRuby does |

## `NW-036` A Ruby resolve policy refuses a name an endpoint names

| Attribute | Value |
| --- | --- |
| refines | `NW-024` |

| Step | Statement |
| --- | --- |
| Given | an entry's `resolve?`, or a `policy(:resolve)` block, beside an endpoint naming a name |
| When | the script opens a `TCPSocket` to that name, in any case or with a trailing dot |
| Then | the policy is handed the name lowercase with no trailing dot. A falsy answer raises `Socket::ResolutionError` |

## `NW-037` A request to an HTTP endpoint reads back the response

| Attribute | Value |
| --- | --- |
| relates | `NW-025` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a name and leading to `local`, with a server listening |
| When | the guest sends a request to that authority, in any case |
| Then | the request line reaches the server, and the guest reads back the status, the headers, and the body |

## `NW-038` A request no HTTP endpoint names is denied unsent

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |

| Step | Statement |
| --- | --- |
| Given | entries whose only endpoint is a `tcp` one |
| When | the guest sends a request to its authority, to a name no endpoint names, or to a virtual address |
| Then | each answers `Denied`, and nothing reaches the server |

## `NW-039` Without the network, a request answers HTTP-request-denied

| Attribute | Value |
| --- | --- |
| refines | `NW-009` |

| Step | Statement |
| --- | --- |
| Given | a guest with no egress entry |
| When | it hands a request to `outgoing-handler` |
| Then | the call answers `HTTP-request-denied` at once, doing nothing first |

## `NW-040` A request built through wasi:http reads back the response

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a server's address |
| When | the guest builds a GET through `wasi:http`, hands it to `outgoing-handler`, and reads the response |
| Then | the server reads the request line. The guest reads the status, a header by any case, and the body to its end |

## `NW-041` A forbidden header or a response's header cannot be set

| Attribute | Value |
| --- | --- |
| relates | `NW-040` |

| Step | Statement |
| --- | --- |
| Given | a guest building headers through `wasi:http` |
| When | it sets `host`, `content-length`, a name that is no token, or a header of a response |
| Then | the first two answer `forbidden`, the name `invalid-syntax`, and the response's header `immutable`; the seam frames the body itself |

## `NW-042` A script's Net::HTTP reaches a server an HTTP endpoint names

| Attribute | Value |
| --- | --- |
| refines | `NW-040` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a loopback server's address and port |
| When | the script sends a GET with a header, or a POST with a body, through `Net::HTTP` |
| Then | the server reads the path, the header, and the body. The script reads the code, message, body, and headers as CRuby's `Net::HTTPResponse` gives them |

## `NW-043` A Net::HTTP request no endpoint admits raises what CRuby would

| Attribute | Value |
| --- | --- |
| refines | `NW-042` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose endpoints name no such authority, or one with no egress entry |
| When | the script sends a request through `Net::HTTP` |
| Then | it raises `Errno::EACCES` wrapped as CRuby wraps a failed open |

## `NW-044` An HTTP endpoint's rules admit only what they allow

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `NW-219`, `NW-242`, `NW-244` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint allowing GET on `/repos/**` and denying `/repos/*/secrets`, and one with no rules |
| When | the guest sends requests by several methods and paths |
| Then | only an allowed method and path that no rule denies passes. A path servers may split or normalize differently is refused. A denied path stays refused in another case, percent-encoded, or with a trailing slash, as a server routes each alike. An endpoint with no rules passes any request HTTP lets the proxy send |

## `NW-045` A request policy sees the request and refuses it unsent

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |

| Step | Statement |
| --- | --- |
| Given | an entry's request policy beside an `http` endpoint |
| When | the guest sends a request with a header |
| Then | the policy sees the authority, method, scheme, path with no query, and the query. It sees each header in the order sent, its name in lower case beside its value. It sees the body only when the guest finished it within 64 KiB before the request left. Its refusal answers `Denied`, and nothing is sent |

## `NW-046` A Ruby endpoint's rules refuse a request they do not allow

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |

| Step | Statement |
| --- | --- |
| Given | a `#network` block whose endpoint allows only GET on `/repos/**` |
| When | the script sends a GET and a POST there through `Net::HTTP` |
| Then | the GET reaches the server, and the POST raises `Errno::EACCES` |

## `NW-047` A Ruby request policy is handed the request

| Attribute | Value |
| --- | --- |
| refines | `NW-045` |

| Step | Statement |
| --- | --- |
| Given | a `policy(:request)` block beside an `http` endpoint |
| When | the script sends a POST with a query, a header, and a short body through `Net::HTTP` |
| Then | the block is handed a `Kobako::Egress::Request`. It holds the method, scheme, path, query, headers as name and value pairs, and the body as a frozen String. A falsy answer raises `Errno::EACCES` |

## `NW-048` An HTTPS request opens TLS before any HTTP

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a server that speaks only clear text |
| When | the guest sends a request there over `https` |
| Then | the server reads a TLS handshake record first. The request fails as a TLS protocol error, never sent in clear |

## `NW-049` A script's TLS to a server speaking clear raises OpenSSL::SSL::SSLError

| Attribute | Value |
| --- | --- |
| refines | `NW-048` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a server that answers in clear |
| When | the script sends a request through `Net::HTTP` with `use_ssl: true` |
| Then | it raises `OpenSSL::SSL::SSLError`, an `OpenSSL::OpenSSLError`, as CRuby's does |

## `NW-050` A credential binds only to HTTPS, its exact host, and an allowed path

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |

| Step | Statement |
| --- | --- |
| Given | an entry binding a bearer credential to an exact host whose rules allow one path, beside a wildcard endpoint |
| When | the guest sends requests carrying the placeholder in several ways |
| Then | only HTTPS to the exact host on an allowed, unambiguous path carries the secret. The placeholder must sit in the credential's header |

## `NW-051` A credential's header replaces every value the guest sent in it

| Attribute | Value |
| --- | --- |
| refines | `NW-050` |

| Step | Statement |
| --- | --- |
| Given | a credential's header bound to a request |
| When | the outbound seam builds the request's headers, the guest having sent that header twice beside another header |
| Then | the credential's value goes once in place of both values the guest sent. The other header goes as sent, and the secret prints as a mask |

## `NW-052` A credential is never set on a request in clear

| Attribute | Value |
| --- | --- |
| refines | `NW-050` |

| Step | Statement |
| --- | --- |
| Given | a `#network` block binding a bearer credential to a loopback endpoint |
| When | the script sends the placeholder over plain HTTP through `Net::HTTP` |
| Then | the server reads the placeholder unchanged, and the credential is never asked for its value |

## `NW-053` A datagram round-trips with one peer

| Attribute | Value |
| --- | --- |
| relates | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket connected to a loopback peer |
| When | it sends a datagram, and the peer answers one longer than the read |
| Then | the peer hears the datagram. The read takes one datagram cut to the buffer, and the rest of it is gone |

## `NW-054` A datagram stream passes only a UDP endpoint

| Attribute | Value |
| --- | --- |
| refines | `NW-013` |

| Step | Statement |
| --- | --- |
| Given | a `udp` endpoint naming one address and a `tcp` endpoint naming another |
| When | the guest opens a datagram stream to each |
| Then | the first passes, and the second answers `EACCES`, since an endpoint's protocol bounds what reaches it |

## `NW-055` A UDP socket streams only with a peer it names

| Attribute | Value |
| --- | --- |
| refines | `NW-053` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket in a network whose `udp` endpoint names a loopback peer |
| When | it binds a fixed port, streams with no peer, then streams with the peer |
| Then | the bind and the peerless stream answer `access-denied`. The datagram stream to the peer carries datagrams both ways |

## `NW-056` A UDPSocket carries a datagram both ways with the peer it connects to

| Attribute | Value |
| --- | --- |
| refines | `NW-055` |

| Step | Statement |
| --- | --- |
| Given | a `#network` block naming a loopback peer as a `udp` endpoint |
| When | the script binds a `UDPSocket` to port 0, connects it to the peer twice, sends, and calls `recvfrom` |
| Then | it reads the peer's answer and the peer's address as CRuby's `["AF_INET", port, host, host]`. A connect passes after a bind or an earlier connect |

## `NW-057` A UDPSocket with no named peer raises what Linux would

| Attribute | Value |
| --- | --- |
| refines | `NW-055` |

| Step | Statement |
| --- | --- |
| Given | a `UDPSocket` no `connect` has named a peer for |
| When | the script binds a chosen port, sends with no address, sends to an address, then binds port `0` |
| Then | the bind raises `Errno::EACCES` and the first send `Errno::EDESTADDRREQ`. The send to an address raises `Errno::EACCES`, and the bind to port `0` passes |

## `NW-058` A response body past the buffer streams as the guest reads

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |

| Step | Statement |
| --- | --- |
| Given | a server answering with a body several times the socket buffer |
| When | the guest reads the body as it arrives |
| Then | it reads every byte in order, and the body waiting for the guest never passes one socket buffer |

## `NW-059` A run past its connection limit answers EAGAIN

| Attribute | Value |
| --- | --- |
| refines | `NW-022` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose `connection_limit` an invocation's lookups, dials, and requests already spent, the failed ones too |
| When | the guest connects once more, though each earlier connection closed |
| Then | the connect answers `EAGAIN`, never a Trap, and dials nothing. Each attempt was counted before it left the host, as a Worker counts a subrequest |

## `NW-060` A Rust Host App moves the process's open connection limit

| Attribute | Value |
| --- | --- |
| refines | `NW-022` |

| Step | Statement |
| --- | --- |
| Given | the process's open connections, holding some open |
| When | a Rust Host App lowers its limit below what is open, then lifts it |
| Then | each open connection stays open and the next is refused, until the lifted limit admits it. The limit starts lifted, so only the Host App bounds what its Sandboxes hold together |

## `NW-061` A script's Net::HTTP streams a body through a block

| Attribute | Value |
| --- | --- |
| refines | `NW-042` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a server whose body is larger than the guest's `memory_limit` |
| When | the script reads it through `read_body` in `request`'s block, or through `get`'s block |
| Then | each chunk reaches the block in order and the run stays within its memory. A second `read_body` raises `IOError` as CRuby's does. `body` after a streamed read answers `nil`, where CRuby answers a `Net::ReadAdapter` |

## `NW-062` A script's Net::HTTP helpers answer as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-042` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer |
| When | the script builds a request with `basic_auth` and `set_form_data`, sends it, and reads the response's helpers |
| Then | the server reads the form and the Basic credentials. `content_type`, `key?`, `delete`, `content_length`, `header`, and `code_type` answer as CRuby's, and `http_version` answers `"1.1"` |

## `NW-063` A failed response's value raises what CRuby raises

| Attribute | Value |
| --- | --- |
| refines | `NW-042` |

| Step | Statement |
| --- | --- |
| Given | a server answering a client or server error |
| When | the script calls `value` on the response |
| Then | it raises the `Net::HTTPExceptions` error CRuby raises for that family, carrying the response |

## `NW-064` A wasi:http parent dropped while its child lives traps

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |

| Step | Statement |
| --- | --- |
| Given | an `outgoing-body` whose `output-stream` the guest still holds |
| When | it drops or finishes the body |
| Then | the call traps, as the WIT traps a parent dropped before its child. Once the stream is dropped, the body finishes |

## `NW-065` A script's TCPSocket is an IO that IO.select waits on

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers once the script closes its write side |
| When | the script selects the socket to read, closes its write side, and selects again. Then it selects `$stdout` and the socket to write |
| Then | `TCPSocket` descends from `IPSocket`, `BasicSocket`, and `IO`, and its `fileno` is an Integer. The first select times out with `nil`. The second answers the socket readable, and the third answers both writable |

## `NW-066` An IPv6 family or literal raises Errno::EAFNOSUPPORT

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | an egress entry, and a guest that speaks only IPv4 |
| When | the script opens a `TCPSocket` to `::1`, or a `UDPSocket` of `Socket::AF_INET6` |
| Then | each raises `Errno::EAFNOSUPPORT`, as Linux refuses a family it does not carry |

## `NW-067` A script's TCPSocket takes CRuby's call shapes

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers once the script closes its write side |
| When | the script connects with `connect_timeout:`, writes several strings in one call, and reads with `gets(sep)` and `readpartial(n, buf)` |
| Then | each answers as CRuby's does. A local port the script chooses raises `Errno::EACCES`, and an unknown keyword raises `ArgumentError`. A literal address reads no `resolv_timeout:`, as CRuby reads it only for a name. A connect refused at once reads no `connect_timeout:`, as CRuby reads it only once a connect waits |

## `NW-068` A script's Net::HTTP raises Net::ReadTimeout past its read timeout

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer that accepts and never answers |
| When | the script sends a GET with `read_timeout` set to a tenth of a second |
| Then | it raises `Net::ReadTimeout`, a `Timeout::Error`, once the limit passes. Each timeout starts at 60 seconds, as CRuby's does. The host bounds the connect by `open_timeout`, raising `Net::OpenTimeout`, and the head by `read_timeout` |

## `NW-069` A socket past the open file limit answers new-socket-limit

| Attribute | Value |
| --- | --- |
| relates | `RT-341` |

| Step | Statement |
| --- | --- |
| Given | an egress entry, and a guest holding as many files as its open file limit allows |
| When | it creates a TCP or a UDP socket. With one file left, it creates a TCP socket and connects it |
| Then | the full limit answers `new-socket-limit`, which the guest raises as `Errno::EMFILE`, as Linux's `socket()` answers. With one file left, the socket connects and hands out its streams, as Linux's `connect` takes no fd. Nothing traps |

## `NW-070` A UDP socket's failure is answered once

| Attribute | Value |
| --- | --- |
| refines | `NW-053` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket whose peer's port is closed |
| When | it sends a datagram and then reads twice |
| Then | the first read answers ECONNREFUSED and the second reads on, as Linux's `sock_error` clears the error it reports |

## `NW-071` An outgoing body dropped unfinished fails its request

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |

| Step | Statement |
| --- | --- |
| Given | a request whose `outgoing-body` the guest holds, handed to `handle` |
| When | the guest drops the body without finishing it |
| Then | the response's future answers `HTTP-protocol-error`, as wasmtime-wasi-http aborts the body, rather than wait on |

## `NW-072` A datagram send past its permit traps

| Attribute | Value |
| --- | --- |
| refines | `NW-053` |

| Step | Statement |
| --- | --- |
| Given | an outgoing datagram stream with its peer |
| When | the guest sends before any `check-send`, then after one, then again |
| Then | the first and the last trap, as `udp.wit` says a send past the permit must, and the middle one sends. `check-send` permits sixteen while the queue has room, as wasmtime-wasi's does |

## `NW-073` A blocking write past 4096 bytes traps

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a connected socket's output stream |
| When | the guest hands `blocking-write-and-flush` 4097 bytes, then 4096 |
| Then | the first traps, as `io.wit` bounds the call, and the second writes |

## `NW-074` A host failure answers the code wasmtime-wasi gives it

| Attribute | Value |
| --- | --- |
| relates | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a host socket failure with a POSIX name, on any host |
| When | the Wasm Driver answers it as a `wasi:sockets` error code |
| Then | EPIPE answers `unknown`, EADDRINUSE `address-in-use`, and ECONNRESET `connection-reset`, as wasmtime-wasi's preview2 maps them. ENETDOWN, EHOSTDOWN, and ENONET answer `remote-unreachable` and ENOBUFS `out-of-memory`, each read from the host's errno where no kind names it. EMFILE and ENFILE answer `new-socket-limit`, and EMSGSIZE `datagram-too-large`. EDESTADDRREQ answers `invalid-state` and ENOPROTOOPT `not-supported`. EAGAIN answers `would-block` and EINVAL `invalid-argument`, as a file's failure does |

## `NW-075` An endpoint names an IDN by its A-label

| Attribute | Value |
| --- | --- |
| refines | `NW-033` |

| Step | Statement |
| --- | --- |
| Given | endpoints written as an IDN, and as a wildcard over one |
| When | the guest looks up the A-label of a name each covers |
| Then | each endpoint names it, since an endpoint is judged in the form the guest's lookup is. Both drop the root's one trailing dot, and both refuse a name left ending in an empty label |

## `NW-076` A credential's placeholder is replaced inside a Basic pair

| Attribute | Value |
| --- | --- |
| refines | `NW-051` |

| Step | Statement |
| --- | --- |
| Given | a credential bound to the `authorization` header |
| When | a request carries `Basic` and a pair encoding the placeholder |
| Then | the pair is decoded, the placeholder replaced, and the pair encoded again, as OpenShell's does. A pair without it goes as sent |

## `NW-077` A request is judged once, in order, and never over IPv6

| Attribute | Value |
| --- | --- |
| refines | `NW-021` |

| Step | Statement |
| --- | --- |
| Given | an entry with endpoints, policies, and a credential |
| When | the guest sends a request a connect hook refuses, and one to an IPv6 authority an endpoint names |
| Then | the entry's endpoints were read once. No resolve policy is asked once a hook refused. The hooks judge the IPv6 one as a socket's connect does. It is then refused, as the guest has no IPv6 |

## `NW-078` A duck-typed endpoint takes the defaults and an IPAddr

| Attribute | Value |
| --- | --- |
| relates | `NW-008` |

| Step | Statement |
| --- | --- |
| Given | a Ruby entry whose endpoints are objects answering `host` and `port`, and `addresses` for one of them |
| When | the script sends a request to each |
| Then | the one answering no `addresses` leads only to public addresses, as an endpoint written without them does. The one naming an `IPAddr` speaks `:http` and leads where the prefix covers |

## `NW-079` A script's UDPSocket is an IO that IO.select waits on

| Attribute | Value |
| --- | --- |
| refines | `NW-056` |
| relates | `NW-065` |

| Step | Statement |
| --- | --- |
| Given | a UDP endpoint naming a loopback peer |
| When | the script selects a new `UDPSocket` to write and writes to it. Then it connects the socket to the peer and writes two strings |
| Then | `UDPSocket` descends from `IPSocket`, `BasicSocket`, and `IO`, and its `fileno` is an Integer. The select answers the socket writable. The first write raises `Errno::EDESTADDRREQ`, as CRuby's does. The peer reads the two strings as one datagram |

## `NW-080` A script's TCPSocket carries no TLS of its own

| Attribute | Value |
| --- | --- |
| relates | `NW-048`, `NW-065` |

| Step | Statement |
| --- | --- |
| Given | a guest holding an egress Grant |
| When | the script names `OpenSSL::SSL::SSLSocket` to wrap a `TCPSocket` |
| Then | it raises `NameError`, where CRuby wraps the socket, since the guest has no TLS stack. TLS reaches the script only through an `https` request, which the host ends |

## `NW-081` A header list past its room traps

| Attribute | Value |
| --- | --- |
| refines | `NW-041` |

| Step | Statement |
| --- | --- |
| Given | a guest building headers through `wasi:http` |
| When | it appends past 128 KiB of names and values |
| Then | the call traps, as wasmtime's field limit traps, since `header-error` has no case for it |

## `NW-082` An HTTP exchange the guest no longer holds closes its connection

| Attribute | Value |
| --- | --- |
| relates | `NW-040`, `NW-059` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a server that sends a response's head and holds its body open |
| When | the guest drops the response's body without finishing it, or the Invocation ends while the guest holds it |
| Then | the server reads the connection closed, though the guest still holds the response. Nothing of the exchange outlives what the guest holds of it |

## `NW-083` What a network policy raises beyond StandardError ends the run

| Attribute | Value |
| --- | --- |
| refines | `NW-021` |
| relates | `T-282`, `MT-023` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose egress entry's `connect?` policy raises `Interrupt` |
| When | the script opens a `TCPSocket` its endpoint names and rescues every failure |
| Then | the run raises `Interrupt` in the Host App, as a Service's or a mount's `Interrupt` does |

## `NW-084` A datagram past what UDP carries answers datagram-too-large

| Attribute | Value |
| --- | --- |
| refines | `NW-056` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket streaming to the peer its endpoint names |
| When | the guest sends one datagram a byte past what IPv4 UDP carries, to the peer and to another address |
| Then | each send answers `datagram-too-large`, as Linux's `udp_sendmsg` answers `EMSGSIZE`. The size is judged before the address, as wasmtime's `send` judges it |

## `NW-085` A lookup nobody waits for gives its place back at once

| Attribute | Value |
| --- | --- |
| refines | `NW-059` |
| relates | `NW-022`, `NW-218` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose `open_connection_limit` is 1, and a host resolver that has not answered |
| When | a lookup still resolving is dropped, by the guest, by a released request, or by its invocation's end |
| Then | the resolver's query is cancelled, and the lookup's place returns at once to the invocation's count and the process's. No lookup outlives the invocation that asked, as a process's own `getaddrinfo` ends with it |

## `NW-086` A zero-byte read keeps a UDP socket's datagram

| Attribute | Value |
| --- | --- |
| refines | `NW-053` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket holding a datagram from its peer |
| When | the guest reads zero bytes from the socket's file, then reads again |
| Then | the first read answers zero and takes nothing, as `sock_read_iter` does, and the second reads the datagram |

## `NW-087` A UDP socket answers its failure before what it holds

| Attribute | Value |
| --- | --- |
| refines | `NW-070` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket holding a datagram and a failure its host reported |
| When | the guest polls the socket's file, then reads twice |
| Then | the poll finds IN and ERR. The first read answers the failure, as `__skb_recv_udp` asks `sock_error` first, and the second the datagram |

## `NW-088` A UDP socket connected again keeps its place

| Attribute | Value |
| --- | --- |
| refines | `NW-022` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket connected under a cap of one connection |
| When | it connects to another peer |
| Then | the connect succeeds, since the socket holds the place it took. The second peer hears from the port the first heard, as `__ip4_datagram_connect` repoints a socket |

## `NW-089` An address WASI calls invalid answers invalid-argument before any hook

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a guest holding an egress Grant |
| When | it connects or streams to the unspecified address, port 0, a broadcast, or a multicast address. It binds a TCP and a UDP socket to a multicast address |
| Then | TCP answers `invalid-argument` for each before the socket hooks are asked, as wasmtime's checks answer them. UDP answers it for the unspecified address and port 0 alone, as wasmtime asks UDP. The hooks refuse its multicast bind and its broadcast or multicast peer with `access-denied` |

## `NW-090` A second start while one is under way answers concurrency-conflict

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a TCP socket whose connect started, and a UDP socket whose bind started, neither finished |
| When | the guest starts the same again on each |
| Then | each answers `concurrency-conflict`, as `sockets.wit` names a call made while another is in progress |

## `NW-091` A TCP socket's pollable waits only on its connect

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a TCP socket that never connected, and one whose connect finished with its send buffer full |
| When | the guest blocks on each `subscribe` pollable, and again on the one taken during the connect |
| Then | each answers at once. Only a connect under way as it is polled makes a pollable wait, as wasmtime's does |

## `NW-092` A write past the permit check-write gave traps

| Attribute | Value |
| --- | --- |
| refines | `NW-073` |

| Step | Statement |
| --- | --- |
| Given | a connected socket's output stream, whose `check-write` permitted some bytes |
| When | the guest writes one byte of them, then one more without asking `check-write` again |
| Then | the first write succeeds and the second traps. A permit is for the next write only, as `io.wit` says |

## `NW-093` A request's parts are judged as they are set

| Attribute | Value |
| --- | --- |
| refines | `NW-040` |

| Step | Statement |
| --- | --- |
| Given | a guest building a request through `wasi:http` |
| When | it sets an authority with a bad port, the paths `""` and `"?q"`, and a header with a control byte |
| Then | the authority and the header answer an error as they are set, as wasmtime's do. The paths are taken as `/` and `/?q` |

## `NW-094` A response's header list refuses a change before it reads the change

| Attribute | Value |
| --- | --- |
| refines | `NW-041` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a response's headers, which it cannot change |
| When | it appends a header whose name is no token |
| Then | the append answers `invalid-syntax`, as wasmtime reads a header before it finds the list immutable |

## `NW-095` A script's socket reads through what it holds, as CRuby's IO does

| Attribute | Value |
| --- | --- |
| refines | `NW-065`, `NW-079` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers two lines, and a UDP peer that answers datagrams |
| When | the script reads the TCP socket with `eof?`, `gets(chomp: true)`, `read(n, buf)`, `each_line`, and `readlines`. Then it reads the UDP socket with `read` |
| Then | each answers as CRuby's does, and a call takes what an earlier call held back first. A UDP read shorter than its datagram drops the rest |

## `NW-096` A script's socket has no position, sync, or copy

| Attribute | Value |
| --- | --- |
| refines | `NW-065`, `NW-079` |

| Step | Statement |
| --- | --- |
| Given | a script holding a `TCPSocket` and a `UDPSocket` |
| When | it calls `seek`, `pos`, `fsync`, `advise`, `sync=`, and `dup` on each |
| Then | the position calls raise `Errno::ESPIPE`, the sync calls `Errno::EINVAL`, and `advise` answers `nil`, as Linux does. `sync` reads back what `sync=` set. `dup` and `clone` raise `NoMethodError`, where CRuby copies the socket, since WASI copies no descriptor |

## `NW-097` A reset stream read raises Errno::EIO

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that resets the connection |
| When | the script reads the socket |
| Then | the read raises `Errno::EIO` as wasi-libc maps it, where CRuby's raises `Errno::ECONNRESET`. wasi-libc reads a stream's failure through `filesystem-error-code`, which names no reset |

## `NW-098` A script's UDPSocket refuses what CRuby's refuses

| Attribute | Value |
| --- | --- |
| refines | `NW-079` |
| relates | `NW-066` |

| Step | Statement |
| --- | --- |
| Given | an egress entry, and a guest that speaks only IPv4 |
| When | the script opens a `UDPSocket` of a family other than `Socket::AF_INET`, by number or by name. It opens one of a name no family has. Then it calls `new`, `send`, and `recv` with a wrong argument count |
| Then | the family raises `Errno::EAFNOSUPPORT`, and the unknown name `SocketError`, as `rsock_family_arg` reads each. Each count raises `ArgumentError` naming the range CRuby's takes. `Socket.new` raises `NoMethodError`, where CRuby opens a socket, since a script opens only a `TCPSocket` or a `UDPSocket` |

## `NW-099` A script's port is read as Linux reads a service

| Attribute | Value |
| --- | --- |
| refines | `NW-067` |
| relates | `NW-056` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script opens a `TCPSocket` to the server's port as a String, and as an Integer past 16 bits. Then it names a service |
| Then | the String and the Integer reach the port Linux's `getaddrinfo` reads from them. The service name raises `Socket::ResolutionError` with `EAI_SERVICE`, where CRuby looks it up, since the guest has no services database. A port of 32 bytes raises `ArgumentError`, and an `Addrinfo`'s Integer past an `int` raises `RangeError`, as CRuby's do. Port 0 raises `Errno::EINVAL`, where CRuby's dials it, since WASI calls port 0 invalid |

## `NW-100` A script's TCPSocket bounds its name lookup by resolv_timeout

| Attribute | Value |
| --- | --- |
| refines | `NW-067` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a host the resolver is slow to answer |
| When | the script opens a `TCPSocket` to it with `resolv_timeout:` shorter than the lookup, and again with `fast_fallback: false` |
| Then | the first raises `Errno::ETIMEDOUT`, as CRuby's does. The second connects, as CRuby's path without fast fallback resolves with no timeout |

## `NW-101` A script's peeraddr takes CRuby's reverse lookup flags

| Attribute | Value |
| --- | --- |
| refines | `NW-067` |

| Step | Statement |
| --- | --- |
| Given | a script holding a connected `TCPSocket` |
| When | it calls `peeraddr` with `true`, `:hostname`, `:numeric`, an unknown Symbol, and an Integer |
| Then | the unknown Symbol raises `ArgumentError` and the Integer `TypeError`, as CRuby's do. A lookup asked for answers the address, where CRuby answers the host name, since the guest has no reverse lookup |

## `NW-102` A script's request carries CRuby's default headers

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | an HTTP endpoint naming a peer |
| When | the script sends a GET, and a POST whose body names no content type |
| Then | each carries `accept: */*` and `user-agent: Ruby`, and the POST carries `application/x-www-form-urlencoded`, as CRuby's do. No `accept-encoding` is sent, where CRuby asks for gzip, since the guest decodes no content |

## `NW-103` A response that carries no body answers nil

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | an HTTP endpoint naming a peer |
| When | the script sends a HEAD, and a GET the server answers with 204 or 304 |
| Then | each response's `body` answers `nil`, as CRuby's does |

## `NW-104` A request's headers are taken as CRuby takes them

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | a script building a `Net::HTTP::Get` |
| When | it passes headers padded, `nil`, repeated in another case, and holding CR or LF. Then it sets an Array |
| Then | each answers as CRuby's does. The value is stripped, `nil` is skipped, and the last of a name wins. CR or LF raises `ArgumentError`, and an Array joins with `, ` |

## `NW-105` A header the host writes or WASI refuses raises ArgumentError

| Attribute | Value |
| --- | --- |
| refines | `NW-041` |
| relates | `NW-102` |

| Step | Statement |
| --- | --- |
| Given | an HTTP endpoint naming a peer |
| When | the script sends a request naming `host`, `connection`, or a name that is no token |
| Then | each raises `ArgumentError` before anything is sent, where CRuby sends it. The host writes the authority, so a script names no other host |

## `NW-106` A request's form data is encoded as CRuby encodes it

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | a script holding a `Net::HTTP::Post` |
| When | it calls `set_form_data` with an Array value, a `nil` value, a Symbol, and a separator |
| Then | the body is what `URI.encode_www_form` writes, joined by the separator. The call answers the content type, as CRuby's does |

## `NW-107` A session and a request refuse what CRuby's refuse

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | an HTTP endpoint naming a peer |
| When | the script starts a session twice, finishes one never started, and sends a request holding a body with another |
| Then | the session calls raise `IOError` and the two bodies `ArgumentError`, as CRuby's do. A path that is `nil` or empty raises `ArgumentError` |

## `NW-108` A script's Net::HTTP objects read as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | an HTTP endpoint naming a peer |
| When | the script sets `use_ssl` after `new`, and calls `Net::HTTP.start` with `use_ssl: true`. Then it inspects each object and lists its instance variables |
| Then | the first keeps port 80 and the second takes 443, as CRuby's do. Each `inspect` answers CRuby's form, a response unread within its block as `readbody=false`. No object lists what a method kept for its request, as CRuby keeps that in a block's closure |

## `NW-109` A script's Net::HTTP is a subset without Enumerator

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | an HTTP endpoint naming a peer |
| When | the script calls `each_header` with no block and a request with a relative path. Then it reads a response's `message`, and gets from a server that closes unanswered |
| Then | `each_header` raises `NotImplementedError`, as the guest has no Fiber. The relative path raises `ArgumentError`, where CRuby sends it. `message` answers HTTP/1.1's reason phrase, as WASI carries only the code. The get raises `EOFError` after one connection, where CRuby's `max_retries` sends it again |

## `NW-110` IO.select takes what converts to an IO

| Attribute | Value |
| --- | --- |
| refines | `NW-065` |

| Step | Statement |
| --- | --- |
| Given | a script holding a `TCPSocket`, an object whose `to_io` answers it, and an Integer |
| When | it selects the object, then the Integer in the read set and in the error set. It then selects nothing with no timeout |
| Then | the object is answered ready as it was given. The Integer raises `TypeError` in either set, as CRuby's `IO.select` does. Selecting nothing traps the run, as WASI 0.2's `poll` traps on an empty list, where CRuby's waits forever |

## `NW-111` A Context replaces an entry with what a builder adds to it

| Attribute | Value |
| --- | --- |
| refines | `NW-006` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with an egress entry named `api` |
| When | an invocation's Context replaces it with another entry and a builder adding an endpoint |
| Then | that invocation receives the other entry's endpoints, then the builder's |

## `NW-112` A script's socket reads its own end at the guest's virtual address

| Attribute | Value |
| --- | --- |
| refines | `NW-067`, `NW-079` |
| relates | `NW-031` |

| Step | Statement |
| --- | --- |
| Given | a TCP and a UDP endpoint naming loopback peers |
| When | the script reads `addr` on each socket, the UDP one before it connects, after, and after it connects again. Then it connects to that address |
| Then | each connected socket answers `198.19.255.254` and a port from 32768 up for its protocol, never the host's. A second connect keeps the port. The unconnected one answers `0.0.0.0` port 0, and the connect raises `Errno::EACCES` |

## `NW-113` A socket dropped while its streams live traps

| Attribute | Value |
| --- | --- |
| refines | `NW-016`, `NW-053` |
| relates | `NW-064` |

| Step | Statement |
| --- | --- |
| Given | a connected TCP socket and a streaming UDP socket, each with its streams and a pollable still held |
| When | the guest drops a socket, or streams the UDP socket again |
| Then | the call traps, as wasmtime-wasi traps a parent dropped first and a second stream while the first lives. Once the children are dropped, each succeeds |

## `NW-114` A TCP socket's own end answers only once connected

| Attribute | Value |
| --- | --- |
| refines | `NW-112` |

| Step | Statement |
| --- | --- |
| Given | a TCP socket whose connect is under way, and one whose connect was refused |
| When | the guest asks each for `local-address`, and the refused one for `remote-address` |
| Then | the connecting one answers `invalid-state`. The refused one answers the connect's error for both, as wasmtime-wasi answers each |

## `NW-115` One datagram receive answers at most sixteen

| Attribute | Value |
| --- | --- |
| refines | `NW-053` |

| Step | Statement |
| --- | --- |
| Given | a UDP stream whose peer sent twenty datagrams |
| When | the guest receives with a `max-results` past twenty |
| Then | the call answers sixteen datagrams, and the next answers the rest, as wasmtime-wasi bounds one receive |

## `NW-116` A socket's and an exchange's queues hold what their buffers allow

| Attribute | Value |
| --- | --- |
| refines | `NW-022` |
| relates | `NW-058`, `NW-185` |

| Step | Statement |
| --- | --- |
| Given | an Invocation under any `memory_limit`, and peers sending a TCP stream, an HTTP body, and datagrams past each buffer |
| When | the guest opens each, then reads them slowly |
| Then | a stream takes no more past its receive buffer until the guest reads. An HTTP body holds at most one socket buffer. A datagram past the buffer is dropped unless the queue is empty. None of them counts against the `memory_limit` |

## `NW-117` A script's socket binds the local end the host allows

| Attribute | Value |
| --- | --- |
| refines | `NW-057`, `NW-067` |

| Step | Statement |
| --- | --- |
| Given | a TCP and a UDP endpoint naming loopback peers |
| When | the script names `"0.0.0.0"` port 0 as a `TCPSocket`'s local end and binds a `UDPSocket` to `"<any>"` port `"0"`. It binds that socket again, then binds another to `127.0.0.1` |
| Then | the TCP socket connects and the first bind passes, as CRuby's `host_str` reads each as any address. The second bind raises `Errno::EINVAL`, as Linux's. The bind to `127.0.0.1` raises `Errno::EACCES`, as the host refuses it. A bind to `nil` takes the loopback, as CRuby reads it with no `AI_PASSIVE`, so it raises `Errno::EACCES` too |

## `NW-118` A script's socket answers IO's edge calls as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-095` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers `"a\n\n\nb\nhello"` and closes |
| When | the script reads zero bytes, gets a zero limit, then two paragraphs. It reads lines at a zero limit, gives bad advice, and writes after `close_write` |
| Then | each zero answers `""`, and the paragraphs are `"a\n\n"` and `"b\nhello"`. Lines at zero raise `ArgumentError`, and the advice `NotImplementedError` or `TypeError`. The write raises `IOError`, as CRuby's IO does |

## `NW-119` A response body cut short reads as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-042` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer that closes inside a body |
| When | the script gets a body its `content-length` bounds, then one sent in chunks |
| Then | the first answers what arrived, as CRuby's `ignore_eof` reads it. The chunked one raises `EOFError` |

## `NW-120` A script's Net::HTTP request methods and setters answer as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer whose `content-length` is `"5, 5"` and `content-type` `"text / html"` |
| When | the script sends `delete`, `options`, and `put` with blocks, and asks `started?` inside a request. It sets headers and `use_ssl` on a started session |
| Then | each body is read whole and `delete` sends `Depth: Infinity`. `started?` is true, the length 5, and the type `"text/html"`. The setters answer or raise as CRuby's |

## `NW-121` A script's Net::HTTP session connects at its first request

| Attribute | Value |
| --- | --- |
| refines | `NW-109` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint whose peer refuses the connect |
| When | the script starts a session, then sends a request. It also names a proxy |
| Then | `start` passes and the request raises, where CRuby's `start` connects. A proxy raises `NotImplementedError`, since a request reaches only its own endpoint |

## `NW-122` An HTTP connection sends without Nagle's delay

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `RT-365` |

| Step | Statement |
| --- | --- |
| Given | a network stack handing out the host streams it dials |
| When | an HTTP request reaches a server through it |
| Then | the request's stream turns `TCP_NODELAY` on, as an HTTP client writes each request whole |

## `NW-123` A script's TCPSocket sets and reads SO_KEEPALIVE as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-067` |
| relates | `RT-366` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script sets `SO_KEEPALIVE` by number, by name, by String, and by `Socket::Option`, and reads it back |
| Then | each set answers 0 and each read a `Socket::Option` holding the setting, as CRuby's on Linux. A short value raises `Errno::EINVAL`, an unknown name or level `SocketError`, and a closed socket `IOError` |

## `NW-124` A script tunes keepalive probes and buffer sizes as Linux takes them

| Attribute | Value |
| --- | --- |
| refines | `NW-123` |
| relates | `RT-367`, `RT-368` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script reads, then sets, `TCP_NODELAY`, `TCP_KEEPIDLE`, `TCP_KEEPINTVL`, `TCP_KEEPCNT`, `SO_RCVBUF`, and `SO_SNDBUF` |
| Then | each reads Linux's default within the socket's own buffer. Each refuses with `Errno::EINVAL` what Linux refuses, and reads back what was set. A buffer size reads twice the size set, above Linux's least and within the socket's own buffer |

## `NW-125` A UDP socket holds its hop limit and receive buffer

| Attribute | Value |
| --- | --- |
| refines | `NW-053` |
| relates | `RT-369` |

| Step | Statement |
| --- | --- |
| Given | a new UDP socket and a peer sending it more datagrams than a small buffer holds |
| When | a Wasm Driver sets its hop limit and both buffer sizes, then connects to the peer |
| Then | it reads Linux's default hop limit and refuses zero. The host socket it connects takes the limit set. Each buffer reads twice its size, and datagrams past the receive buffer are dropped |

## `NW-126` A script sets hop limits and UDP options as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-123` |
| relates | `NW-125` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script sets `IP_TTL` on a `TCPSocket` and a `UDPSocket`, and a `UDPSocket`'s buffer sizes. It asks the `UDPSocket` for TCP options |
| Then | each answers as CRuby's on Linux: 64 by default, EINVAL outside 1 to 255, and -1 back to 64. A TCP option on a `UDPSocket` raises `Errno::ENOTSUP` to read and `Errno::ENOPROTOOPT` to set. So does any level a socket does not take. An IP option shorter than an `int` reads its first byte, as `do_ip_setsockopt` does |

## `NW-127` An option WASI has no call for raises where CRuby sets it

| Attribute | Value |
| --- | --- |
| refines | `NW-123` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script sets `SO_KEEPALIVE` on a `UDPSocket`, and sets `SO_REUSEADDR`. It makes a `Socket::Option` for `AF_UNIX`, then for a family no one names |
| Then | the first raises `Errno::ENOPROTOOPT` and the name `SocketError`, where CRuby sets each. `AF_UNIX` raises `NotImplementedError`, where CRuby numbers it, since the guest numbers only IPv4 and IPv6. The unknown family raises `SocketError`, as CRuby's does. On a closed socket, an unknown level raises `IOError` first, as CRuby reads the open IO before the arguments |

## `NW-128` A script's Net::HTTP defines no TLS setting

| Attribute | Value |
| --- | --- |
| refines | `NW-048` |
| relates | `NW-080` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the script calls Net::HTTP's TLS setters, such as `verify_mode=` and `ca_file=`, and names `OpenSSL::SSL::VERIFY_PEER` |
| Then | each setter raises `NoMethodError` and the constant `NameError`, where CRuby takes each. The host ends TLS and trusts the OS's store, so a script has nothing to set |

## `NW-129` A script reads a TCPSocket without waiting, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-095` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers `"ab\ncd"` to a line and closes |
| When | the script calls `read_nonblock` and `recv_nonblock` before the answer comes, then after it comes, then at its end |
| Then | before it comes each raises `IO::EAGAINWaitReadable`, an `Errno::EAGAIN` that is an `IO::WaitReadable`, or answers `:wait_readable` with `exception: false`. Any other `exception:` value raises, as CRuby asks only for `false`. After a `gets`, `read_nonblock` takes what the `gets` held back first. `recv_nonblock` then raises `IOError`, as CRuby's does over a buffer. At the end `read_nonblock` raises `EOFError` and `recv_nonblock` answers `nil` |

## `NW-130` A script writes a socket without waiting, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-129` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that never reads |
| When | the script calls `write_nonblock` until the socket is full, then after `close_write`. It calls `write_nonblock` on a `UDPSocket` with a peer and on one with none |
| Then | each write answers how many bytes it sent. The full one raises `IO::EAGAINWaitWritable`, an `IO::WaitWritable`, or answers `:wait_writable` with `exception: false`. After `close_write` it raises `IOError`. The UDP write with a peer answers its length, and the one with none raises `Errno::EDESTADDRREQ` |

## `NW-131` A script receives a datagram without waiting, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-129` |
| relates | `NW-079` |

| Step | Statement |
| --- | --- |
| Given | a UDP peer that answers each datagram it gets with `"hello"` |
| When | the script calls `recvfrom_nonblock`, `recv_nonblock`, and `read_nonblock` before an answer comes, then `recvfrom_nonblock(3)` and `read_nonblock` after one does |
| Then | before it comes each raises `IO::EAGAINWaitReadable` or answers `:wait_readable` with `exception: false`. After, `recvfrom_nonblock(3)` answers `["hel", ["AF_INET", port, host, host]]` and `read_nonblock` one whole datagram |

## `NW-132` A script waits on a socket as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-065` |
| relates | `NW-129`, `IO-044` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers `"a\nb"` to a line |
| When | the script calls `wait_readable(0)` and `wait_writable(0)` before writing the line. It calls `wait_readable` after, again after a `gets`, and once the socket is closed |
| Then | before the answer `wait_readable(0)` answers `nil` and `wait_writable(0)` the socket. After it `wait_readable` answers the socket, and `true` once a `gets` held bytes back. The closed socket raises `IOError` |

## `NW-133` A script reads past a socket's buffer, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-129` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers in parts and closes, and a UDP peer that answers datagrams |
| When | the script calls `recv`, `sysread`, and `syswrite` on the TCP socket. It reads again while a `getc` holds bytes back, then at the end. It calls `recv` on the UDP socket after a `getc` |
| Then | `recv` answers up to its length and `nil` at the end, and `sysread` raises `EOFError` there. `syswrite` answers its length. While bytes are held back each read past the buffer raises `IOError` on either socket, as CRuby's does |

## `NW-134` A script reads a socket by byte and by character, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-095` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers UTF-8 text, an invalid byte, and closes |
| When | the script calls `getc`, `readchar`, `getbyte`, `readbyte`, `ungetc`, `ungetbyte`, `readline`, `each_char`, and `each_byte`, then each again at the end |
| Then | each answers as CRuby's socket does: a character is one byte, as `rsock_init_sock` sets binary mode. What `ungetc` and `ungetbyte` push comes first, and `ungetc` raises `RangeError` past 255. At the end the `get` forms answer `nil` and the `read` forms raise `EOFError` |

## `NW-135` A receive flag WASI cannot carry raises

| Attribute | Value |
| --- | --- |
| refines | `NW-133` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers bytes |
| When | the script calls `recv` with `0`, with `MSG_DONTWAIT`'s 64, and with `MSG_PEEK`'s 2 or `MSG_OOB`'s 1 |
| Then | `0` and 64 read, as CRuby's `recv` does. The others raise `Errno::ENOTSUP`, where CRuby peeks or reads urgent data, since WASI carries no receive flag |

## `NW-136` A script shuts a TCPSocket's sides, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-118` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers a line and reads to its end |
| When | the script calls `shutdown` by each name and number CRuby takes. It calls `close_read`, `close_write`, and `close` while a `gets` holds bytes back |
| Then | each `shutdown` answers 0, and a name or number CRuby refuses raises as CRuby's does. A write after the writing side shuts raises `Errno::EPIPE`, and what arrived still reads after the reading side shuts. A wait on the shut reading side answers at once, as `tcp_poll` reports `RCV_SHUTDOWN`. After `close_read` a read raises `IOError`, and the socket closes once both sides are. A closed socket raises `IOError` on every read, held bytes or not |

## `NW-137` A script shuts a UDPSocket's sending side

| Attribute | Value |
| --- | --- |
| refines | `NW-136` |
| relates | `NW-057` |

| Step | Statement |
| --- | --- |
| Given | a UDP peer that answers datagrams |
| When | the script calls `shutdown` before `connect`, then `shutdown(:WR)` after it, then sends. Another socket shuts its sending side before `connect`, then sends before and after it |
| Then | the first raises `Errno::ENOTCONN`, the second answers 0, and the send raises `Errno::EPIPE`, as Linux's datagram socket does. The other's shutdown raises `Errno::ENOTCONN` yet keeps the side shut, as `inet_shutdown` marks it first. Its send before `connect` raises `Errno::EDESTADDRREQ`, as `udp_sendmsg` asks for a peer first. Its send after raises `Errno::EPIPE` |

## `NW-138` A script packs and unpacks a socket address, as CRuby's

| Attribute | Value |
| --- | --- |
| relates | `NW-024` |

| Step | Statement |
| --- | --- |
| Given | an egress entry naming `localhost` |
| When | the script calls `Socket.sockaddr_in` with IPv4 and IPv6 literals, the passive names, a number, and `localhost`. It unpacks each, and a String no family names |
| Then | each packs as Linux's `sockaddr_in` or `sockaddr_in6`, and a name packs its virtual address. `nil` packs `127.0.0.1`, where CRuby's packs `::1`, since the guest has no IPv6. The unknown String raises `ArgumentError`, as CRuby's does |

## `NW-139` A script reads a socket's ends, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-033` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer, and a UDP peer |
| When | the script calls `getsockname`, `getpeername`, `addr`, and `peeraddr` on a `TCPSocket` and on a closed one. It calls each on a `UDPSocket` before and after `connect` |
| Then | the packed ends unpack to what `addr` and `peeraddr` answer, virtual addresses included. A `UDPSocket` with no peer raises `Errno::ENOTCONN` for its peer, and the closed socket raises `IOError` |

## `NW-140` A script builds and reads an Addrinfo, as CRuby's

| Attribute | Value |
| --- | --- |
| relates | `NW-138` |

| Step | Statement |
| --- | --- |
| Given | an egress entry naming `localhost` |
| When | the script builds an `Addrinfo` with `tcp`, `udp`, `ip`, and `new`. It builds from literals, a packed address, an array, and `localhost`, and reads each one's parts and `inspect` |
| Then | each answers as CRuby's, and `localhost` stands for its virtual address. A reverse lookup answers the address. `getnameinfo` takes `nil` as no flags, and raises `EAI_BADFLAGS` for a flag glibc's lacks. An array reads as CRuby's numeric lookup of it. A packed address of no IP family raises `ArgumentError`, where CRuby's answers one of unknown family. An `Addrinfo` defines no `connect`, `bind`, or `listen`, since the guest makes no raw socket |

## `NW-141` A script looks up a name's Addrinfos, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-140` |
| relates | `NW-024` |

| Step | Statement |
| --- | --- |
| Given | an egress entry naming `localhost` |
| When | the script calls `Addrinfo.getaddrinfo` and `Socket.getaddrinfo` for a literal and for `localhost`, with and without a family, kind, and `AI_CANONNAME`. It looks up a name no entry names |
| Then | each answers one entry per kind CRuby's does, for the virtual address a name leads to. The canonical name comes on the first entry. An empty host, `<any>`, and `<broadcast>` read as the literals CRuby makes of them. The unnamed one raises `Socket::ResolutionError`, as CRuby's does. `timeout:` is taken and never read, as CRuby's `call_getaddrinfo` on Linux reads none. A `reverse_lookup` flag CRuby's refuses raises before the lookup. Naming neither host nor service raises `EAI_NONAME`, and `AI_CANONNAME` with no host `EAI_BADFLAGS`. A kind or protocol glibc's table lacks raises `EAI_SOCKTYPE` before the service or the name is looked up. So do `SOCK_SEQPACKET`, SCTP, UDP-Lite, and DCCP, where glibc answers them, since WASI has no such socket. `"*"` names no host or service, as glibc reads it |

## `NW-142` A script reads a socket's ends as Addrinfos

| Attribute | Value |
| --- | --- |
| refines | `NW-139`, `NW-140` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer, and a UDP peer |
| When | the script calls `local_address` and `remote_address` on a `TCPSocket` and on a `UDPSocket` before and after `connect` |
| Then | each answers the `Addrinfo` of the end `addr` or `peeraddr` answers, of the socket's kind. A `UDPSocket` with no peer raises `Errno::ENOTCONN` |

## `NW-143` A script connects with Socket.tcp, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |
| relates | `NW-140` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script calls `Socket.tcp` with and without a block, and to a closed port |
| Then | it answers a connected `TCPSocket`, where CRuby's answers a `Socket`, since the guest makes no raw socket. The block's socket is closed after it, and the call answers the block's value. A refusal names its end as `host:port`, as CRuby's does. `resolv_timeout:` reads as the deadline `now + sec`, as CRuby's `Socket.tcp` takes it. A negative one so ends only a lookup still waiting |

## `NW-144` A script's socket answers its read and write edges as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-133`, `NW-136` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers paragraphs and closes, and a UDP peer |
| When | the script calls `recv(0)` on each socket, and `recv_nonblock(0)` before bytes come. It calls `recv` and `wait_readable` after `close_read`, reads paragraphs, fills an `outbuf` at the end, and sends after `close_write` |
| Then | a TCP `recv(0)` answers `nil` once bytes come, and a UDP one drops a datagram. Before bytes come `recv_nonblock(0)` raises `IO::EAGAINWaitReadable`. After `close_read`, `recv` reads what came and `wait_readable` raises `IOError`. A paragraph takes the newlines after it. At the end `readpartial` empties its `outbuf` and `recv` keeps it. The UDP send raises `Errno::EPIPE` |

## `NW-145` An HTTP endpoint's rules judge the target the request sends

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |
| relates | `NW-093` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint denying `/admin` |
| When | the guest sets the path `/admin#x` on a request and sends it |
| Then | the path reads back as `/admin`, since a request target carries no fragment, and the request answers `HTTP-request-denied` |

## `NW-146` A lookup past the open file limit answers an error

| Attribute | Value |
| --- | --- |
| refines | `NW-069` |
| relates | `NW-085`, `NW-252` |

| Step | Statement |
| --- | --- |
| Given | an egress entry, and a guest holding as many files as its open file limit allows |
| When | it resolves a name |
| Then | the lookup answers `new-socket-limit`, as Linux's `anon_inode_getfd` answers EMFILE. Nothing traps |

## `NW-147` A producer dropped while its pollable lives traps

| Attribute | Value |
| --- | --- |
| refines | `NW-113` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket's datagram streams, a lookup, and a request's response future, each with a pollable still held |
| When | the guest drops each, then drops its pollable and drops it again |
| Then | the first drop traps, as wasmtime-wasi makes every pollable a child of what it watches. Once the pollable is gone, each drops |

## `NW-148` Empty datagrams fill a UDP socket's receive buffer too

| Attribute | Value |
| --- | --- |
| refines | `NW-125` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket with a small receive buffer, connected to a peer |
| When | the peer sends it many empty datagrams |
| Then | the socket queues only as many as the buffer holds. Each spends its queue entry, as Linux's `truesize` counts the `sk_buff` |

## `NW-149` A name's virtual addresses run out at the range's end

| Attribute | Value |
| --- | --- |
| refines | `NW-025` |

| Step | Statement |
| --- | --- |
| Given | an Invocation whose names took every virtual address below the local one |
| When | a Wasm Driver hands out an address for another name |
| Then | the lookup answers `temporary-failure`. The names already handed out keep their addresses |

## `NW-150` An endpoint's address prefix past its family is refused

| Attribute | Value |
| --- | --- |
| refines | `NW-008` |

| Step | Statement |
| --- | --- |
| Given | an endpoint whose `addresses` hold a CIDR |
| When | the ruleset compiles with a prefix at its family's full length, then one past it |
| Then | the full length stands, and the longer prefix is refused, as no address holds it |

## `NW-151` The socket hooks judge what the guest named before its family and translation

| Attribute | Value |
| --- | --- |
| refines | `NW-018` |
| relates | `NW-066` |

| Step | Statement |
| --- | --- |
| Given | an entry's connect policy that records each attempt |
| When | a Wasm Driver connects to an IPv6 address and an unmapped virtual one, then binds an IPv6 address |
| Then | the policy sees both connects. They answer `EAFNOSUPPORT` and `EACCES`, and the bind `EAFNOSUPPORT`, as Linux's `security_socket_connect` runs before the protocol's `connect` |

## `NW-152` A UDP socket's shutdown keeps its reads non-blocking and refuses its sends

| Attribute | Value |
| --- | --- |
| refines | `NW-053` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket connected to a peer, and one connected to none |
| When | its protocol shuts the reading side down, then the writing side, then shuts the unconnected socket down |
| Then | the socket polls readable, yet a read of its empty queue answers EAGAIN, as a non-blocking Linux socket does. A send answers EPIPE, and both shut poll hung up. The unconnected socket answers ENOTCONN, as Linux's `inet_shutdown` |

## `NW-153` A UDP socket answers its bind and an empty send as wasmtime-wasi's

| Attribute | Value |
| --- | --- |
| refines | `NW-053` |
| relates | `NW-091` |

| Step | Statement |
| --- | --- |
| Given | a UDP endpoint naming a peer |
| When | the guest starts a bind and asks for `local-address`, then streams, checks a send, and sends no datagram, then one |
| Then | the bind under way answers its address. The empty send answers zero and leaves the permit, so the next send of one datagram passes |

## `NW-154` A connect or a request is refused when the host's own addresses cannot be read

| Attribute | Value |
| --- | --- |
| refines | `NW-025` |

| Step | Statement |
| --- | --- |
| Given | a network stack that cannot read the host's own addresses or leaves them unsaid, and an endpoint naming a name |
| When | the guest connects to the name's virtual address, or sends an HTTP request to the name |
| Then | the connect answers `EACCES` and the request `Denied`, each dialing nothing. Neither judges the name's addresses as if the host had none |

## `NW-155` A flushing stream's pollable waits until what it flushes has left

| Attribute | Value |
| --- | --- |
| refines | `NW-092` |

| Step | Statement |
| --- | --- |
| Given | a connected TCP socket whose peer reads nothing, its buffers full |
| When | the guest flushes the output stream and polls its pollable beside a zero-length clock, then the peer reads |
| Then | only the clock is ready while the flush is held. Once the peer reads, the pollable is ready and `check-write` offers bytes, as `io.wit` says |

## `NW-156` A request's method, authority, and path share its headers' room

| Attribute | Value |
| --- | --- |
| refines | `NW-081` |

| Step | Statement |
| --- | --- |
| Given | a guest building a request through `wasi:http` |
| When | its method, authority, path, and headers together pass 128 KiB |
| Then | the call that passes it traps, as a header list's append does. A server's header buffer holds the request line beside the headers, as hyper's `max_buf_size` does |

## `NW-157` A path rule judges a long path in bounded work

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint whose rule holds several `**` |
| When | the guest sends a path of tens of thousands of segments that the rule does not fit |
| Then | the rule refuses it at once. Its work grows at most with the path's segments times the rule's |

## `NW-158` A script's UDPSocket keeps its reading side's shutdown

| Attribute | Value |
| --- | --- |
| refines | `NW-137` |

| Step | Statement |
| --- | --- |
| Given | a script's `UDPSocket` connected to a UDP peer that answers datagrams |
| When | the script shuts the socket's reading side and waits on it with `IO.select` and `wait_readable`. It then reads without waiting, sends, and reads the answer |
| Then | both waits find the socket readable, as Linux's `datagram_poll` answers. The read without waiting answers `:wait_readable`, and the answer still arrives, as Linux's `udp_recvmsg` delivers after `SHUT_RD` |

## `NW-159` An empty write leaves the permit check-write gave

| Attribute | Value |
| --- | --- |
| refines | `NW-092` |

| Step | Statement |
| --- | --- |
| Given | a connected socket's output stream, whose `check-write` permitted some bytes |
| When | the guest writes no bytes, then one byte without asking `check-write` again |
| Then | both writes succeed. Only a write that carries bytes spends the permit, as wasmtime's does |

## `NW-160` A TCP socket answers its state before a zero buffer size

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |
| relates | `NW-114` |

| Step | Statement |
| --- | --- |
| Given | a TCP socket whose connect is under way |
| When | the guest sets its receive and send buffer sizes to zero |
| Then | each answers `invalid-state`, not `invalid-argument`, as wasmtime reads the socket before the size |

## `NW-161` A response's headers outlive the response

| Attribute | Value |
| --- | --- |
| refines | `NW-040` |
| relates | `NW-064` |

| Step | Statement |
| --- | --- |
| Given | a guest holding a response and the headers it read from it |
| When | it drops the response, then reads the headers |
| Then | the drop does not trap, and the headers still read back. They are a copy, as wasmtime's are |

## `NW-162` A request's scheme is judged where wasmtime judges it

| Attribute | Value |
| --- | --- |
| refines | `NW-093` |

| Step | Statement |
| --- | --- |
| Given | a guest building requests through `wasi:http` to a name no endpoint names |
| When | it sets an unparseable scheme, then the schemes `ftp` and `http` written as other schemes, and sends each |
| Then | only the unparseable scheme answers an error as it is set. `ftp` answers `HTTP-protocol-error`, and `http` is judged as HTTP and denied |

## `NW-163` A handle the guest does not hold traps as it is lifted

| Attribute | Value |
| --- | --- |
| refines | `NW-040` |

| Step | Statement |
| --- | --- |
| Given | a guest naming request options it was never handed |
| When | it sends a request with them |
| Then | the call traps before the host judges the request, as wasmtime traps an unknown handle as it lifts one |

## `NW-164` An Invocation's end sends what its sockets queued

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |
| relates | `RT-378`, `NW-296`, `NW-300`, `NW-305` |

| Step | Statement |
| --- | --- |
| Given | a guest's TCP socket, released or still open, holding bytes its peer has yet to read |
| When | the Invocation ends, and the peer reads only then |
| Then | the end waits for nothing, and the peer reads every byte and then the socket's end. A process's exit closes its sockets on Linux this way. Bytes the guest never read reset the connection instead |

## `NW-165` A stream read of nothing past its end answers closed

| Attribute | Value |
| --- | --- |
| refines | `NW-040` |

| Step | Statement |
| --- | --- |
| Given | a guest that read a response body's stream to its end, or whose socket stream read failed |
| When | it reads zero bytes from the stream |
| Then | the read answers `closed`, as `io.wit` lets a zero-length read succeed only while the stream is open |

## `NW-166` A UDP stream leaves a bind under way standing

| Attribute | Value |
| --- | --- |
| refines | `NW-117` |

| Step | Statement |
| --- | --- |
| Given | a guest's UDP socket whose bind started and has not finished |
| When | it opens its streams, starts another bind, then finishes the first |
| Then | the second bind answers `concurrency-conflict` and the first finishes, as wasmtime keeps its bind under way apart from its streams |

## `NW-167` A TCP socket whose connect failed connects no more

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a guest's TCP socket whose connect fails past the address's own checks and the connection count |
| When | it starts the connect, finishes it, then connects again through preview2 |
| Then | the start succeeds and the finish answers the failure, as wasmtime-wasi's connect fails once under way. The socket then answers `invalid-state`, as `sockets.wit` closes a socket after a failed connection attempt |

## `NW-168` A connected UDP socket sends to the peer it names again

| Attribute | Value |
| --- | --- |
| refines | `NW-057` |

| Step | Statement |
| --- | --- |
| Given | a script's `UDPSocket` connected to an endpoint's name |
| When | it sends naming that name and port, then naming another address |
| Then | the name is looked up again, as CRuby's `sendto` does. It keeps its virtual address, so the first reaches the peer the socket streams with. The second raises `Errno::EACCES`. A closed socket's send, connect, and bind raise `IOError` before any lookup, as CRuby's check the stream first |

## `NW-169` A closed socket refuses a position, sync, or advice call

| Attribute | Value |
| --- | --- |
| refines | `NW-096` |

| Step | Statement |
| --- | --- |
| Given | a script's `TCPSocket` and `UDPSocket`, each closed |
| When | it seeks, reads the position, rewinds, syncs, or gives advice |
| Then | each call raises `IOError`, as CRuby checks the stream before the call. An unsupported advice raises `NotImplementedError` first, as CRuby checks the advice ahead of the stream |

## `NW-170` A script's socket numbers from the table its files share

| Attribute | Value |
| --- | --- |
| refines | `NW-065` |
| relates | `NW-079` |

| Step | Statement |
| --- | --- |
| Given | a script holding a file it opened, a `TCPSocket`, and a `UDPSocket` |
| When | it reads each `fileno`, and wraps each socket's number with `IO.new`. It writes and reads the TCP peer through its `IO`, closes that `IO`, opens a file, then closes the socket |
| Then | no two numbers match, and each `IO.new` wraps the socket, as CRuby numbers files and sockets from one table. The `IO` carries the socket's bytes. The new file takes the closed number and stays open past the socket's close. A socket whose number another closed only marks itself closed, as a copied `IO` does |

## `NW-171` A write the socket no longer takes whole fails

| Attribute | Value |
| --- | --- |
| refines | `NW-159` |
| relates | `NW-116` |

| Step | Statement |
| --- | --- |
| Given | a connected socket's output stream, whose `check-write` permitted some bytes |
| When | the guest shrinks the socket's send buffer, then writes every permitted byte |
| Then | the write fails before any byte leaves, so the peer never reads a stream with a gap. Holding the bytes would pass the send buffer. Every later call on the stream answers `closed`, as `io.wit` closes a stream past `last-operation-failed`. Its pollable is then ready at once |

## `NW-172` A datagram reads with the peer that sent it

| Attribute | Value |
| --- | --- |
| refines | `NW-088` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket holding a datagram its first peer sent |
| When | it connects to a second peer, which sends one too, and the socket reads both |
| Then | each datagram reads with the peer that sent it, as `udp_recvmsg` names each one's source. The peer the socket holds at the read never relabels it |

## `NW-173` A wait to read a UDPSocket with no peer lasts until the deadline

| Attribute | Value |
| --- | --- |
| refines | `NW-079` |
| relates | `RT-382` |

| Step | Statement |
| --- | --- |
| Given | a script's `UDPSocket` connected to no peer, run under a timeout |
| When | it selects the socket to read with no timeout of its own |
| Then | on the permissive profile the run ends at its deadline, as Linux's `select` waits without end. On the hermetic profile the select answers `nil` at once, as a wait on no host-side producer ends there |

## `NW-174` A flooded UDP socket takes its datagrams in bounded turns

| Attribute | Value |
| --- | --- |
| refines | `NW-125` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket whose peer sent it more datagrams than one turn takes |
| When | the socket takes them in from the host, then reads each |
| Then | one turn takes at most 64, as `NAPI_POLL_WEIGHT` bounds one poll. A flooded socket so holds no thread past its turn. A turn that spent its bound runs again after the reactor's next round, as NAPI repolls. A signal interrupting the reactor's wait drops none of them. A read takes only what the socket's own queue holds, as `__skb_recv_udp` does. The socket so reads every datagram its buffer holds |

## `NW-175` A name keeps its virtual address for the Invocation

| Attribute | Value |
| --- | --- |
| refines | `NW-025` |
| relates | `NW-149` |

| Step | Statement |
| --- | --- |
| Given | a name the guest looked up once, whose resolver answers otherwise afterwards |
| When | the guest looks it up again in the same Invocation, in any spelling of it |
| Then | the policies and endpoints judge it again. It answers the same virtual addresses, each standing for the same real address. No query reaches the resolver, and the table takes no second entry. A resolver so cannot rebind a name, as a fake-IP pool answers a known host |

## `NW-176` A send flag WASI cannot carry raises

| Attribute | Value |
| --- | --- |
| relates | `NW-135` |

| Step | Statement |
| --- | --- |
| Given | a script's `UDPSocket` connected to a loopback peer |
| When | it sends with `MSG_DONTWAIT`'s 64, with `MSG_OOB`'s 1, and with `nil` |
| Then | 64 sends, as CRuby's does. 1 raises `Errno::ENOTSUP`, since WASI carries no send flag. `nil` raises `TypeError`, as CRuby converts the flags with `NUM2INT` |

## `NW-177` A Net::HTTP timeout CRuby would refuse raises before the request leaves

| Attribute | Value |
| --- | --- |
| relates | `IO-047` |

| Step | Statement |
| --- | --- |
| Given | a script's `Net::HTTP` to a peer, its `read_timeout` set negative |
| When | it sends a request |
| Then | it raises `ArgumentError` before the request reaches the server. CRuby's raises only once a read waits, which turns on timing; the guest reads both timeouts as the request starts |

## `NW-178` A select whose IO's fileno closes a selected socket raises IOError

| Attribute | Value |
| --- | --- |
| refines | `NW-065` |

| Step | Statement |
| --- | --- |
| Given | a script's `TCPSocket`, and `$stdout` with a `fileno` of its own that closes the socket |
| When | it selects the socket to read and `$stdout` to write |
| Then | the select raises `IOError` for the closed socket, and the run goes on. Every call into the script ends before any socket waits |

## `NW-179` A keepalive time rounds a part of a second up

| Attribute | Value |
| --- | --- |
| refines | `RT-367` |

| Step | Statement |
| --- | --- |
| Given | a guest's TCP socket over `wasi:sockets` |
| When | it sets keep-alive times of 1.5 and 0.5 seconds, then whole seconds, and reads each back |
| Then | 1.5 reads 2 and 0.5 reads 1, as wasmtime's pass through rustix, which rounds a part of a second up. Whole seconds read unchanged |

## `NW-180` A script's TCPSocket sends as CRuby's BasicSocket#send

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |
| relates | `NW-176` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers, upcased, what it read once the script closes its write side |
| When | the script sends with flags 0, `MSG_DONTWAIT`, 64.7, and a destination. It sends with `MSG_OOB`, `nil`, NaN, and an Integer message or destination. It closes its write side and sends, then closes the socket and sends |
| Then | the first four answer how many bytes they sent, and the server reads them in order. A destination changes nothing, as Linux's TCP ignores one. 64.7 sends as 64, as `NUM2INT` drops a fraction. `MSG_OOB` raises `Errno::ENOTSUP`, since WASI carries no send flag. `nil` and each Integer raise `TypeError`, as CRuby converts them, and NaN `RangeError`. The send after `close_write` raises `Errno::EPIPE` naming `send(2)`, and the closed socket `IOError` |

## `NW-181` A UDPSocket with no peer refuses every read

| Attribute | Value |
| --- | --- |
| refines | `NW-057` |
| relates | `NW-173` |

| Step | Statement |
| --- | --- |
| Given | a `UDPSocket` no `connect` has named a peer for |
| When | the script reads it with `recvfrom`, `recv`, `read`, and each non-blocking read, `exception: false` among them |
| Then | each raises `Errno::EACCES`, waiting or not. The guest streams a UDP socket only with a peer it names, so nothing may arrive. CRuby's would wait, or answer EAGAIN |

## `NW-182` A blocking flush of nothing after the send side shut answers closed

| Attribute | Value |
| --- | --- |
| refines | `NW-136` |
| relates | `NW-171` |

| Step | Statement |
| --- | --- |
| Given | a guest's connected TCP socket over `wasi:sockets`, its send side shut |
| When | it calls `blocking-write-and-flush` on the output stream with no bytes |
| Then | the call answers `closed`, as wasmtime's first asks the stream for room |

## `NW-183` A UDPSocket sends to its peer named by a sockaddr or an Addrinfo

| Attribute | Value |
| --- | --- |
| refines | `NW-168` |
| relates | `NW-180` |

| Step | Statement |
| --- | --- |
| Given | a script's `UDPSocket` connected to a loopback peer |
| When | it sends naming the peer by a `sockaddr` String and by an `Addrinfo`. Then it names another port, an Integer destination, and an Integer message |
| Then | the first two send, as CRuby's `sendto` takes either. Another port raises `Errno::EACCES`. Each Integer raises `TypeError`, as CRuby converts them |

## `NW-184` A request whose target is not in origin form is refused unsent

| Attribute | Value |
| --- | --- |
| refines | `NW-145` |
| relates | `NW-041` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint, and a Wasm Driver handing the runtime a request |
| When | the request's target is absolute-form, asterisk-form, empty, or carries a fragment |
| Then | it answers `Denied` and nothing is sent, since a proxy forwards such a target past the authority the endpoint judged |

## `NW-185` An empty queue takes a datagram past the receive buffer

| Attribute | Value |
| --- | --- |
| refines | `NW-148` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket with a small receive buffer, connected to a peer |
| When | the peer sends it two datagrams, each larger than the buffer |
| Then | the socket queues the first and drops the second. Linux accepts a datagram past `rcvbuf` only into an empty queue |

## `NW-186` A shutdown of the receive side closes the input stream

| Attribute | Value |
| --- | --- |
| relates | `NW-136` |

| Step | Statement |
| --- | --- |
| Given | a connected TCP socket whose input stream holds bytes the peer sent |
| When | the guest shuts its receive side through `wasi:sockets` and reads the stream |
| Then | the read answers `closed`, as `tcp.wit` closes the input stream and discards its queue. Linux's `SHUT_RD` would still read what arrived, so the WASI contract decides |

## `NW-187` A script opens a socket with a block, as CRuby's IO.open

| Attribute | Value |
| --- | --- |
| refines | `NW-095` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script opens a `TCPSocket` and a `UDPSocket` with `open` and a block, then a `UDPSocket` with no block |
| Then | each block's value is answered and its socket closed after it, as `rb_io_s_open` does. Without a block, `open` answers the socket |

## `NW-188` A TCPSocket receives from no named sender, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-133` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers a line |
| When | the script calls `recvfrom` with a length, then with a buffer |
| Then | each answers what comes next beside `nil` for the sender, the buffer filled, as CRuby's `IPSocket#recvfrom` answers a stream |

## `NW-189` A script's socket checks a call in CRuby's order

| Attribute | Value |
| --- | --- |
| refines | `NW-144` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer that answers a word, and two unconnected `UDPSocket`s |
| When | the script reads into an Integer buffer and closes each side of a socket with no peer. It writes nothing, then reads and asks `sync` on a closed socket |
| Then | the buffer raises `TypeError` and the word still reads after. Each side closes, so the socket ends closed. An empty `write` answers 0 where `syswrite` sends. A closed socket answers `sysread(0)` with `""`. It refuses `readpartial`, `read_nonblock`, and `sync` with `IOError`, and `recv(-1)` with `ArgumentError`, as CRuby's do |

## `NW-190` A script's host reads as CRuby's host_str

| Attribute | Value |
| --- | --- |
| refines | `NW-099` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script connects naming the host by an Integer, by `nil`, and by a Symbol. It packs a `sockaddr_in` from the Integer. Then it connects each of the Integer, `nil`, and `""` to a refusing port |
| Then | the Integer is the IPv4 address it numbers and `nil` the loopback, as CRuby's `host_str` reads them. The Symbol raises `TypeError`. Each refusal quotes the host as the script wrote it, as `rsock_syserr_fail_host_port` inspects it. An Integer past an `unsigned int` raises `RangeError`. A host holding NUL, or of 1025 bytes, raises `ArgumentError` |

## `NW-191` A script's socket reads each argument as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-144` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script passes socket calls arguments CRuby converts. It gives a side past `int`, negative lengths, and too few position arguments. It gives a String offset, extra `addr` arguments, and a Symbol to `gets` |
| Then | each raises the class CRuby's raises, its wording mruby's where mruby converts, and `addr` takes its first argument alone |

## `NW-192` A response body goes to a destination, as net-http's

| Attribute | Value |
| --- | --- |
| refines | `NW-042` |
| relates | `NW-121` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer that answers `hello` |
| When | the script gets and posts with a `dest`, and reads a body with `read_body(dest)`, then again, and a `HEAD` answer's. It gives a `dest` beside a block, and starts with `use_ssl:` and a proxy |
| Then | each body is appended to its `dest`, which stands as the body. A second `read_body(dest)` raises `IOError`, and a `HEAD` answer's answers `nil` and leaves `dest` alone. A `dest` beside a block raises `ArgumentError`. The proxy raises `NotImplementedError`, as no `use_ssl:` drops it |

## `NW-193` An outgoing body finished with trailers is refused

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `NW-071` |

| Step | Statement |
| --- | --- |
| Given | a request whose body the guest holds, handed to `handle` |
| When | the guest finishes one body with trailers holding a field, and another with trailers holding none |
| Then | the first answers `HTTP-request-denied` and fails its request; the second ends the body. An egress proxy sends no trailers by default, as Envoy drops HTTP/1 ones, and the request policies never see them |

## `NW-194` A bind to port 0 takes a free virtual port

| Attribute | Value |
| --- | --- |
| refines | `NW-153` |
| relates | `RT-390` |

| Step | Statement |
| --- | --- |
| Given | a guest holding an egress Grant |
| When | the guest binds two TCP sockets and one UDP socket to `0.0.0.0` port 0, and asks each for `local-address` |
| Then | each answers `0.0.0.0` and a virtual port from the bottom of `ip_local_port_range`, as `inet_csk_get_port` takes one. Each protocol holds its own ports, so the second TCP socket takes the next |

## `NW-195` A UDPSocket tries each address a name leads to in turn

| Attribute | Value |
| --- | --- |
| refines | `NW-025` |
| relates | `NW-032` |

| Step | Statement |
| --- | --- |
| Given | a name answering two addresses through a `udp` endpoint leading only to the second, with a peer there |
| When | the script connects a `UDPSocket` to the name, then sends naming the name and port |
| Then | the connect streams with the second after the first is refused. The send reaches that peer, as CRuby's `connect` and `send` try each address |

## `NW-196` An HTTP request dials through a socket of the Invocation's own

| Attribute | Value |
| --- | --- |
| refines | `NW-018` |
| relates | `NW-116` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a host, and an entry whose connect policy records what it sees |
| When | the guest sends a request to the host |
| Then | it reaches the server. The policy sees only the host the guest named, never an address it resolved to. The upstream passes only the socket layer's filter, as an egress proxy's does |

## `NW-197` A name no URL host spells is refused as an invalid argument

| Attribute | Value |
| --- | --- |
| refines | `NW-075` |

| Step | Statement |
| --- | --- |
| Given | a guest given the network and an endpoint under a wildcard |
| When | it looks up a name no A-label spells. It looks up a name beneath the wildcard holding a backslash, a space, or a slash |
| Then | each lookup is refused as `invalid-argument` before it reaches the resolver, as WASI calls a syntactically invalid domain name. A name is read as wasmtime-wasi reads a URL host |

## `NW-198` A Net::HTTP request method given too many arguments names the count it takes

| Attribute | Value |
| --- | --- |
| refines | `NW-120` |

| Step | Statement |
| --- | --- |
| Given | a script's `Net::HTTP` session |
| When | it calls `get` with four arguments and `post` with five |
| Then | each raises `ArgumentError` naming the count from its required arguments, `1..3` and `2..4`, as CRuby's does |

## `NW-199` A request names its server as the endpoint judged it

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `NW-044` |

| Step | Statement |
| --- | --- |
| Given | an HTTP endpoint naming a peer |
| When | the guest spells a request's authority in another case, with a trailing dot, or with the default port |
| Then | the server reads the host as the rules judged it. It is lowercase with no trailing dot, and a default port is left out |

## `NW-200` An address of another family answers invalid-argument

| Attribute | Value |
| --- | --- |
| refines | `NW-089` |
| relates | `NW-066` |

| Step | Statement |
| --- | --- |
| Given | a guest holding an egress Grant and IPv4 TCP and UDP sockets |
| When | it binds, connects, or streams either socket to an IPv6 address |
| Then | each answers `invalid-argument` before the socket hooks are asked, as WIT names an address of the wrong family |

## `NW-201` A lookup of an address answers the address itself

| Attribute | Value |
| --- | --- |
| refines | `NW-197` |
| relates | `NW-013` |

| Step | Statement |
| --- | --- |
| Given | a guest given the network |
| When | it looks up an IPv4 address in full and in a short form such as `127.1`. It looks up a bare IPv6 address and an IPv4-mapped one |
| Then | each answers the address it spells, with no query, as WIT returns an address string. An IPv4-mapped address answers its IPv4 address, as WIT never returns a mapped one. The guest reads a short form as `inet_aton` does, so it needs no network. An HTTP authority spelled the same way is judged as that address, as `NW-013` judges a literal |

## `NW-202` A TCP socket's send buffer grows once it connects

| Attribute | Value |
| --- | --- |
| refines | `NW-124` |

| Step | Statement |
| --- | --- |
| Given | a guest holding an egress Grant and two new TCP sockets, one with a send buffer size set |
| When | it reads each socket's buffer sizes before and after each connects to a peer |
| Then | the send buffer reads Linux's `tcp_wmem` default until the connect, then the socket's own buffer. One set reads what was set throughout, as Linux keeps a set buffer from growing |

## `NW-203` A request's method is judged as it is sent

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |
| relates | `NW-045` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint allowing GET and denying DELETE on one path, another with no rules, and a recording request policy |
| When | the guest sends that path by `GET`, `get`, and `delete`, and sends `get` to the other endpoint |
| Then | a method matches an allowing rule only in its case, as HTTP methods are case-sensitive. A denied method stays refused in any case. The policy sees `get` as sent |

## `NW-204` A response's head past the read buffer answers a protocol error

| Attribute | Value |
| --- | --- |
| refines | `NW-156` |
| relates | `NW-081` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a server whose response head runs past 128 KiB, the most a header list holds |
| When | the guest sends a request |
| Then | it answers `HTTP-protocol-error` once its head passes the buffer |

## `NW-205` A request's timeouts end each wait they bound

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `NW-068` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint, and requests whose connect, head, or next body part outlasts its timeout |
| When | each request waits past that timeout |
| Then | the connect answers `connection-timeout`, and the head `connection-read-timeout`. The body's read fails with `ETIMEDOUT`. A timeout the request leaves unset bounds its wait at 600 seconds, as wasmtime-wasi-http's does |

## `NW-206` Request options read back their timeouts and wake the wait they end

| Attribute | Value |
| --- | --- |
| refines | `NW-205` |

| Step | Statement |
| --- | --- |
| Given | a guest holding an egress Grant, and a server that never answers |
| When | it sets each `request-options` timeout and reads it back, then sends a request with a first-byte timeout |
| Then | each reads what was set, and none before. The future's pollable wakes once the timeout passes, with no timer of the host's own, and the future answers `connection-read-timeout` |

## `NW-207` A value answering to_str stands where CRuby takes a String

| Attribute | Value |
| --- | --- |
| refines | `NW-067` |

| Step | Statement |
| --- | --- |
| Given | a TCP endpoint naming a peer |
| When | the script passes objects answering `to_str` as a port, a packed address, and an option's data. It passes them as a string pushed back to a socket, and as a family's name |
| Then | each reads as the String its `to_str` answers, as CRuby's `StringValue` and `rb_check_string_type` take one |

## `NW-208` A Net::HTTP session reads its port, inspect, and body as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `NW-105` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer |
| When | the script names the port as a String, inspects a subclass's session, and calls `body` with a block |
| Then | the String port reaches the server. `inspect` names the class and the port as text. `body` passes no block and answers the body, as CRuby's does. A request's `Host` and `Connection` are not written back to it, where CRuby's writes them. `NW-105` would refuse them on a request sent again |

## `NW-209` A number a socket call takes converts through to_int

| Attribute | Value |
| --- | --- |
| refines | `FL-088` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | the script builds a `Socket::Option` from an object answering `to_int`, then from `true` |
| Then | the option holds that number, and `true` raises `TypeError`, as CRuby's `NUM2INT` |

## `NW-210` A request waiting on a server that never answers ends with the run

| Attribute | Value |
| --- | --- |
| refines | `NW-205` |
| relates | `NW-173` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox with a short timeout, and an `http` endpoint naming a server that accepts and never answers |
| When | the script sends a request that sets no timeout of its own |
| Then | the run ends at its deadline with `Kobako::TimeoutError` |

## `NW-211` A Host App's own stack and resolver dial and resolve beneath the rules

| Attribute | Value |
| --- | --- |
| refines | `NW-014` |
| relates | `NW-016` |

| Step | Statement |
| --- | --- |
| Given | a Rust Host App handing the engine its own network stack and resolver, and two `tcp` endpoints by name |
| When | the guest opens a TCPSocket to a name resolving to a public address, then to a metadata one |
| Then | the resolver answers both names, and the stack dials only the public address, as the rules refuse the other |

## `NW-212` A Mock answers names from its table and dials only its routes

| Attribute | Value |
| --- | --- |
| refines | `NW-211` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox built with a Mock, and a `tcp` endpoint naming a name. The Mock answers it with a public address routed to a test server |
| When | the guest opens a TCPSocket to that name, then to an address the Mock routes nowhere |
| Then | the first reaches the test server, and the second raises `Errno::ECONNREFUSED` without touching the host network. The Mock reads back each name it was asked and each address it dialed |

## `NW-213` A Mock refuses a dial with the error it was given

| Attribute | Value |
| --- | --- |
| refines | `NW-212` |
| relates | `NW-074` |

| Step | Statement |
| --- | --- |
| Given | a Mock told to refuse an address with an `Errno` class or its subclass, read by its POSIX name |
| When | the guest connects to that address |
| Then | the connect fails as a host socket failing with that errno does, alike on every host |

## `NW-214` A Mock's held name answers once its hold ends

| Attribute | Value |
| --- | --- |
| refines | `NW-212` |
| relates | `NW-085` |

| Step | Statement |
| --- | --- |
| Given | a Mock holding a name |
| When | the guest looks the name up while the hold lasts |
| Then | the lookup waits, as a resolver that has not answered does. It answers once the hold ends. A hold ends at the latest with the block or guard that took it |

## `NW-215` A Mock reads a name as a guest's lookup reads it

| Attribute | Value |
| --- | --- |
| refines | `NW-212` |
| relates | `NW-197` |

| Step | Statement |
| --- | --- |
| Given | a Mock answering a name spelled in capitals, with its root's dot, or as an IDN |
| When | the guest looks up the name in another spelling |
| Then | the Mock answers it, as the URL host parser reads both as one A-label. A Mock told an address, or a name ending in an empty label, raises `ArgumentError` |

## `NW-216` An endpoint's or a credential's text of another class raises TypeError

| Attribute | Value |
| --- | --- |
| refines | `S-213` |
| relates | `NW-008` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an endpoint's host, a rule's method or path, or a credential's placeholder is neither a Symbol nor a String |
| Then | it raises `TypeError` where the value is built, and an entry answering one raises it at the invocation |

## `NW-217` A builder alone gives an egress entry

| Attribute | Value |
| --- | --- |
| refines | `NW-020` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an egress entry is given only a builder, with no entry beside it, and the builder adds an endpoint |
| Then | the invocation receives that entry with the builder's endpoints alone |

## `NW-218` Each invocation counts its own open connections

| Attribute | Value |
| --- | --- |
| refines | `NW-022` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose `open_connection_limit` is 1, and an invocation whose lookup has not been answered |
| When | another invocation of the same Sandbox, running beside it, looks up a name |
| Then | that lookup takes a place of its own and is answered, as a Cloudflare Worker counts each request's connections apart |

## `NW-219` A request whose method is not a token is refused unsent

| Attribute | Value |
| --- | --- |
| refines | `NW-145` |
| relates | `NW-184` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint, and a Wasm Driver handing the runtime a request |
| When | the request's method is empty or holds a space |
| Then | it answers `Denied` and nothing is sent, since no request policy is asked about a method HTTP cannot carry |

## `NW-220` A request carrying a credential's placeholder more than once is refused

| Attribute | Value |
| --- | --- |
| refines | `NW-050` |
| relates | `NW-051`, `NW-156` |

| Step | Statement |
| --- | --- |
| Given | an entry binding a credential to an exact host over HTTPS |
| When | a bound request's credential header carries the placeholder twice: in one value, across two, or inside a `Basic` pair |
| Then | it answers `Denied`, nothing is sent, and the credential's source is never asked, as OpenShell leaves no second placeholder resolved. A replacement therefore grows a request by one secret at most, whatever the guest repeats |

## `NW-221` A datagram stream hands out only its own peer's datagrams

| Attribute | Value |
| --- | --- |
| refines | `NW-088` |
| relates | `NW-172` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket holding a datagram its first peer sent, unread |
| When | the guest takes the socket's streams again with a second peer, and receives |
| Then | only the second peer's datagrams are handed out, and the first's is dropped, as wasmtime's stream drops it. Linux's socket would still read it: WASI limits a stream to the peer it was made with |

## `NW-222` A TCPSocket both ends finished answers ENOTCONN, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-136` |
| relates | `NW-142`, `RT-402` |

| Step | Statement |
| --- | --- |
| Given | a `TCPSocket` that shut its writing side and read to its peer's end |
| When | the script calls `shutdown` by each side, `getpeername`, `peeraddr`, and `remote_address` |
| Then | each raises `Errno::ENOTCONN`, as `tcp_done` leaves the socket in `TCP_CLOSE`. A read still answers the end. Linux waits for its FIN's acknowledgement first, which no host socket shows |

## `NW-223` An empty datagram reads as the end of one read

| Attribute | Value |
| --- | --- |
| refines | `NW-125` |
| relates | `NW-148` |

| Step | Statement |
| --- | --- |
| Given | a `UDPSocket` connected to a peer that sends it empty datagrams |
| When | the script reads each one with `readpartial`, `sysread`, `read`, `gets`, `eof?`, `read_nonblock`, and `readline` |
| Then | each reads it as the end, as CRuby reads `read(2)` answering 0. The next read takes the next datagram |

## `NW-224` A script names the socket constants and waits as CRuby's

| Attribute | Value |
| --- | --- |
| relates | `NW-141` |

| Step | Statement |
| --- | --- |
| Given | a guest's `Socket` and `IPSocket` |
| When | the script names each constant the guest takes, waits on a socket with `IO#wait`, and calls `IPSocket.getaddress` |
| Then | each constant holds CRuby's number on Linux, on `Socket` and on `Socket::Constants`. `IO#wait` answers each mode as CRuby's. `getaddress` answers the address a host spells |

## `NW-225` A request whose dial fails answers the code wasmtime-wasi-http gives it

| Attribute | Value |
| --- | --- |
| relates | `NW-074` |

| Step | Statement |
| --- | --- |
| Given | an HTTP request whose dial the host fails |
| When | the guest reads why the request has no response |
| Then | A name with no address answers `DNS-error`, as wasmtime-wasi-http answers a failed lookup. ECONNREFUSED answers `connection-refused`. EHOSTUNREACH, ENETUNREACH, ENETDOWN, and EAFNOSUPPORT answer `destination-unavailable`, which `Net::HTTP` raises as `Errno::EHOSTUNREACH`. EHOSTDOWN and ENONET, which no kind names, answer `connection-refused`, as wasmtime-wasi-http answers any other failure. EADDRNOTAVAIL answers `DNS-error`, as wasmtime-wasi-http reads it, which `Net::HTTP` raises as `Socket::ResolutionError`. A TLS alert the server sends answers `TLS-alert-received` with its id. A handshake the server ends answers `connection-terminated`. `Net::HTTP` raises it as `EOFError`, as WASI names no handshake apart from the response |

## `NW-226` A request whose credential cannot answer is refused unsent

| Attribute | Value |
| --- | --- |
| refines | `NW-050` |
| relates | `NW-220` |

| Step | Statement |
| --- | --- |
| Given | an entry binding a credential to an exact host over HTTPS |
| When | a bound request leaves and the credential cannot answer, as a Ruby block raising a `StandardError` |
| Then | it answers `Denied` and nothing is dialed, so the script raises `Errno::EACCES` and goes on. A credential answering `nil` sends the request with none of its headers. Envoy's credential injector and OpenShell refuse a request whose credential they could not resolve |

## `NW-227` A Mock routes a UDP socket by protocol, and its peer answers

| Attribute | Value |
| --- | --- |
| refines | `NW-212` |
| relates | `NW-088`, `NW-213` |

| Step | Statement |
| --- | --- |
| Given | a Mock routing an address over UDP to a test peer, and a `udp` endpoint naming it |
| When | the guest's UDPSocket connects to that name and reads a reply. It then connects to an address routed only over TCP, and to one refused over UDP |
| Then | the peer's reply reads back. A route or a refusal holds for its own protocol, so the TCP-only address raises `Errno::ECONNREFUSED`. The refused one raises the refusal's errno. Each fails as it connects, alike on every host. A connect again reaches its new peer through the route. The Mock reads back each address dialed |

## `NW-228` A lookup's failure answers its kind, as getaddrinfo's EAI code does

| Attribute | Value |
| --- | --- |
| refines | `NW-024` |
| relates | `NW-030` |

| Step | Statement |
| --- | --- |
| Given | a resolver that finds no address for one name, cannot answer another now, and cannot answer a third at all |
| When | the guest looks each name up |
| Then | each answers `name-unresolvable`, `temporary-resolver-failure`, and `permanent-resolver-failure`, as `getaddrinfo` answers `EAI_NONAME`, `EAI_AGAIN`, and `EAI_FAIL`. When no name server answers, the host's resolver answers `temporary-resolver-failure`, as glibc reads it as `TRY_AGAIN`. A name no query can carry answers `name-unresolvable` |

## `NW-229` A blocking flush after the send side shut answers closed though bytes wait

| Attribute | Value |
| --- | --- |
| refines | `NW-182` |

| Step | Statement |
| --- | --- |
| Given | a guest's connected TCP socket over `wasi:sockets`, bytes still queued that its peer never reads |
| When | its send side shuts, and it calls `blocking-write-and-flush` on the output stream with no bytes |
| Then | the call answers `closed` at once, as wasmtime asks the stream for room before it waits |

## `NW-230` A stream's failure reaches the guest as the code `network-error-code` gives

| Attribute | Value |
| --- | --- |
| refines | `NW-074` |
| relates | `NW-097` |

| Step | Statement |
| --- | --- |
| Given | a socket stream whose read or write fails on the host, or a Net::HTTP request body whose write does |
| When | the guest asks `network-error-code` for the failure |
| Then | it answers the code a socket call's failure maps to, and the guest's Net::HTTP raises that code's `Errno`. `to-debug-string` only names the failure for people, as `io.wit` warns against parsing it |

## `NW-231` A blocking flush whose stream closes while it waits answers success

| Attribute | Value |
| --- | --- |
| refines | `NW-229` |
| relates | `NW-294` |

| Step | Statement |
| --- | --- |
| Given | a guest's output stream that took every byte of a `blocking-write-and-flush` |
| When | the stream closes while the call waits for the bytes to leave |
| Then | the call answers success, as wasmtime-wasi-io ignores `closed` from its flush |

## `NW-232` A forked child letting an inherited socket go leaves its parent watching it

| Attribute | Value |
| --- | --- |
| relates | `S-216` |

| Step | Statement |
| --- | --- |
| Given | a process watching a guest's host socket, then forked |
| When | the child lets that socket go |
| Then | the parent still wakes on the socket's events. Linux shares the epoll instance across a fork, so the child removes no entry |

## `NW-233` An Invocation's end aborts a socket something still waits on

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |
| relates | `NW-164` |

| Step | Statement |
| --- | --- |
| Given | a TCP socket or an HTTP request still connecting, or waiting on its peer |
| When | the Invocation ends |
| Then | each waiter wakes with `ECONNABORTED`, and the request answers `connection-terminated` wherever it stood. Linux's `tcp_abort` ends a socket from outside this way |

## `NW-234` Invocations at once each reach only the entry their own Context gave

| Attribute | Value |
| --- | --- |
| refines | `NW-006` |
| relates | `MT-063` |

| Step | Statement |
| --- | --- |
| Given | several Threads sharing one Sandbox with an egress entry named `api`, each Context replacing it with its own entry |
| When | their invocations look a name up at once |
| Then | each lookup is judged by its own invocation's entry alone, and the Sandbox's own entry is left as it was |

## `NW-235` A stopped reactor wakes everything that waits on it

| Attribute | Value |
| --- | --- |
| refines | `NW-233` |
| relates | `NW-232` |

| Step | Statement |
| --- | --- |
| Given | a socket or a lookup waiting on the one thread that watches every host socket of the process |
| When | that thread stops, as a panic or a failed poll ends it |
| Then | each socket's waiter wakes with `ECONNABORTED`, and a lookup stops waiting on it at once. The next socket starts another reactor, so no wait lasts until its deadline |

## `NW-236` A request moves on the thread that waits for it

| Attribute | Value |
| --- | --- |
| refines | `NW-058` |
| relates | `NW-085` |

| Step | Statement |
| --- | --- |
| Given | two Sandboxes on two threads, one with a lookup or an HTTP request whose work takes long |
| When | the other waits on a socket that its peer is ready to answer |
| Then | the second wait ends at once, since a request moves only as its own guest polls or reads it. A request no guest polls stays where it stood |

## `NW-237` A forked child's guest connects as its parent's did

| Attribute | Value |
| --- | --- |
| relates | `S-216`, `NW-232` |

| Step | Statement |
| --- | --- |
| Given | a process whose guest exchanged data over a host socket, then forked outside any run |
| When | the child's guest connects and exchanges data again |
| Then | the exchange answers as in the parent. A forked child inherits no thread, so what watches its sockets is its own |

## `NW-238` A script's Net::HTTP raises WriteTimeout once its body is not taken

| Attribute | Value |
| --- | --- |
| refines | `NW-068` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint that takes none of the request body |
| When | the script posts a megabyte body, its `write_timeout` a hundredth of a second |
| Then | it raises `Net::WriteTimeout` once the body fills the buffers, as CRuby's does. `read_timeout` runs from the connect, as wasi-http's first-byte timeout does. CRuby's starts once the body is written |

## `NW-239` A write past the send buffer waits for the queue to drain

| Attribute | Value |
| --- | --- |
| refines | `NW-116` |

| Step | Statement |
| --- | --- |
| Given | a connected TCP socket whose peer does not read |
| When | the guest writes more than its send buffer holds |
| Then | the socket takes what the send buffer has left. Past that a write answers `EAGAIN` and the socket polls unwritable. It polls writable again once the host takes the queue |

## `NW-240` An exchange let go shuts its connection down before closing it

| Attribute | Value |
| --- | --- |
| refines | `NW-082` |
| relates | `NW-048` |

| Step | Statement |
| --- | --- |
| Given | an HTTP exchange on an open connection, its response unanswered, partly read, or read to its end |
| When | the exchange lets the connection go |
| Then | the connection shuts down before it closes, waiting for no answer. Over TLS that sends the closure alert RFC 8446 asks, as CRuby's `sysclose` does |

## `NW-241` A request declares that its connection carries no other

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `NW-082`, `NW-105`, `NW-240` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a server that reads no request body and honours the `close` option |
| When | the guest sends a request whose body spells another, or one far past the socket's buffers |
| Then | each carries `connection: close`, as RFC 9112 § 9.3 asks of a client reusing no connection. The server runs nothing behind it, and the guest reads the response whole. CRuby's started session sends none, since it reuses its connection |

## `NW-242` A CONNECT request is refused unsent

| Attribute | Value |
| --- | --- |
| refines | `NW-184` |
| relates | `NW-219`, `NW-050` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint with no rules, and a credential bound to it |
| When | the guest sends a request whose method is CONNECT, in any case |
| Then | it answers `Denied`, dialing nothing and asking no credential. CONNECT takes only authority-form, and a tunnel would carry bytes no rule judged. CRuby sends it |

## `NW-243` A credential is never set on a TRACE request

| Attribute | Value |
| --- | --- |
| refines | `NW-050` |
| relates | `NW-052`, `NW-242` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint with no rules, and a credential bound to it |
| When | the guest sends the placeholder over HTTPS in a TRACE, in any case |
| Then | it goes with the placeholder unchanged, and the credential is never asked for its value. The server echoes what it reads, so RFC 9110 § 9.3.8 bars a secret there |

## `NW-244` A TRACE request carrying content is refused unsent

| Attribute | Value |
| --- | --- |
| refines | `NW-184` |
| relates | `NW-243` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint with no rules, and a credential bound to it |
| When | the guest sends a TRACE with a body, its method in any case |
| Then | it answers `Denied`, dialing nothing and asking no credential. RFC 9110 § 9.3.8 lets a client send no content in one. CRuby sends it |

## `NW-245` An output stream permits what the send buffer has left

| Attribute | Value |
| --- | --- |
| refines | `NW-239` |
| relates | `NW-159`, `NW-171` |

| Step | Statement |
| --- | --- |
| Given | a connected TCP socket's output stream, part of its send buffer queued |
| When | the guest writes every byte `check-write` permits, then shuts the stream's sending side |
| Then | the permit is what the send buffer has left. The write answers success, and the peer reads every byte in order |

## `NW-247` An output stream polls unready while it permits nothing

| Attribute | Value |
| --- | --- |
| refines | `NW-239` |
| relates | `NW-245` |

| Step | Statement |
| --- | --- |
| Given | a connected TCP socket's output stream, its peer not reading |
| When | the guest writes each permit until `check-write` answers zero, then polls the stream |
| Then | the pollable is not ready. Once the peer reads, it becomes ready, and `check-write` permits again. The peer reads every byte written, in order |

## `NW-248` A guest's connection holds one host descriptor

| Attribute | Value |
| --- | --- |
| relates | `NW-146`, `RT-415` |

| Step | Statement |
| --- | --- |
| Given | a host process with one descriptor left once its reactor stands |
| When | the guest opens a TCP connection or makes an HTTP request to a loopback server |
| Then | each lands, as each holds one host socket |

## `NW-249` A connect the host has no thread to watch answers EAGAIN

| Attribute | Value |
| --- | --- |
| relates | `NW-022` |

| Step | Statement |
| --- | --- |
| Given | a process that can start no more threads, before any guest socket was watched |
| When | a guest connects a UDP socket |
| Then | the connect answers `EAGAIN`, never a Trap. A connect once threads are free succeeds |

## `NW-250` A name no DNS query carries answers no name before it is held

| Attribute | Value |
| --- | --- |
| refines | `NW-024` |

| Step | Statement |
| --- | --- |
| Given | a guest naming a host past the 255 bytes a DNS query carries, through the system resolver or a Mock |
| When | it looks the name up, or sends an HTTP request to it |
| Then | the lookup answers `name-unresolvable` at once, as glibc's `res_hnok` refuses it, and the request fails as one with no address. No query is sent, and the lookup takes no place of the open connection limit |

## `NW-251` A request body holds one socket buffer on the host

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `NW-238` |

| Step | Statement |
| --- | --- |
| Given | a request handed to `handle`, its server reading the body slowly |
| When | the guest writes a body larger than a socket buffer |
| Then | `check-write` permits what one socket buffer has left. The output stream polls unready until the server takes what is held. The server reads every byte in order |

## `NW-252` A header list and an unsent request each take an open file

| Attribute | Value |
| --- | --- |
| refines | `NW-146` |

| Step | Statement |
| --- | --- |
| Given | a guest whose open files fill its open file limit |
| When | it builds a header list, or reads a response's headers as a copy |
| Then | the call traps, since it has no error for it. A request built from a list takes the list's place. `handle` hands the request's place to the response's future. The response and each body share it, and the last of them dropped gives it back |

## `NW-253` A lookup past the connection limit asks no resolver

| Attribute | Value |
| --- | --- |
| refines | `NW-059` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose `connection_limit` an invocation already spent |
| When | the guest looks up a name it has not translated |
| Then | the lookup answers `temporary-resolver-failure`, as `getaddrinfo` answers `EAI_AGAIN`. No resolver is asked |

## `NW-254` Each address a request dials spends the connection limit

| Attribute | Value |
| --- | --- |
| refines | `NW-059` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose `connection_limit` is 1, and a name whose addresses each refuse a connection |
| When | the guest sends a request to that name |
| Then | the request dials one address and fails with `connection-limit-reached`. One request spends its lookup and first address together |

## `NW-255` An attempt that never leaves the host spends nothing

| Attribute | Value |
| --- | --- |
| refines | `NW-059` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox whose `connection_limit` is 1 |
| When | the guest makes attempts a policy or the endpoints refuse, and looks up an address or a name it translated |
| Then | each answers as it would under no limit, and the next connect still dials. The host app's code it asks is the host app's to bound |

## `NW-256` One look at a request moves it a bounded way

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `NW-205` |

| Step | Statement |
| --- | --- |
| Given | a request whose connection always has more to read, as a peer sending endless informational responses |
| When | its guest looks at the request, or waits on it or on room in its body |
| Then | each look reads at most 128 times, as tokio's budget bounds one poll of a task. The request wakes its own wait, so the wait looks again. Its timeouts and its run's stop so come in between looks |

## `NW-257` A quiet socket leaves its waiter asleep

| Attribute | Value |
| --- | --- |
| relates | `NW-174` |

| Step | Statement |
| --- | --- |
| Given | a TCP or UDP socket whose peer sends nothing, with nothing of its own left to send |
| When | its guest waits on it to read |
| Then | the wait sleeps until its deadline, woken by nothing in between. Linux wakes its waiters as data arrives, or as room returns to a writer that found none (`SOCK_NOSPACE`) |

## `NW-258` A request that ends before its body is taken answers for itself

| Attribute | Value |
| --- | --- |
| refines | `NW-238` |
| relates | `NW-230` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint whose server refuses the connect, or resets it |
| When | the script posts a body past what the host holds, with no `write_timeout` |
| Then | it raises what the request with a short body raises, `Errno::ECONNREFUSED` or `EOFError`. The write waits for nothing. Linux fails a write to a pipe whose reader closed with `EPIPE` |

## `NW-259` A script names the classes a connect in progress raises, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-129` |
| relates | `NW-130`, `RF-015` |

| Step | Statement |
| --- | --- |
| Given | a script under any Sandbox |
| When | it reads `IO::EINPROGRESSWaitReadable` and `IO::EINPROGRESSWaitWritable` |
| Then | each is an `Errno::EINPROGRESS`, numbered 115, that is an `IO::WaitReadable` or an `IO::WaitWritable`, as CRuby's `io.c` defines them beside `IO::EAGAINWaitReadable` |

## `NW-260` A script's Net::HTTP request helpers send as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer |
| When | the script sends `request_get` with a block, then `request_head`, `request_post`, and `request_put` |
| Then | the server reads each method, path, and data. Each answers the response, a `HEAD` answer's body `nil`, as CRuby's does |

## `NW-261` A script's own `request` sees every Net::HTTP request, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |
| relates | `NW-260` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer, and a script prepending a module to `Net::HTTP` |
| When | the script sends `request`, each request method, `Net::HTTP.get`, and `get` within `Net::HTTP.start` |
| Then | each reaches the module's `request`. One outside a session reaches it unstarted, then through `start` started, as CRuby's does |

## `NW-262` A script's generic Net::HTTP request names its own method, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |
| relates | `NW-261` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer |
| When | the script builds `Net::HTTPGenericRequest.new` with a method, whether each body is permitted, and a path, then sends it |
| Then | the server reads that method. `request_body_permitted?` and `response_body_permitted?` answer what it was told, as CRuby's do |

## `NW-263` A script's Net::HTTP `send_request` sends the method it names, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-262` |
| relates | `NW-261` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer |
| When | the script calls `send_request` for `PATCH` with data, then for `HEAD` and `PURGE` without |
| Then | the server reads each method, path, and data. A `HEAD` answer's body is `nil`, as CRuby's `send_request` permits it none |

## `NW-264` A script's Net::HTTP sends TRACE and the WebDAV methods, as CRuby's

| Attribute | Value |
| --- | --- |
| refines | `NW-262` |
| relates | `NW-120` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer |
| When | the script sends `trace`, `propfind`, `proppatch`, `mkcol`, `copy`, `move`, `lock`, and `unlock` |
| Then | the server reads each method, body, and header. `propfind` sends `Depth: 0` unless given headers, as CRuby's does |

## `NW-265` A script's Net::HTTP takes a URI where CRuby's does

| Attribute | Value |
| --- | --- |
| refines | `NW-262` |
| relates | `UR-008`, `NW-208` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer |
| When | the script sends through `Net::HTTP.get`, `get_response`, `post`, `put`, and `post_form` with a URI, then builds and sends requests from URIs |
| Then | the server reads each path, body, and the URI's user. A response answers its request's URI on the session's port, and a non-HTTP or hostless URI raises `ArgumentError`. A URI writes no `Host`, where CRuby's does |

## `NW-266` A Mock's trusted CA is the only root its HTTPS trusts

| Attribute | Value |
| --- | --- |
| refines | `NW-212` |
| relates | `NW-049` |

| Step | Statement |
| --- | --- |
| Given | a Mock trusting a CA, and an `http` endpoint naming a name. The Mock routes the name to a server that CA certified |
| When | the script sends an HTTPS request to that name. It sends again through a Mock trusting no CA. It sends once more through one trusting the server's own certificate, self-signed as a CA |
| Then | the first reads the server's response, and the others raise `OpenSSL::SSL::SSLError`. A Mock trusting no CA trusts the OS's store. A CA's certificate never ends a chain, as the CA/Browser Forum's Baseline Requirements set. A Mock given text holding no certificate raises `ArgumentError`, as one given a certificate no root can be does |

## `NW-267` A Mock's pair answers a guest's dial with the Host App's end

| Attribute | Value |
| --- | --- |
| refines | `NW-212` |
| relates | `NW-213` |

| Step | Statement |
| --- | --- |
| Given | a Mock paired twice at one address, routing and refusing others, and a `tcp` endpoint naming each |
| When | the guest connects to the paired address three times, writing on each, then to the routed and the refused ones |
| Then | the first two take the pairs in order, and the Host App's ends read each write and answer it. The third raises `Errno::ECONNREFUSED`, as pairs come before routes and refusals. The routed one reaches its server, the refused one raises its errno, and the Mock reads back each dial |

## `NW-268` A request over a Mock's pair reaches the Host App's end

| Attribute | Value |
| --- | --- |
| refines | `NW-267` |
| relates | `NW-266` |

| Step | Statement |
| --- | --- |
| Given | a Mock trusting a test's CA, paired at the address a name resolves to, and an `http` endpoint naming it |
| When | the script sends an HTTP request, then an HTTPS one, while the Host App serves each through its end |
| Then | the Host App reads each request, and the script reads each response. Over HTTPS the Host App ends TLS on its end, with a certificate that CA issued |

## `NW-269` A pair the guest never took ends with its Mock

| Attribute | Value |
| --- | --- |
| refines | `NW-267` |

| Step | Statement |
| --- | --- |
| Given | a Mock holding a pair no dial took |
| When | the Mock is dropped |
| Then | the Host App's end reads end of file, as a closed peer's socket does |

## `NW-270` A pair's loopback connection is its own

| Attribute | Value |
| --- | --- |
| refines | `NW-267` |

| Step | Statement |
| --- | --- |
| Given | a loopback listener another connection reached before the pair's own |
| When | the Mock pairs through that listener |
| Then | the pair is refused rather than joined to a stranger, as CPython's `socketpair` checks both ends since CVE-2024-3219 |

## `NW-271` A forked child holds no pair its parent made

| Attribute | Value |
| --- | --- |
| refines | `NW-267` |
| relates | `FS-222` |

| Step | Statement |
| --- | --- |
| Given | a Mock's pair, and a child forked after the pair was made |
| When | the child's guest, then the parent's, connects to the paired address and writes |
| Then | the child's connect raises `Errno::ECONNREFUSED`, and the Host App's end reads the parent's write alone. A pair is the guest's of the process that made it |

## `NW-272` A denial in one entry refuses what another entry allows

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |

| Step | Statement |
| --- | --- |
| Given | an entry denying `/admin` at an `http` endpoint, and another entry with no rules at that host and port |
| When | the guest sends requests to `/admin`, to `/%61dmin`, and to another path there |
| Then | the first two are refused and the third passes. A denial reaches every endpoint at that host and port. A path servers may spell apart is refused with it |

## `NW-273` A header rewrite sets and removes a bound request's headers

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |
| relates | `NW-051` |

| Step | Statement |
| --- | --- |
| Given | an entry whose header rewrite sets `x-request-id` and removes `x-forwarded-for`, beside an `http` endpoint |
| When | the guest sends both headers twice and another header, over HTTP and over HTTPS |
| Then | the server reads the rewrite's `x-request-id` once in place of the guest's values, and no `x-forwarded-for`. The other header reaches it as sent. A request to another entry's endpoint goes as the guest sent it |

## `NW-274` A TRACE request takes the header rewrites but no credential

| Attribute | Value |
| --- | --- |
| refines | `NW-273` |
| relates | `NW-243` |

| Step | Statement |
| --- | --- |
| Given | an entry with a header rewrite and a credential bound to an exact host over HTTPS |
| When | the guest sends a TRACE carrying the placeholder there |
| Then | the server reads the rewrite's header and the placeholder unchanged, and the credential is never asked. A rewrite's values are no secret, so a server echoing them reveals nothing |

## `NW-275` A rewrite or a credential writing a header the guest may not set refuses the request

| Attribute | Value |
| --- | --- |
| refines | `NW-273` |
| relates | `NW-041` |

| Step | Statement |
| --- | --- |
| Given | an entry whose header rewrite or credential writes `host`, `content-length`, `transfer-encoding`, or `connection` |
| When | the guest sends a request the entry binds |
| Then | it answers `Denied` and nothing is dialed. The seam frames every request itself, so a header the guest may not set is no rewrite's or credential's either |

## `NW-276` Two writers of one header refuse the request

| Attribute | Value |
| --- | --- |
| refines | `NW-273` |
| relates | `NW-051` |

| Step | Statement |
| --- | --- |
| Given | two header rewrites, two credentials, or a rewrite and a credential writing one header in any case |
| When | the guest sends a request they bind |
| Then | it answers `Denied` and nothing is dialed, since no order between them says which value the server should read |

## `NW-277` A written value goes without the blanks around it, and one holding a line break refuses the request

| Attribute | Value |
| --- | --- |
| refines | `NW-273` |
| relates | `NW-051`, `NW-279` |

| Step | Statement |
| --- | --- |
| Given | a header rewrite or a credential answering a value |
| When | the value has spaces or tabs around it, ends in CR or LF, or is only those. Another holds CR or LF before other bytes |
| Then | the value goes without them, as RFC 9110 § 5.5 leaves them out of a field's value. So a server echoes the value kobako compares. A value left empty sets nothing. A value holding a line break inside answers `Denied` and nothing is dialed, since it would split the header |

## `NW-278` A credential is handed the request as the rewrites left it

| Attribute | Value |
| --- | --- |
| refines | `NW-273` |
| relates | `NW-050` |

| Step | Statement |
| --- | --- |
| Given | an entry whose header rewrite sets `x-tenant`, and its credential choosing its secret by that header |
| When | the guest sends the request with its own `x-tenant` values |
| Then | the credential reads the rewrite's value, never the guest's, so the server reads the secret the rewrite's value chose |

## `NW-279` A response header carrying a credential's value never reaches the guest

| Attribute | Value |
| --- | --- |
| refines | `NW-050` |

| Step | Statement |
| --- | --- |
| Given | a credential bound to a request, and a server echoing the request's headers in its response's |
| When | the guest reads the response |
| Then | each response header whose value holds a value the credential set is removed, and every other header reaches the guest. The body is the server's, and goes as sent |

## `NW-280` A Ruby header rewrite sets and removes a request's headers

| Attribute | Value |
| --- | --- |
| refines | `NW-273` |

| Step | Statement |
| --- | --- |
| Given | a `#network` block whose `headers` block answers a Hash setting one header and mapping another to `nil` |
| When | the script sends a request carrying both through `Net::HTTP` |
| Then | the server reads the set header and not the removed one. The block is handed a `Kobako::Egress::Request`. A block that raises a `StandardError` refuses the request, which raises `Errno::EACCES` |

## `NW-281` Any object answering call is a Ruby credential

| Attribute | Value |
| --- | --- |
| refines | `NW-226` |

| Step | Statement |
| --- | --- |
| Given | an entry whose `credentials` answer an object of the Host App's own answering `call` with a Hash of headers |
| When | the script sends a bound request over HTTPS through `Net::HTTP` |
| Then | the server reads the object's headers. The object is asked for each bound request, and `nil` sends none of its headers |

## `NW-282` A credential's subclass answers call its own way

| Attribute | Value |
| --- | --- |
| refines | `NW-281` |
| relates | `NW-050` |

| Step | Statement |
| --- | --- |
| Given | an entry whose credential subclasses `Kobako::Egress::Credential::Replace`, its `call` adding a header to what `super` answers |
| When | the script sends a bound HTTPS request carrying the placeholder through `Net::HTTP` |
| Then | the server reads the secret and the added header, as the subclass's own `call` is asked. A subclass leaving `call` alone sets only the secret. One of `Kobako::Egress::Credential` without its own `call` raises `NotImplementedError` to the Host App |

## `NW-283` A TCP socket never listens

| Attribute | Value |
| --- | --- |
| refines | `NW-016` |
| relates | `NW-114` |

| Step | Statement |
| --- | --- |
| Given | an unbound TCP socket |
| When | the guest sets a listen backlog, starts a listen, finishes it, and accepts |
| Then | the listen answers `access-denied`, since an egress entry only reaches a peer. A backlog of zero is refused. Any other is taken until the socket connects, as `tcp.wit` has it. Finishing answers `not-in-progress`, accepting `invalid-state`, and the socket never reads as listening |

## `NW-284` A UDP socket's remote end is the peer it streams to

| Attribute | Value |
| --- | --- |
| refines | `NW-053` |
| relates | `NW-153` |

| Step | Statement |
| --- | --- |
| Given | a UDP endpoint naming a peer |
| When | the guest asks a socket for `remote-address` unbound, bound, then streaming to the peer |
| Then | the streaming socket answers the peer's address. Unbound and bound it answers `invalid-state`, as wasmtime-wasi answers a socket with no peer |

## `NW-285` A skip discards what a read would answer

| Attribute | Value |
| --- | --- |
| relates | `NW-092` |

| Step | Statement |
| --- | --- |
| Given | a connected socket's input stream, whose peer sent five bytes |
| When | the guest skips three of them, then reads |
| Then | the skip answers three, and the read answers the last two |

## `NW-286` A splice moves what one stream holds into another

| Attribute | Value |
| --- | --- |
| relates | `NW-092` |

| Step | Statement |
| --- | --- |
| Given | a connected socket whose peer sent three bytes |
| When | the guest splices its input stream into its output stream, blocking, asking for more than was sent |
| Then | it answers three, and the peer reads back the three bytes |

## `NW-287` Zeroes are written as bytes are

| Attribute | Value |
| --- | --- |
| refines | `NW-073`, `NW-092` |

| Step | Statement |
| --- | --- |
| Given | a connected socket's output stream |
| When | the guest writes zeroes past the permit `check-write` gave, past 4096 blocking, then three blocking |
| Then | the first two trap, as the same bytes written would. The peer reads three zero bytes |

## `NW-288` A socket answers the family it was made for

| Attribute | Value |
| --- | --- |
| relates | `NW-066` |

| Step | Statement |
| --- | --- |
| Given | a TCP and a UDP socket made for IPv4 |
| When | the guest asks each for its `address-family` |
| Then | each answers IPv4, as Linux's `SO_DOMAIN` reads the family a socket was made for |

## `NW-289` A header list answers lookups and changes as wasi-http's does

| Attribute | Value |
| --- | --- |
| relates | `NW-093` |

| Step | Statement |
| --- | --- |
| Given | a header list built from entries naming `a` twice and `B` once |
| When | the guest reads `A` and `b`, sets `a`, deletes `B`, then builds lists naming an invalid and a forbidden header |
| Then | the reads find both values of `a` and that `b` is there. The list then holds `a` alone, and the builds are refused |

## `NW-290` A request reads back its parts, and its headers cannot change

| Attribute | Value |
| --- | --- |
| relates | `NW-093` |

| Step | Statement |
| --- | --- |
| Given | a request whose method, scheme, authority, and path were set |
| When | the guest reads each, then changes the request's headers and a clone of them |
| Then | it reads back what was set. The headers refuse the change as immutable, and the clone takes it |

## `NW-291` A body's trailers are none, answered once

| Attribute | Value |
| --- | --- |
| relates | `NW-040` |

| Step | Statement |
| --- | --- |
| Given | a response's body the guest finished |
| When | the guest waits on its trailers and asks for them twice |
| Then | the wait is ready at once, the first answer holds no trailers, and the second answers an error |

## `NW-292` A body's stream failure reads as the HTTP error behind it

| Attribute | Value |
| --- | --- |
| relates | `NW-040` |

| Step | Statement |
| --- | --- |
| Given | stream failures for a part past its timeout, a body ended short, and one breaking its framing. Then TLS failing, a reset, and one no exchange makes |
| When | the guest asks `http-error-code` of each |
| Then | they answer `connection-read-timeout`, `HTTP-response-incomplete`, `HTTP-protocol-error`, `TLS-protocol-error`, `connection-terminated`, and none |

## `NW-293` A script's Net::HTTP raises Net::ReadTimeout for a body that stalls past its read timeout

| Attribute | Value |
| --- | --- |
| refines | `NW-068` |
| relates | `NW-119`, `NW-292` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint naming a peer that sends part of a sized body, then stalls holding the connection open |
| When | the script reads the body with `read_timeout` set to a tenth of a second |
| Then | it raises `Net::ReadTimeout` once the limit passes, as CRuby's does, rather than answering what arrived. The host bounds each part of the body by `read_timeout`, as it bounds the head |

## `NW-294` A request body nothing will send is let go

| Attribute | Value |
| --- | --- |
| refines | `NW-251` |
| relates | `NW-252` |

| Step | Statement |
| --- | --- |
| Given | a request body holding bytes the guest wrote |
| When | the guest drops the request, `handle` refuses it, or no server takes its connection |
| Then | the host keeps none of the bytes. A flush returns at once, and the next `check-write` answers closed |

## `NW-295` A request's timeouts end a wait to write its body

| Attribute | Value |
| --- | --- |
| refines | `NW-205` |
| relates | `NW-068`, `NW-238`, `NW-294` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint whose connect never opens, or whose server reads nothing |
| When | the guest waits to write a body past the connect's or the head's timeout |
| Then | the stream closes, and the response answers that timeout. A script's `Net::HTTP` raises `Net::OpenTimeout` or `Net::ReadTimeout`, as for a short body. Once the head arrived, no timeout of the request ends a write |

## `NW-296` A request body is sent whole past a response that came first

| Attribute | Value |
| --- | --- |
| refines | `NW-037` |
| relates | `NW-116`, `NW-295`, `NW-297` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint whose server answers before it reads the request's body |
| When | the script posts a megabyte body, the response short or past what the host holds of it |
| Then | the server reads the whole body, and `Net::HTTP` answers the whole response, as CRuby's does. A server that closes first ends the body there |

## `NW-297` A flush of a request body waits until the host took it

| Attribute | Value |
| --- | --- |
| refines | `NW-296` |
| relates | `NW-294` |

| Step | Statement |
| --- | --- |
| Given | a request body written past what its server read |
| When | the guest flushes it, and its invocation ends once the flush is done |
| Then | the flush waits while kobako holds any of the body, and the server reads every byte written |

## `NW-298` A response that arrived is read though its server closed on the request

| Attribute | Value |
| --- | --- |
| refines | `NW-296` |
| relates | `NW-119` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint whose server answers, then closes with the request's body unread, once its whole answer arrived |
| When | the script posts a body past what the host takes at once |
| Then | `Net::HTTP` answers the whole response, however long, as CRuby's reads one past the `EPIPE` its write met. What the server still held as it closed is lost with the reset |

## `NW-299` A response a reset cuts short raises rather than answering what arrived

| Attribute | Value |
| --- | --- |
| refines | `NW-298` |
| relates | `NW-119`, `NW-292` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint whose server resets the connection inside a body its `content-length` bounds |
| When | the script posts to it |
| Then | `Net::HTTP` raises `Errno::ECONNRESET`, as CRuby's `ignore_eof` passes over an end alone |

## `NW-300` A request body is sent whole to a server that closed its own side

| Attribute | Value |
| --- | --- |
| refines | `NW-296` |
| relates | `NW-298` |

| Step | Statement |
| --- | --- |
| Given | an HTTP endpoint whose server answers a whole response, closes its own side, and reads on. Over TLS it may send no closure alert first |
| When | the script posts a megabyte body |
| Then | the server reads the whole body, and `Net::HTTP` answers the response. RFC 9112 § 9.6 has a server close its side first and read on. A response only the server's end bounds ends the request there |

## `NW-301` A response TLS fails inside raises rather than answering what arrived

| Attribute | Value |
| --- | --- |
| refines | `NW-040` |
| relates | `NW-292`, `NW-299` |

| Step | Statement |
| --- | --- |
| Given | an HTTPS endpoint whose server, inside its response, sends a record failing its check or closes with no closure alert |
| When | the script reads the response, whatever bounds its body |
| Then | `Net::HTTP` raises `OpenSSL::SSL::SSLError`, as CRuby's does. Anyone on the path can end a connection so, and RFC 8446 § 6.1 has the alert tell the difference |

## `NW-302` A wait for a body's next part starts as its guest waits

| Attribute | Value |
| --- | --- |
| refines | `NW-205` |
| relates | `NW-293` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint whose server sent part of a body and holds the rest |
| When | the guest reads that part, is busy elsewhere, then reads again |
| Then | the timeout runs from the read that found nothing, as CRuby's `read_timeout` bounds each read. A guest slow to read spends none of it |

## `NW-303` An HTTPS connect's timeout covers its TLS

| Attribute | Value |
| --- | --- |
| refines | `NW-205` |
| relates | `NW-068` |

| Step | Statement |
| --- | --- |
| Given | an HTTPS endpoint naming a server that accepts and never answers TLS |
| When | the script sends a request whose `open_timeout` is shorter than its `read_timeout` |
| Then | it raises `Net::OpenTimeout`, as CRuby's `Net::HTTP#connect` bounds the handshake |

## `NW-304` A response body that failed never reads as whole

| Attribute | Value |
| --- | --- |
| refines | `NW-042` |
| relates | `NW-192`, `NW-293`, `NW-301` |

| Step | Statement |
| --- | --- |
| Given | a request's block whose read of the body raised, as the server closed inside a chunk or stalled past `read_timeout` |
| When | the script rescues that error and reads the body again, in the block and after the request |
| Then | in the block, the read raises that error again, and a `dest` holds what arrived. The request raises it too. After the request, the read raises `IOError`, as CRuby's does |

## `NW-305` The process holds so many connections past their runs

| Attribute | Value |
| --- | --- |
| refines | `NW-164` |
| relates | `NW-022`, `RT-469` |

| Step | Statement |
| --- | --- |
| Given | a process holding 64 connections still sending past the Invocations that made them |
| When | another Invocation ends with bytes its peer has yet to read |
| Then | that connection resets at once, as Linux resets an orphan past `tcp_max_orphans`. Each connection that closes gives its place back |

## `NW-306` A forked child keeps no connection its parent still sends on

| Attribute | Value |
| --- | --- |
| refines | `NW-164` |
| relates | `NW-237`, `RT-469` |

| Step | Statement |
| --- | --- |
| Given | a process still sending on a connection past the Invocation that made it |
| When | it forks, then gives the connection up |
| Then | the peer reads the reset while the child still runs, as the child holds no copy of the socket |

## `NW-307` A connection keeps its place past its run for one fixed span

| Attribute | Value |
| --- | --- |
| refines | `NW-305` |
| relates | `NW-164`, `RT-469` |

| Step | Statement |
| --- | --- |
| Given | a connection still sending past the Invocation that made it, whose peer takes its bytes slowly |
| When | 102.2 seconds pass since the Invocation ended |
| Then | the connection resets and gives its place back, whatever its peer took meanwhile. Every Invocation shares those places, so no peer holds one longer |

## `NW-308` Stray replies to a lookup delay neither its deadline nor its run's

| Attribute | Value |
| --- | --- |
| refines | `NW-024` |
| relates | `NW-228`, `NW-236` |

| Step | Statement |
| --- | --- |
| Given | a Linux host whose name server keeps sending datagrams that answer no question the lookup asked |
| When | the guest looks a name up, or sends an HTTP request that looks its host up |
| Then | each datagram is dropped, and the lookup still gives the server up on time, as glibc's `send_dg` does. The run's own time limit still ends it, and a true reply among them still counts |

## `NW-309` A frozen buffer takes nothing from a socket

| Attribute | Value |
| --- | --- |
| refines | `NW-189` |

| Step | Statement |
| --- | --- |
| Given | a `TCPSocket` and a `UDPSocket` whose peers' bytes came |
| When | the script hands each receive a frozen buffer |
| Then | it raises `FrozenError` before it takes a byte, and the next receive answers them all, as CRuby's do |

## `NW-310` Each header reads whole whatever its block does

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |
| relates | `NW-104`, `NW-109` |

| Step | Statement |
| --- | --- |
| Given | a request holding several headers |
| When | the script takes each by `each_header`, its block making enough objects that the guest collects garbage. Then it deletes one ahead |
| Then | the block takes each name with its own value. The one deleted is passed over, as CRuby's `Hash#each` does |

## `NW-311` A socket its own block closes yields no more

| Attribute | Value |
| --- | --- |
| relates | `NW-118`, `FL-119` |

| Step | Statement |
| --- | --- |
| Given | a TCP socket holding more than one read's first line, character, or byte |
| When | the block of `each_line`, `each_char`, or `each_byte` closes it at the first |
| Then | the call raises `IOError` rather than yield what an earlier read held, as CRuby's does |

## `NW-312` A request whose method gives content a meaning declares an empty one

| Attribute | Value |
| --- | --- |
| relates | `NW-261` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint and requests carrying no content |
| When | the script sends a POST, a PUT, and a PATCH, then a GET and a DELETE |
| Then | the first three carry `content-length: 0`, as RFC 9110 § 8.6 asks. The others declare no length |

## `NW-313` A rule no request could match is refused

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |
| relates | `NW-008` |

| Step | Statement |
| --- | --- |
| Given | a rule whose method is `*` or no HTTP token, or whose path is no pattern of one |
| When | the rule is built in Ruby, or the invocation compiles it |
| Then | it is refused as the Host App's argument error, since a denial matching nothing would deny nothing. A path starts with `/` or a `**` segment, holds no query or fragment, and takes `**` as a whole segment. In Ruby, `any` in any case is every method |

## `NW-314` A failure that comes amid a batch of datagrams answers the next read

| Attribute | Value |
| --- | --- |
| refines | `NW-087` |
| relates | `NW-115` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket holding several datagrams |
| When | they are read as one batch, and a failure reaches the socket meanwhile |
| Then | the batch is whole. The next read answers the failure once, as Linux's `do_recvmmsg` keeps it in `sk_err` |

## `NW-315` A wildcard alone names every name and no address

| Attribute | Value |
| --- | --- |
| refines | `NW-029` |
| relates | `NW-013` |

| Step | Statement |
| --- | --- |
| Given | an endpoint whose host is `*` |
| When | the guest looks a name up and connects to it, or connects to a literal address |
| Then | any name may be looked up, and led to a public address or a CIDR written beside it. No literal address passes, so another endpoint's literal address meets no denial of this one. No credential binds to it |

## `NW-316` A wildcard no name could match is refused

| Attribute | Value |
| --- | --- |
| refines | `NW-008` |
| relates | `NW-313` |

| Step | Statement |
| --- | --- |
| Given | an endpoint whose host holds a `*` other than alone or as its first label |
| When | the invocation compiles it |
| Then | it is refused as the Host App's argument error, since a denial matching nothing would deny nothing |

## `NW-317` An endpoint written as a mapped address holds the IPv4 one

| Attribute | Value |
| --- | --- |
| refines | `NW-013` |
| relates | `NW-012` |

| Step | Statement |
| --- | --- |
| Given | an endpoint whose host or `addresses` is an IPv4-mapped address or prefix |
| When | the guest connects to the IPv4 address inside |
| Then | the endpoint holds it, as every address is judged as the IPv4 one it carries. A host carrying one as a compatible or a NAT64 address is refused. So is one carrying it in a prefix shorter than 96 |

## `NW-318` A UDP socket reaches a second peer wherever the first was

| Attribute | Value |
| --- | --- |
| refines | `NW-088` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket connected to a loopback peer, under a cap of one connection |
| When | it connects to a peer the host cannot repoint that socket at |
| Then | the connect succeeds from a fresh host socket and port, as WASI's `stream` disconnects first |

## `NW-319` An egress name is UTF-8 text the entry keeps

| Attribute | Value |
| --- | --- |
| relates | `NW-002`, `MT-071` |

| Step | Statement |
| --- | --- |
| Given | a Sandbox |
| When | an egress entry is named by a binary String whose bytes are UTF-8 |
| Then | the entry holds that text, and the String stays the Host App's to change. Bytes that are not UTF-8 are refused |

## `NW-320` Rules on an endpoint that speaks no requests are refused

| Attribute | Value |
| --- | --- |
| refines | `NW-313` |
| relates | `NW-044` |

| Step | Statement |
| --- | --- |
| Given | a `:tcp` or `:udp` endpoint given rules |
| When | the invocation compiles it |
| Then | it is refused as the Host App's argument error, since nothing would judge by them |

## `NW-321` A UDP socket connected again sends from the address its new peer is reached by

| Attribute | Value |
| --- | --- |
| refines | `NW-088` |
| relates | `NW-318` |

| Step | Statement |
| --- | --- |
| Given | a UDP socket connected to a loopback peer |
| When | it connects to a peer at another of the host's addresses and sends |
| Then | that peer hears from the address a fresh socket would send from, as WASI's `stream` disconnects first |

## `NW-322` A credential no request could carry is refused

| Attribute | Value |
| --- | --- |
| refines | `NW-050` |
| relates | `NW-313` |

| Step | Statement |
| --- | --- |
| Given | a placement naming a header, and a placeholder |
| When | the host app makes a credential of an empty placeholder, or of a header the guest may not set |
| Then | it is refused, since the placeholder would never be replaced |

## `NW-323` A star in a path rule stands for text within its segment

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |
| relates | `NW-157`, `NW-313` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint allowing `/**`, and denying `/admin*`, `/files/*.key`, `/a*b*c`, and `/keys/*` |
| When | the guest sends paths that begin, end, or run as each does, and some a segment deeper |
| Then | the first are refused, in another case or percent-encoded too. A star takes no text or some, and never reaches a deeper segment |

## `NW-324` A request dials only where an endpoint allowing it leads

| Attribute | Value |
| --- | --- |
| refines | `NW-044` |
| relates | `NW-025`, `NW-272` |

| Step | Statement |
| --- | --- |
| Given | an `http` endpoint leading a name to `private` and allowing GET on `/health`. Another of its host, or of `*`, leads to `public` with no rules |
| When | the name resolves to a private address, and the guest sends GET `/health` and POST `/admin` |
| Then | the first passes, and the second is refused with nothing dialed, whether one entry holds both endpoints or two do. Cilium binds a request rule to the peers its own entry selects |

## `NW-325` A credential goes only where its own endpoint leads

| Attribute | Value |
| --- | --- |
| refines | `NW-050` |
| relates | `NW-324` |

| Step | Statement |
| --- | --- |
| Given | an entry binding a credential to an exact host leading to `private`, and another entry leading that host to `public` |
| When | the host resolves to a public address, and the guest sends HTTPS with the placeholder and without it |
| Then | the first is refused with nothing dialed, since the secret would leave for an address its endpoint never opened. The second passes |

## `NW-326` A read of a length takes no more than it from a socket

| Attribute | Value |
| --- | --- |
| refines | `NW-133` |
| relates | `NW-132` |

| Step | Statement |
| --- | --- |
| Given | a TCP peer that sent more than the script asks for, and a UDP peer that answers each datagram |
| When | the script reads a few bytes with `readpartial`, `read_nonblock`, or `read`, and then calls `recv` |
| Then | `recv` answers what comes next on the TCP socket, where it raises `IOError` after a `gets`. On the UDP socket it answers the next datagram. The rest of the first is dropped, as Linux's `read(2)` drops it |

## `NW-327` A socket flushes and is no terminal

| Attribute | Value |
| --- | --- |
| refines | `NW-065` |

| Step | Statement |
| --- | --- |
| Given | a TCPSocket and a UDPSocket, each open and then closed |
| When | the script calls `flush`, `tty?`, and `isatty` |
| Then | an open one answers itself, `false`, and `false`, and a closed one raises `IOError` |

## `NW-328` An empty send after the writing side shut is a broken pipe

| Attribute | Value |
| --- | --- |
| refines | `NW-136` |

| Step | Statement |
| --- | --- |
| Given | a TCPSocket whose writing side `shutdown` shut |
| When | the script sends an empty String with `send`, `syswrite`, `write_nonblock`, and `write` |
| Then | the first three raise `Errno::EPIPE`, as Linux checks the side before the length. `write` answers 0, as CRuby's asks nothing |

## `NW-329` A sysread at the end empties its buffer

| Attribute | Value |
| --- | --- |
| refines | `NW-133` |

| Step | Statement |
| --- | --- |
| Given | a TCP peer that closed, and a String buffer holding text |
| When | the script calls `sysread` with the buffer |
| Then | it raises `EOFError` and the buffer is empty |

## `NW-330` A response body that breaks its chunk framing is a bad response

| Attribute | Value |
| --- | --- |
| refines | `NW-304` |
| relates | `NW-119`, `NW-292` |

| Step | Statement |
| --- | --- |
| Given | a server whose chunked body has a size that is no number, one too large, or bytes past a chunk |
| When | the script reads the body, rescues, and reads it again |
| Then | each read raises `Net::HTTPBadResponse`, never `EOFError`. CRuby raises either for the last two, by what the bytes after spell |

## `NW-331` A folded header and a space before its colon are read

| Attribute | Value |
| --- | --- |
| refines | `NW-062` |

| Step | Statement |
| --- | --- |
| Given | a response with a header folded over several lines, and headers with spaces or a tab before the colon |
| When | the script reads each header and the body |
| Then | a fold reads as one space, and the name goes without the space, as CRuby reads both. A length or a transfer coding written so frames the body as the plain one does |

## `NW-332` A response read leniently holds no more than a plain one could

| Attribute | Value |
| --- | --- |
| refines | `NW-331` |
| relates | `NW-204`, `NW-279` |

| Step | Statement |
| --- | --- |
| Given | folded or spaced responses with two lengths that differ, a space inside a name, or no name. Others fold a length, a CR, a NUL, or more than the buffer holds |
| When | the script reads each |
| Then | a length inside a fold is text of that header. Every other one raises `Net::HTTPBadResponse`. A folded or spaced header that echoes a credential never reaches the guest |

## `NW-333` A response CRuby reads otherwise raises

| Attribute | Value |
| --- | --- |
| refines | `NW-330` |
| relates | `NW-331` |

| Step | Statement |
| --- | --- |
| Given | a head cut short, a trailer that is no header, and a `Content-Length` no number, or two that differ |
| When | the script sends a request to each |
| Then | the head raises `EOFError`, and the rest raise `Net::HTTPBadResponse`. CRuby reads a head cut at the end of a line as whole and ignores a trailer. It raises `Net::HTTPHeaderSyntaxError` for the length |

## `NW-334` A header takes a value nested to any depth

| Attribute | Value |
| --- | --- |
| refines | `NW-104` |
| relates | `FL-127` |

| Step | Statement |
| --- | --- |
| Given | an Array nested 20,000 levels deep, and one that holds itself |
| When | the script sets a request's header to each |
| Then | the first sets the text it holds. The second raises `SystemStackError`, as CRuby's does |

## `NW-335` HTTPS trusts the OS's store as the first egress entry found it

| Attribute | Value |
| --- | --- |
| relates | `NW-266` |

| Step | Statement |
| --- | --- |
| Given | a Linux host whose `SSL_CERT_FILE` holds a server's CA, and a Sandbox given its first egress entry |
| When | the Host App takes the variable and its file away, then a script sends that server an HTTPS request |
| Then | the script reads the response. The process reads its store once, on the Host App's thread, so no run reads the environment beside another thread |
