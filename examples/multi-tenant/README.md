# Multi-tenant Demo

A self-contained script serves several tenants **concurrently from one
shared `Kobako::Sandbox`**. Each invocation names the tenant it acts for.
It shows why a request no longer needs a Sandbox of its own.

| Demo | Sandboxes |
|---|---|
| [serverless](../serverless/README.md) | One per request |
| multi-tenant | One, shared by every Thread |

## Binding Forms

A Sandbox holds no state from any run: every invocation owns its Handles,
captures, and usage. So Threads may invoke one shared Sandbox concurrently.
Each invocation still needs its own identity, and the two binding forms
split that:

```
setup   sandbox.bind("Audit", audit)     ->  static: one object, every Thread
        sandbox.bind("Tenant::Store")    ->  fillable: no object yet

per run sandbox.eval(source) { |ctx| ctx.bind("Tenant::Store", store) }
```

| Form | Object | Reached by |
|---|---|---|
| `bind(path, object)` | Fixed at setup | Every Thread |
| `bind(path)` | Filled per run through `ctx.bind` | That one invocation |

`bind(path)` with no object declares a **fillable** path. The guest sees the
constant while the host defers the object behind it. An invocation that never
fills it is refused as a `Kobako::ServiceError`, never served a stale one.

The guest source is the same for every tenant and names none of them. The
host picks the ledger a run reaches, once per invocation. So no run reaches
another tenant's data, and a new tenant needs no new guest code.

## Shared Objects

When Threads share a Sandbox, **every Thread reaches a statically bound
object at once, so it must be thread-safe itself**. kobako isolates
invocations from each other, not a host object from itself.

| Binding | Thread safety |
|---|---|
| `Audit`, static | Guards its own array with a `Mutex` |
| `Store`, per invocation | Needs nothing; no other Thread sees it |

Prefer `ctx.bind`, or an Extension `provider:`, for anything mutable. Keep
statically bound Services immutable or synchronised.

## Running

The script uses `bundler/inline`, so it resolves its own dependencies on
first run. No `Gemfile` is needed in the working directory.

```bash
ruby examples/multi-tenant/app.rb
```

From a clone of the kobako repository, prefix it with `bundle exec` to use
the local checkout instead of the released gem.

## Expected Output

The trace keeps each tenant's run apart, though all three share a Sandbox.

```
$ ruby examples/multi-tenant/app.rb
multi-tenant demo — one Sandbox, one identity per invocation

concurrent runs on the SHARED Sandbox (3 Threads, gvl: :release):
  acme     total 9650    own ledger only
           stdout "acme: 3 entries\n"
  globex   total 198     own ledger only
           stdout "globex: 2 entries\n"
  initech  total 53550   own ledger only
           stdout "initech: 4 entries\n"

unfilled invocation — nothing bound for this run:
  Tenant::Store.ledger : refused   # fails closed (Kobako::Unresolved)

statically bound Audit — one object, every Thread:
  recorded ["acme", "globex", "initech"]   # its own Mutex, not kobako's isolation
```

| Line | Shows |
|---|---|
| Each `total` | The `Ledger` Handle each run minted stayed inside that run |
| Each `stdout` | Each Execution keeps its own output, though three runs printed at once |
| `refused` | An unfilled invocation never falls back to the previous run's object |

## GVL Mode

The Sandbox uses `gvl: :release`, which drops Ruby's GVL for the guest span.
The three Threads then run their guest code in parallel. Only scheduling
changes: every line this demo prints is the same under the default `:hold`.

| Mode | Pays off on | Costs |
|---|---|---|
| `:release` | Compute-heavy guest work | A handoff at every guest→host dispatch |
| `:hold` | Dispatch-heavy guest work | A long run waits for its turn at the GVL |

The `headline/h3-parallel-*` rows of `rake bench:row[id]` measure both.
