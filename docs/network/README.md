# Network

This document is for whoever changes how a guest reaches the network. It holds the decisions the code cannot show, and what breaks without them.

What each call answers is in the [specification](../spec/behavior/network.md). What a Host App sets is in the [network guide](../guides/network.md).

## The Problem

A script is untrusted, yet it needs the network. Three things must hold however it behaves:

1. It reaches only what the Host App's entries allow.
2. It learns nothing about the host's network, and never sees a secret sent for it.
3. It never makes another Sandbox wait on its slow server.

## The Whole Path

A guest reaches out in two ways, a socket or an HTTP request. Both end at one socket layer, so one set of rules and limits judges every connection.

```
guest             TCPSocket, UDPSocket        Net::HTTP
                          |                       |
Wasm Driver          wasi:sockets             wasi:http
                          |                       |
                          v                       v
kobako-runtime       socket layer <--dials--- L7 proxy
                          |
                          v
host                 network stack
```

The Wasm Driver, `kobako-wasmtime` by default, only translates WASI. Every answer the guest sees is decided in `kobako-runtime`, so another Wasm Driver would answer alike.

HTTP has its own path because the host must read the request, to judge its method and path and to add a credential. On a socket, the host sees only bytes.

## One Connection

Say a script opens `api.example.com`. The order of these steps is the design:

1. The script looks the name up. The entries judge the name before any query leaves.
2. The host resolves it, and hands the script a virtual address in place of each real one.
3. The script connects to a virtual address. The policies judge it by the name it stands for.
4. The socket layer translates it to its real address.
5. The filter judges that real address.
6. The network stack dials exactly that address.

Both judgments are needed. A name alone could lead to a private address, and an address alone does not say what the script asked for.

An HTTP request takes the same order inside the host. The guest names a host and sees no address at all.

## Address Rules

Breaking one of these lets a script past its entries, or shows it the host.

1. A connect never resolves again. It dials what the lookup answered. A second query could answer another address after the judgment, which is DNS rebinding.
2. The guest sees only virtual addresses and ports. They come from `198.18.0.0/15`, where no real destination lies. A real address would map the host's network. A real port carries the host's connection state, as CVE-2022-1012 showed.
3. Every dial passes the socket layer. The L7 proxy's own dials do too. One that went around it would skip the filter and the connection limits.
4. A part the Host App replaces sits beneath the rules. It may hand its own network stack and resolver, since each answer is judged again. It may not replace the L7 proxy's sender, whose rules hold only while it dials through the socket layer.

## Secret Rules

Breaking one of these leaks a credential, or sends the wrong one.

1. An upstream HTTP connection serves one request. The guest writes the bytes and the host adds the secret. On a reused connection, bytes hidden in one body could meet the next request's secret.
2. A credential goes only where its own endpoint leads. The endpoint that allows the request must also allow the address it dials. Rules never join from parts of two endpoints.
3. Nothing sends a secret back. A TRACE carries no credential, because its server echoes what it reads. A response header holding a credential's value is removed.
4. Each header has one writer. With two, nothing says which value the server should read, so the request is refused.

## Waiting Rules

One reactor thread serves every socket in the process, so whatever holds it holds every Sandbox.

1. The reactor does no request's work. It moves socket bytes that are ready, and wakes the waiter. An HTTP request moves on its own guest's thread, so a slow TLS handshake delays that guest alone.
2. Every wait has an end that needs no peer. A server may never answer or never read. Each wait therefore also ends by a timeout, by the request being dropped, or by the run's end. A new wait owes the same.
3. A socket that stops reading early must be heard again. The host reports a change once. A socket that leaves bytes behind needs a repoll or its guest's next call, or it sleeps for good.
4. A run's end waits for no peer. It closes every socket. The reactor sends what is left, within [bounds the process shares](../resources/README.md#memory-rules).

## Lock Order

The network takes no sleeping lock, and holds none while it sleeps. Within it, take locks from top to bottom. [`locking/`](../locking/README.md) holds the order between groups.

| Holding | May take |
|---|---|
| the guest's open file | a socket's state, an exchange's task, a request's future |
| a request's future | an exchange's or lookup's state, a socket's state, the reactor's queues |
| a socket's state | the reactor's queues, the Mock, a bound port |

An exchange's future comes before its lookup's, since only an exchange polls a lookup. A wake made under a lock reaches a wait queue, which takes nothing further.

## References

When the rules above leave a question open, answer it as the reference for that part does.

| Question | Follow |
|---|---|
| a socket's behavior, the order of judgments, an `Errno` | Linux |
| how endpoints join, and that a denial wins | Cilium's network policy |
| how a host, a method, and a path match | Envoy |
| what may be replaced beneath the socket layer | gVisor's `inet.Stack` |
| a name lookup | glibc's `getaddrinfo` |
| what the script's Ruby raises | CRuby |

Cilium's deny reaches no HTTP rule, so an HTTP denial follows Envoy, where DENY runs before ALLOW.

## Code Map

Each file's own comment says how it works. Paths under `net/` are in `crates/kobako-runtime/src/`.

| To change | Start at |
|---|---|
| what an entry allows | `egress/ruleset.rs`, beside `net/` |
| the order of judgments | `net/socket.rs`, `security/hooks.rs` |
| virtual addresses and ports | `net/nameserver.rs`, `net/namespace.rs` |
| TCP or UDP | `net/tcp.rs`, `net/udp.rs` |
| an HTTP request, its timeouts and body | `net/l7_proxy.rs`, `net/http.rs`, `net/transport.rs` |
| the reactor | `reactor.rs`, beside `net/` |
| the test network | `net/mock.rs` |
| the WASI translation | `crates/kobako-wasmtime/src/preview2/`: `sockets.rs`, `http.rs` |
| the script's Ruby classes | `wasm/kobako-io/src/`: `socket/`, `http.rs` |
