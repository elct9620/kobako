# Security Model

kobako keeps a script inside the sandbox. What you hand into it decides what the
script can reach.

| kobako keeps | You decide |
|---|---|
| the script away from your files, environment, and network | what to `bind`, `mount`, and give as `egress` |
| each run apart from the others | who shares a sandbox |
| time, memory, and output within limits | how large the limits are |
| internal methods, such as `eval` and `send`, out of reach | what your services do with their arguments |

## Separate Your Users

Everything bound on a sandbox is open to every script it runs. So build one for
each user, session, or tenant, holding only what that one may touch:

```ruby
def sandbox_for(session)
  Kobako::Sandbox.new.tap do |sandbox|
    sandbox.bind("KV::Store", ScopedStore.new(session.id)) # only this session's keys
  end
end
```

One sandbox may [serve many users](../../examples/multi-tenant/) when the run's own block adds what differs, as
in [Services](services.md#per-invocation-bindings).

## Bind Small Objects

A script can call every public method the object's class defines. Bind an object
written for the script, never your model or configuration:

```ruby
class ThemeReader
  def color = AppConfig.current.theme.color
end
sandbox.bind("Cfg::Settings", ThemeReader.new) # only #color
```

An object of a library may offer more than you expect: a `Pathname` brings
`rmtree`. Methods inherited from another class stay out.

## Narrow the Methods

A private `respond_to_guest?` narrows an object further. Answer `false` to every
name, and the script can carry the object to another service but never read it.
That suits a credential:

```ruby
class ApiCredential
  def headers = { authorization: "Bearer #{token}" } # your services call this

  private

  def token = Vault.fetch(:api_key)
  def respond_to_guest?(_name) = false
end
sandbox.bind("Secret::Issue", -> { ApiCredential.new })
```

An object that answers through `method_missing` opens nothing by default. Name
the methods a script may call:

```ruby
def respond_to_missing?(name, include_private = false) = @store.respond_to?(name) || super

private

def respond_to_guest?(name) = %i[get put].include?(name)
```

## Check Every Argument

A script may pass the wrong type, a negative count, or a huge value. Refuse it at
the start of the method, as the sandbox cannot see your mistake:

```ruby
sandbox.bind("Text::Repeat", ->(text, count) {
  raise ArgumentError, "count must be 1..100" unless count.is_a?(Integer) && (1..100).cover?(count)
  text.to_str * count
})
```

## Return Plain Data

Any object you return that is no plain value becomes a handle, and the script can
call its methods. Return the data instead:

```ruby
sandbox.bind("Search::Docs", ->(query) { index.query(query).map(&:title) })
```

An error your service raises reaches the script with its class and message. Rescue
the ones that name a host, a path, or a secret, and raise a plain one.

## Bound the Work

A run may call your services as often as its `timeout` allows, and each object
you return stays in memory until the run ends. For hostile scripts, count the
calls of each run:

```ruby
sandbox.bind("Cur::Next")

def budgeted(cursor, limit: 1_000)
  calls = 0
  -> { (calls += 1) > limit ? raise("budget exhausted") : cursor.advance }
end
sandbox.eval(script) { |ctx| ctx.bind("Cur::Next", budgeted(cursor)) }
```

## Keep the Limits

Passing `nil` removes a limit, and a script can then cost you:

| `nil` | Cost |
|---|---|
| `timeout` | a thread, and a socket, held for good |
| `memory_limit` | 4 GiB of memory |
| `stdout_limit`, `stderr_limit` | memory without end, and a return long after the `timeout` |
| `open_file_limit`, `open_connection_limit` | your process's descriptors |
| `connection_limit` | requests without end |
| `size:` or `nr_inodes:` of a `Tmpfs` | memory without end |

Never remove the output limits for untrusted code.

## Network

Give a script the network through [`egress`](network.md) rather than a service of
your own, since kobako then checks each address it connects to. What you name
still decides what a script can send out:

| Endpoint | The script can |
|---|---|
| an exact name | reach that server alone |
| `*.example.com` | also send data to that domain's name server, hidden in the names it looks up |
| `*` | send data to anyone, the same way |
| any on port 53 or 853 | send data to anyone, through that name server |

If you do write a service that connects, check the address and connect to that
same one. Looking the name up again may answer another:

```ruby
sandbox.bind("Net::Get", ->(url) {
  uri = URI(url)
  address = Resolv.getaddress(uri.host)
  raise "host not allowed" unless ALLOWED[uri.host] == uri.port && public_ip?(address)
  Net::HTTP.start(uri.host, uri.port, ipaddr: address, use_ssl: true) { |http| http.get(uri.request_uri).body }
})
```

### Leaks

Two secrets can leave through a server you allowed:

| What leaks | Do |
|---|---|
| a credential, when the server sends it back in its answer | give none to a debug, echo, or proxy endpoint |
| how long your service took, to about 10 ms in one run | let no service take longer because of a secret |

`egress.credential` never shows the secret to the script otherwise. More runs
measure finer times, so lower `connection_limit` and the runs you allow where a
service must take longer.

## Load Trusted Bytecode

mruby does not check the instructions `preload(binary:)` loads. A bad blob cannot
leave the sandbox, but it can break the script's own memory.

| Blob | Load it |
|---|---|
| written by the `mrbc` of the guest's own mruby release | yes |
| anything else, such as an upload | no; preload the source |

## Known Vulnerabilities

An mruby vulnerability stays inside the sandbox too. This one reaches the bundled
guest:

| Vulnerability | Effect | Fixed by |
|---|---|---|
| CVE-2026-79590 | a script gets a `SyntaxError`, and the run goes on | mruby 4.1 |

## Rust SDK

The Rust SDK keeps the same boundary. A `Receiver` exposes no method by
reflection, so its surface is exactly what its `call` answers.

| Ruby | Rust |
|---|---|
| a purpose-built object | a `Receiver` matching only the methods it serves |
| a private `respond_to_guest?` | `Receiver::responds_to_guest` |
| a service raising a clean error | `Err(Fault::new(kind, message))` |
| `profile:` | `Options::profile` |
| a block on `mount` | `mount_with_policy` |

A `Fault` message reaches the guest as written, so keep secrets out of it. The
Ruby gem drops an object's address from a service's message; the SDK drops
nothing.
