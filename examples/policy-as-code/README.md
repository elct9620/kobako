# Policy as Code

A self-contained script where one [Cedar](https://www.cedarpolicy.com/)
policy set decides what an AI agent's script may read, write, and send.
The agent acts for one user at a time, and the same script meets a
different answer for each agent and user.

```
┌──────────┐  delegates  ┌───────────┐  reads, writes  ┌────────────┐
│ User (a) │────────────▶│ Agent (b) │────────────────▶│ File (c)   │
└──────────┘             └───────────┘                 └────────────┘
                               │
                               │ requests
                               ▼
                         ┌───────────┐
                         │ Host (d)  │
                         └───────────┘
```

- (a) Who the agent acts for in one run; its files live beneath its `home`.
- (b) The principal of every decision; its `scopes` are the most it may do.
- (c) A guest path, beneath each folder above it.
- (d) The API the guest sends HTTP requests to.

## Two Hooks, One Gate

kobako asks the host at two places the guest reaches out. A mount's block
judges each open and each change by path. An egress entry's `request?`
judges each HTTP request. Both hand the question to a Gate, which asks
Cedar.

```
Guest          Mount / Egress        Gate              Cedar
  │  File.read       │                 │                 │
  │─────────────────▶│  path, access   │                 │
  │                  │────────────────▶│  Request        │
  │                  │                 │────────────────▶│
  │                  │                 │◀────────────────│
  │                  │◀────────────────│  Decision       │
  │◀─────────────────│  true / false   │                 │
  │  data or EACCES  │                 │                 │
```

| kobako asks | Cedar action | Cedar resource | Cedar context |
|---|---|---|---|
| mount block, `:read` | `Action::"read"` | `File::"<path>"` | `user` |
| mount block, `:read_write` | `Action::"write"` | `File::"<path>"` | `user` |
| egress `request?` | `Action::"http"` | `Host::"<host>"` | `user`, `method`, `path` |

A refusal from either hook reaches the guest as `Errno::EACCES`, and a
refused request is never sent.

## Policies

The policies live in [`policies/`](policies/), next to the schema they are
validated against before any run. A policy that names an unknown type or
attribute stops the script at startup, not in the middle of a run.

| Policy | Says |
|---|---|
| `agent-works-in-users-home` | an agent reads and writes only beneath its user's `home` |
| `agent-publishes-notes` | an agent may `POST` to `/v1/notes*` and nothing else |
| `agent-scope-ceiling` | an agent never does an action outside its own `scopes` |

An agent thus reaches what its user may reach, cut down to its own
scopes. The delegation is a fact of one run, so the user sits in the
context, and one agent serves any user.

## Per-Run Identity

The Sandbox's own mount and entry refuse everything. Each run replaces
them with ones bound to its delegation, through `ctx.mount` and
`ctx.egress`:

```ruby
sandbox.mount("/workspace", workspace) { false }
sandbox.egress(:api) { |egress| egress.policy(:request) { false } }

sandbox.eval(GUEST) do |ctx|
  ctx.mount("/workspace", overlay, access: :read_write, &gate.mount_for(delegation))
  ctx.egress(:api, gate.egress_for(delegation))
end
```

The egress entry is a plain object answering `endpoints` and `request?`.
Its endpoint says what the guest may reach at all; Cedar then judges each
request sent there.

Each run's writes land in a Tmpfs of its own, laid over the workspace by an
Overlay, so the files beside the script are never changed.

## Running

The script uses `bundler/inline`, so it resolves its own dependencies on
first run; no `Gemfile` is required in the working directory. Both gems
ship precompiled for common platforms.

```bash
ruby examples/policy-as-code/app.rb
```

From a clone of the kobako repository, prefix with `bundle exec` so the
local checkout is used instead of the released gem.

The API is a `Kobako::Network::Mock`: a pair answers each request that
leaves, so the run needs no network.

## Expected Output

Three runs send the same script: the reader agent for Alice, then the
publisher agent for Alice and for Bob.

```
$ ruby examples/policy-as-code/app.rb
policy as code demo — one Cedar policy set judges an agent's files and requests

reader acting for alice:
  read  alice/notes.md    : Alice: ship the sandbox guide on Friday.
  read  bob/notes.md      : Errno::EACCES
  write alice/summary.md  : Errno::EACCES
  POST  /v1/notes         : Errno::EACCES
  GET   /v1/users         : Errno::EACCES

publisher acting for alice:
  read  alice/notes.md    : Alice: ship the sandbox guide on Friday.
  read  bob/notes.md      : Errno::EACCES
  write alice/summary.md  : 11
  POST  /v1/notes         : 201
  GET   /v1/users         : Errno::EACCES

publisher acting for bob:
  read  alice/notes.md    : Errno::EACCES
  read  bob/notes.md      : Bob: salary review notes, keep private.
  write alice/summary.md  : Errno::EACCES
  POST  /v1/notes         : 201
  GET   /v1/users         : Errno::EACCES

audit — each decision and the policies behind it:
  reader@alice     read  /workspace/alice/notes.md       allow agent-works-in-users-home
  reader@alice     read  /workspace/bob/notes.md         deny  no permit applies
  reader@alice     write /workspace/alice/summary.md     deny  agent-scope-ceiling
  reader@alice     http  POST api.example.com/v1/notes   deny  agent-scope-ceiling
  reader@alice     http  GET api.example.com/v1/users    deny  agent-scope-ceiling
  publisher@alice  read  /workspace/alice/notes.md       allow agent-works-in-users-home
  publisher@alice  read  /workspace/bob/notes.md         deny  no permit applies
  publisher@alice  write /workspace/alice/summary.md     allow agent-works-in-users-home
  publisher@alice  http  POST api.example.com/v1/notes   allow agent-publishes-notes
  publisher@alice  http  GET api.example.com/v1/users    deny  no permit applies
  publisher@bob    read  /workspace/alice/notes.md       deny  no permit applies
  publisher@bob    read  /workspace/bob/notes.md         allow agent-works-in-users-home
  publisher@bob    write /workspace/alice/summary.md     deny  no permit applies
  publisher@bob    http  POST api.example.com/v1/notes   allow agent-publishes-notes
  publisher@bob    http  GET api.example.com/v1/users    deny  no permit applies

requests the API received:
  POST /v1/notes HTTP/1.1
  POST /v1/notes HTTP/1.1

summary.md on the host: never written
```

The audit names the policy behind each answer, and a deny no policy names
is Cedar's default. The API saw only the two requests Cedar allowed.

## Safety Properties

Cedar refines what kobako already grants; it never widens it.

| Bound | Set by | Cedar can |
|---|---|---|
| which paths exist for the guest | the mount | refuse an open or a change beneath it |
| which hosts and ports the guest reaches | the egress endpoint | refuse a request sent there |
| what each run may do | the policies | decide, within both bounds above |

The mount block judges opens and changes, not `stat` or a listing. A
refused file keeps its content private, while the guest can still learn
that it exists.
