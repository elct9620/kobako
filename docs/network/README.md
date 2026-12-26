# Network

The Network Context owns the named entries, their endpoints, and the sockets the guest holds. This document records the design that spans `kobako-runtime`, `kobako-wasmtime`, `kobako-io`, and the Ruby bridge. The whole map is in [`architecture.md`](../architecture.md).

| Document | Holds |
|---|---|
| this one | the outbound path, the socket file, virtual addresses, waiting, the answers without a Grant |
| [`spec/behavior/network.md`](../spec/behavior/network.md) | each promise, as a scenario |
| [`guides/security.md`](../guides/security.md) | what an endpoint lets the guest do |
| [`guides/customization.md`](../guides/customization.md) | the network seams a Host App replaces |

## Layers

A socket and a request enter apart, as WASI splits them, and meet at the socket layer. The L7 proxy dials its upstream through the socket layer, so one ruleset and one set of limits judge every connection.

```
                 L4                      L7
+- guest ---------------------------------------------+
|          +--------------+        +--------------+   |
|          | TCPSocket    |        | Net::HTTP    |   |
|          +------+-------+        +------+-------+   |
+-----------------+-----------------------+-----------+
                  | wasi:sockets          | wasi:http
                  v                       v
+- kobako-wasmtime -----------------------------------+
|          +--------------+        +--------------+   |
|          | WIT Encoder  |        | WIT Encoder  |   |
|          +------+-------+        +------+-------+   |
+-----------------+-----------------------+-----------+
                  | connect               | send
                  v                       v
+- kobako-runtime ------------------------------------+
|          +--------------+ dials  +--------------+   |
|          | Socket Layer |<-------| L7 Proxy     |   |
|          +------+-------+        +--------------+   |
+-----------------+-----------------------------------+
                  | dials
                  v
+- host ----------------------------------------------+
|          +--------------------------------------+   |
|          | Network Stack                        |   |
|          +--------------------------------------+   |
+-----------------------------------------------------+
```

The Wasm Driver keeps its entry checks and the steps only WASI has, such as `start-*` and `finish-*`. Every Linux answer the guest sees is decided in `kobako-runtime`, so another Wasm Driver answers alike.

### Linux Roles

Linux's shape holds down to the per-family socket. Below it, the network stack is replaceable, as a filesystem is below the VFS. gVisor splits it the same way: each namespace holds an `inet.Stack`, and its `hostinet` hands the rest to a host socket.

| Part | L4 | L7 |
|---|---|---|
| guest | an application trying each address | an application over a host HTTP client |
| kobako-wasmtime | the syscall entry and fdtable | the same |
| kobako-runtime | sockfs, `proto_ops`, LSM, cgroup `connect4`, the filter | an L7 proxy, as Envoy |
| host | the network beneath, as gVisor's `hostinet` | the same, through the socket layer |

The L7 proxy has no kernel counterpart. It is the userspace proxy an egress-controlled host runs, as Envoy is. Its upstream passes the socket layer again, as Cilium marks Envoy's upstream with the workload's identity.

A lookup has no kernel counterpart either. It asks the nameserver, as glibc's `getaddrinfo` asks the one `resolv.conf` names, and that nameserver asks the Resolver upstream, as glibc's NSS asks a service.

### Rule References

The filter, the nameserver, and the L7 proxy share one ruleset, so each judgment answers to the one reference its role names.

| Role | Decides | Reference |
|---|---|---|
| place and order | where a judgment runs, its turn, its errno | Linux |
| rule model | how endpoints join, how names bind addresses, which denial wins | Cilium's network policy |
| HTTP | how an authority, a method, and a path match | Envoy |

Cilium hooks its judgments into Linux and hands L7 to Envoy, the split kobako keeps. Allows join across entries, and a denial wins over every allow, as Cilium's deny does. Cilium's deny reaches no L7 rule, so an HTTP denial follows Envoy's RBAC, where DENY runs before ALLOW.

### Replaceable Parts

A Host App replaces a part only where the rules above it still hold, whatever the part does. The engine's `Config` takes a network stack and a resolver for each Sandbox, as gVisor takes one network stack. The Rust SDK's `Options` and the gem's `Sandbox.new(network:)` hand them on.

| Part | Its rules sit | Host App |
|---|---|---|
| security modules, entries | are the rules, and only refuse | hands its own |
| network stack | above it: it dials only an admitted address | hands its own |
| Resolver | above it: connect judges each answer again | hands its own |
| L7 proxy's sender | inside it: they hold only while it dials through the socket layer | keeps kobako's |

### Mock

For a test, kobako's own Mock stands as both the network stack and the Resolver. It answers names from a table and dials only its routes, so a script naming a real host reaches a server the test runs. It answers from data alone, so a request polling it never calls back into the Host App. A Ruby test writes it as data.

```
guest names api.example.com
  -> rules -> Mock table: 93.184.216.34 -> rules -> Mock route -> 127.0.0.1:port
```

### Mock Trust Roots

HTTPS through a Mock trusts the roots of the host it passes. A Mock given a trusted CA stands for a test's host, so the L7 proxy trusts that CA alone. Every other stack trusts the OS's store, as gVisor's socket provider reads its stack's type.

| Stack | HTTPS trusts |
|---|---|
| a Mock given a trusted CA | that CA alone |
| a Mock given none, `HostInet`, a Host App's own | the OS's store |

### Mock Pairs

A pair answers a dial without a server, as `socketpair` joins two sockets. Each end is a real loopback TCP socket, as CPython's `socketpair` makes one where the platform has none. So the reactor waits on the guest's end as on any host socket, and the Host App reads its own end as plain IO. Pairs come before routes. A pair is its own process's, as `fork::Pid` tells a forked child apart: a child's dial closes the pairs it inherited.

```
guest dials 93.184.216.34:80
  -> rules -> Mock pair (guest's end) <=== loopback ===> Host App's end
```

### Socket Path

A connect passes the socket layer in Linux's order. One connect reaches one destination, so the guest tries each address a lookup handed it, as CRuby's `TCPSocket.new` does.

```
+--------------+  named  +-------------+  state ok  +------------+
| Socket Hooks |-------->| proto_ops   |----------->| connect4   |
+--------------+         | connect     |            +-----+------+
                         +-------------+                  | real
                                                          v
+--------------+  passed +-------------+   port     +------------+
| Protocol     |<--------| Filter      |<-----------| proto      |
| Family       |         +-------------+            | connect    |
+--------------+                                    +------------+
```

The state check comes before translation, as `__inet_stream_connect` checks `sock->state` before `pre_connect`. A refusal at the filter gives the port back.

### HTTP Path

The L7 proxy judges a request on the guest thread, where Ruby policies, header rewrites, and credentials run. From `Outbound` on, it moves on that same thread, as the guest waits on or reads the response.

```
+---------------+  name  +-------------+  admits  +--------+
| Socket Hooks  |------->| HTTP Rules  |--------->| Edits  |
+---------------+        +-------------+          +---+----+
                                                      | request
                                                      v
+--------------+ as Invocation +-----------+  sends +----------+
| Socket Layer |<--------------| Connector |<-------| Outbound |
+--------------+               +-----------+        +----------+
```

The connector resolves the authority and tries each admitted address in turn, as hyper-util's `HttpConnector` does. Each dial passes the socket layer as the Invocation, so the ruleset and the connection limits judge it as they judge a guest socket. A Wasm Driver of one's own may replace the proxy, but not the socket layer beneath it.

#### Header Edits

Each header has one writer, and a reserved header has none. The request carries the authority the rules judged, so a server routing by `Host` reads what was admitted.

| Order | Edit | A TRACE |
|---|---|---|
| 1 | the entry's header rewrites | takes them |
| 2 | an `https` request's credentials, each handed what the rewrites left | takes none |
| 3 | the response loses any header carrying the whole value a credential set | set none |

Every other response header reaches the guest, where wasmtime strips its forbidden fields. The guest's `Net::HTTP` reads `transfer-encoding` to tell a sized body from a chunked one, as CRuby's does.

### Connection Ownership

A connection is reused only by whoever owns every byte on it. CRuby's session does so, since one process holds both the bytes and the secret.

| Connection | Bytes from | Reused |
|---|---|---|
| a guest's socket to a `tcp` endpoint | the guest | as the guest likes |
| the L7 proxy's upstream | the guest and the host | never |

On a reused upstream, what a guest hid in one body would meet the next request's secret, or answer in its place. Each request therefore declares `close`, as RFC 9112 asks, and a server honouring it runs nothing behind that request. A server ignoring it, or a proxy reusing its own backend connections, is that service's to secure.

## Outbound Path

Every outbound connection takes Linux's order: decide on what the guest named, translate, then filter what is really reached.

1. Decode the call at the Wasm Driver.
2. Ask the socket hooks about what the guest named, then stop at a refusal.
3. Check the socket's state, as `proto_ops->connect` does.
4. Translate a virtual address to its one real address, as cgroup `connect4` does.
5. Take a virtual port and count the connection, as the protocol's connect does.
6. Filter the real address against the ruleset, giving the port back at a refusal.
7. Connect that exact address through the network stack.

The hooks decide and never translate, as cgroup `connect4` runs after `security_socket_connect`. Step 7 never resolves again, which closes DNS rebinding.

### Hook Order

The socket hooks run in Kernel Assembly's order, and any refusal wins.

| Order | Judge | Sees |
|---|---|---|
| 1 | kobako's own security module, which binds the unspecified address at port 0 alone | what the guest named |
| 2 | the Host App's security modules | what the guest named |
| 3 | each entry's policies | what the guest named |
| 4 | each endpoint's `addresses`, at the filter | the real address |

A policy never sees a real address, so an address limit belongs to an endpoint's `addresses`.

## Socket File

A guest socket is one file with many views, as handles on one `struct file` share one `struct socket`.

```
tcp-socket ------+
input-stream ----+--> socket file --> proto ops --> host socket
output-stream ---+         |
pollable --------+         +--> wait queue <-- reactor
```

The file is made with the socket, as Linux's `socket()` installs one before any connect. It never waits, since WASI's sockets never block. The guest holds it through wasi-libc, which numbers sockets and files from one table, as Linux does. Its `TCPSocket` and `UDPSocket` are each an `IO` that `IO.select` waits on, and each keeps its shut sides.

| When | The socket file |
|---|---|
| a read or write would wait | answers EAGAIN, whatever its flag |
| the peer resets it with bytes unread | reads them first, then answers the reset, as `tcp_reset` leaves them |
| its last view drops with bytes queued | sends them, then its FIN, as `__tcp_close` does |
| its last view drops with bytes unread | resets the connection |
| the Invocation ends | aborts, as `tcp_abort` does: a waiter wakes with ECONNABORTED |

## Socket Options

A socket holds its options, as Linux's `struct sock` does, because the host socket exists only once a connect dials it. Each layer keeps the rules its own standard sets.

| Layer | Keeps |
|---|---|
| guest gem | CRuby's names and forms, and Linux's EINVAL bounds |
| Wasm Driver | WASI's rules: zero refused, a time clamped, a size read halved |
| `kobako-runtime` | the value, Linux's defaults and doubling, the host socket's copy |

A read answers the socket's own value, never the host's, so a host default such as its hop limit never reaches the guest. The options WASI defines are the only ones open; `TCP_NODELAY` and the rest answer `ENOPROTOOPT`.

## Virtual Addresses

The guest sees only virtual addresses, so the host's network never reaches it. Each virtual address stands for one real address, so translation is one to one, as cgroup `connect4` rewrites one destination.

| Call | Maps | Linux precedent |
|---|---|---|
| a lookup | each real address to a virtual one | — |
| a connect | virtual to real | cgroup `connect4` |
| `remote-address` | real to virtual | cgroup `getpeername4` |
| `local-address` | `198.19.255.254`, at a virtual port | `inet_sport` |
| a UDP receive | real to virtual | cgroup `recvmsg4` |
| a connect to an unmapped one | refused, `EACCES` | — |

The range is `198.18.0.0/15`, inside the reserved set, so no real destination lies in it. Each Invocation allocates from the bottom and never reuses an address. A name keeps its virtual addresses and the real addresses its first lookup found, as a fake-IP pool answers a known host. A later lookup meets the hooks and the endpoints again but queries nothing, so a resolver cannot rebind it. A lookup never hands out `198.19.255.254`, the guest's own end.

### Virtual Ports

A socket's own port is virtual too. The protocol takes it as it binds or connects. TCP's `inet_csk_get_port` and `inet_hash_connect` do so, and UDP's `udp_lib_get_port` and `inet_autobind`. Ports run from 32768, as `ip_local_port_range` starts. The host's ephemeral port stays with the network stack, since it would carry the host's connection state into the guest, as CVE-2022-1012 showed.

| Socket | Its own end |
|---|---|
| unbound | `0.0.0.0` port 0 |
| bound to port 0 | `0.0.0.0` at a virtual port |
| connected | `198.19.255.254` at its virtual port |

### Names and Literals

`wasi:sockets` looks a name up and connects in two calls, so a virtual address carries the name from one to the other. The nameserver answers the lookup and the socket layer the connect.

```
TCPSocket                 kobako-runtime            Resolver, Stack
    |  resolve name           |                           |
    |------------------------>|  resolve name             |
    |                         |-------------------------->|
    |                         |<--------------------------|
    |  virtual addresses      |  real addresses           |
    |<------------------------|                           |
    |  connect each in turn   |                           |
    |------------------------>|  dial its real one        |
    |                         |-------------------------->|
```

The connect is judged by the name, and dials only what that lookup admitted, so a second resolution never happens.

| The guest names | Virtual address | Judged by |
|---|---|---|
| a name, over `wasi:sockets` | one per real address | the name, then that real address |
| a literal IP | none | endpoints naming that address |
| an HTTP authority | none | the name, then each real address, at the proxy |

An HTTP request carries the name to the host itself, so no address ever reaches the guest.

## Waiting

One reactor thread per process waits on every host socket, as a softirq fills a socket's queue and wakes its waiters. On Unix it waits on the host pipes of the standard streams too, so it stands outside the network.

| Waits | On |
|---|---|
| TCP and UDP I/O | the reactor |
| HTTP | hyper's HTTP/1 client, a future the guest polls as it waits |
| a name lookup | the resolver's query, a future the guest polls, which dropping the lookup cancels |
| a guest's timeout | a clock the guest polls beside the socket |
| an HTTP request's timeout | the exchange's next deadline, read as the wait turns |

A lookup, a response, and a request body are each a file on one anonymous inode, as an eventfd is. A Wasm Driver therefore waits on files alone, and the profile decides when a clock beside them is due. The reactor's timers bound only the resolver's own retries and a closed socket's silent peer. A wait the run's deadline ends traps the run.

### Run's End

A run's end closes every socket it held, as a process's exit does, and waits for none. A socket that still holds bytes to send stays with the reactor, which sends them and then the FIN.

| The socket ends by | When |
|---|---|
| a FIN | its peer took every byte |
| a reset | the peer took nothing for 102.2 seconds, Linux's eight orphan retries |
| a reset | the process already sends on 64 past their runs |
| a reset | the guest left bytes unread, or the peer sent more |

A reset tells the peer its stream was cut, where a FIN would pass for its end. A forked child closes its copy of each socket, as one it kept would hold the reset back.

### Request Timeouts

An exchange keeps no timer: its timeout ends a wait by its deadline, which the exchange answers when asked. One the request leaves unset lasts 600 seconds, as wasmtime-wasi-http's does.

| Timeout | Runs from | Ends a wait for | Ends a wait to write the body |
|---|---|---|---|
| connect | the send | the response | yes |
| first byte | the connect finishing, TLS included | the response | yes |
| between bytes | the guest's first look finding nothing | the body's next part | no |

### Body Write Ends

A body streams through one bounded buffer, so a guest writing past it waits on a peer that may never read. Each way that wait ends has its own keeper, and a new wait on a request needs every row.

| The wait ends as | Kept by |
|---|---|
| the buffer has room | the wait standing on its queue before it moves the request |
| the flush is done | the connection's own flush, once the host took every byte, or its end |
| the request fails, is cancelled, or is let go | the body closing as the request drops it |
| the guest drops a request it never sent | the body closing with it |
| the connect's or the head's timeout passes | the exchange's deadline, read as the wait turns |
| the guest's own timeout passes | the clock it polls beside the stream |
| the run ends or is stopped | the run's fatal signal |

Once the head arrived, only the last two end a wait on a peer that stopped reading. A response that comes first ends none. The exchange drives the connection while that response waits to be read, and past its end until the request is sent.

### Host Events

Each event reaches its socket with the poll mask it reported, as a wakeup's key carries one. mio promises a further event only once a call answered `WouldBlock`, and Windows gives no more than that. A socket that stops short of it must hear the host again some other way. mio reports a closed side only as a best effort, so a hang-up can come sooner but never stands alone.

| A socket stops short | It hears the host again through |
|---|---|
| UDP, past its turn's datagrams | a repoll |
| TCP, its receive buffer full | its guest's next read |
| TCP, past the peer's end | its guest's next write, or sooner a hang-up where the host reports one |

The reactor watches a socket for room to write only while a writer found none, as Linux wakes writers once `SOCK_NOSPACE` marks the socket. Windows re-arms a watch after each read that would block. A socket watched for room it always has would so be reported on every turn, and wake its waiters for nothing.

| A socket waits for room | Until |
|---|---|
| TCP, connecting or with bytes queued | the connect settles and the queue drains |
| UDP, a send refused for room | its next event |
| the resolver's TCP stream, connecting or asking | it reads the reply |

### Request Progress

The reactor only wakes. A request moves on its guest's thread, as that guest polls or reads it.

| Event | Reaches |
|---|---|
| one Sandbox's slow handshake | its own thread, never another Sandbox's wait |
| a peer that keeps a connection readable | one look's 128 steps, as tokio's budget; the request then wakes its own wait |
| a request no guest polls | nothing: it stays where it stood |
| the reactor stopping, by a panic or a failed poll | every socket it watched, aborted, and every timer, woken |

The next socket after a stopped reactor starts another.

## Lock Order

The network takes no sleeping lock and holds none across a sleep through the `Parker`. The connection budget is an atomic count, so spending it holds nothing. This sets the netg, request, and sock lock groups' own order; [`locking/`](../locking/README.md) holds the edges between groups.

| Holding | Takes |
|---|---|
| the guest's open file | a socket's state, an exchange's task, a request's future |
| a request's future | an exchange's or lookup's state, a socket's state, the reactor's queues |
| a socket's state | the reactor's queues, the Mock, a bound port |

Only the guest waiting on a request polls or cancels its future, so no other thread waits on it. A future holds another only where an exchange polls its lookup, so an exchange's future always comes before its lookup's. A wake made under a lock reaches only a waiter or a request's wait queue, which take nothing further.

## Without a Grant

Every Guest Binary imports the network interfaces, so every Wasm Driver links them. Without an egress Grant, each answers at once and does no work first.

| Call | Answer |
|---|---|
| `create-tcp-socket`, `create-udp-socket` | `access-denied` |
| `resolve-addresses` | `permanent-resolver-failure` |
| `outgoing-handler.handle` | `HTTP-request-denied` |

These are the answers wasmtime-wasi gives with sockets disallowed. The guest gem raises what CRuby raises for each: `Errno::EACCES` for a socket and a request, and `Socket::ResolutionError` for `EAI_FAIL` for a lookup.

## Guest Errors

A refusal reaches the script as the `Errno` CRuby's would raise, and the script goes on.

| Case | Guest sees |
|---|---|
| a name no endpoint allows | `Socket::ResolutionError` |
| an address, a policy, or a bind refused | `Errno::EACCES` |
| a UDP read with no peer, waiting or not | `Errno::EACCES` |
| an IPv6 family or literal | `Errno::EAFNOSUPPORT` |
| a full connection cap, at a connection | `Errno::EAGAIN` |
| a full connection cap, at a lookup | `Socket::ResolutionError` for `EAI_AGAIN` |
| the open file limit, at a new socket | `Errno::EMFILE` |
| a receive or send flag WASI carries none of, such as `MSG_OOB` | `Errno::ENOTSUP` |

A wait past the deadline traps as the deadline's `Trap::Timeout`, not as an `Errno`. An endpoint the ruleset refuses is the Host App's argument error, raised before the guest runs.
