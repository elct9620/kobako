# Intent

kobako gives a Ruby application an in-process sandbox, quick to start, for
running mruby code it does not trust, above all agent-generated code. It is to
Ruby what a V8 isolate is to JavaScript: embeddable, self-hosted, and isolated
from the process around it.

```
Host App --eval / run / open--> Sandbox --> Guest Binary (a)
    ^                                             |
    +------------ Service calls <-----------------+
```

- (a) mruby compiled to Wasm, or a program the Host App compiled itself.

## Users

Each user runs code they did not write, inside a process they already run. The
agent framework author comes first; kobako also covers the other three.

| User | Role | Goal |
|------|------|------|
| LLM agent framework author | First | Run model-generated code and read back structured results |
| Host App developer (Rails, Rack, Sidekiq, CLI) | Also covered | Run third-party Ruby logic without risking the process or its data |
| Teaching or CI operator | Also covered | Evaluate submitted scripts without provisioning containers |
| No-code tool builder | Also covered | Evaluate formula fields and filter rules safely |

## Impacts

Each impact is a change a Host App can observe, and none lets guest code reach
host memory, I/O, or credentials. The scenarios under
[`spec/behavior/`](spec/behavior/) state each one in full.

| Impact | What the Host App gains |
|--------|-------------------------|
| One-shot execution | `#eval` answers a result or a categorized error |
| Preload and dispatch | preload source or bytecode once, dispatch many `#run` calls |
| Process execution | `#open` runs guest code as a process, its standard streams piped to the Host App |
| Command execution | `#open` runs a compiled WASI program under the same Services and Grants |
| Service injection | Services and Grants are guest code's only reach outside the Sandbox |
| File access | `#mount` hands guest `File` and `Dir` a Filesystem the Host App chose |
| Network access | `#egress` hands guest sockets and `Net::HTTP` only the endpoints the Host App named |
| Block yield | a Service method yields to a guest block, still isolated |
| Error attribution | each failure is a Trap, a Sandbox failure, or a Service failure |
| Output capture | standard output and standard error, each captured apart from the Transport |
| Extension installation | `#install` gives guest code a native-style constant |
| Host-parallel execution | `gvl: :release` runs Sandboxes in parallel, changing scheduling only |
| Run observation | a sampled run's spans and the guest's marks, on its Execution and to subscribers |

## Non-Goals

kobako stays a sandbox library. What surrounds running one belongs to the Host
App or to other projects.

| Left out | Kept in scope instead |
|----------|-----------------------|
| LLM integration, agent frameworks, prompt engineering | — |
| A general-purpose wasmtime Ruby gem | a WASI program run as a process |
| mruby upstream development or distribution | — |
| Billing, SLAs, deployment and operations tooling | — |
| Totals across Invocations, equal shares between tenants, priorities, and aggregate metrics | no Invocation starved by what another occupies |
| Rate limits, priorities, or a deadline for an Invocation waiting to start | a limit on guest threads the Host App may set, each Invocation past it waiting its turn |
| Adaptive scheduling | the per-Sandbox `gvl:` mode |
| Pausing and resuming an Invocation | the boot state baked into the artifact at build time |
