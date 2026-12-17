# Workload Identity

A self-contained script where each run proves who it is to a secrets store
with a token its platform signs. A GitHub Actions job reaches AWS the same
way, and so does a Cloudflare Worker. The guest never holds a credential.

| Workload identity federation | GitHub Actions | Cloudflare Workers | This example |
|---|---|---|---|
| Issuer, the platform | GitHub | Cloudflare | The Host App |
| Workload | A job | A Worker | One run |
| Subject | `repo:org/app:ref:...` | `worker:<id>` | `sandbox:tenant:<tenant>:run:<id>` |
| Relying party | AWS STS | AWS STS | OpenBao's JWT auth |

The relying party trusts the issuer's published keys, never a shared
secret. It decides which role an identity may take and what that role
reaches.

## Flow

```
Host App (issuer) ── discovery + JWKS ──► OpenBao (relying party)
  │ (a) bind("Identity")     guest: Identity.assume("reader")
  │ (b) ctx.bind, ctx.egress this run's Session and credential
  ▼
egress credential (c) ── login(role, signed token) ──► OpenBao
  │ X-Vault-Token, cached until it expires
  ▼
guest's HTTPS GET (d) ───────────────────────────────► /v1/secret/data/...
```

a. A fillable Service the guest calls to name the role it assumes.
b. Each run's own identity: the tenant the Host App runs it for, and a run id.
c. Signs a five-minute token for that identity and logs in under the role the guest named.
d. The only request the endpoint's rules let through.

The Host App only says who a run is. OpenBao decides whether that identity
may take a role and what the role reads, as an AWS role's trust policy
decides for a GitHub job.

| OpenBao role | Who may take it | What it reads |
|---|---|---|
| `reader` | any `sub` matching `sandbox:tenant:*` | `secret/tenants/<the token's tenant>` |

OpenBao keeps an entity for each identity it registers, so the role
registers a tenant, not a run. The run id stays in the `sub`, which every
token still has to match.

## Running

The script needs Docker: it starts OpenBao in a dev-mode container and stops
it on exit. It uses `bundler/inline`, so no `Gemfile` is needed.

```bash
ruby examples/workload-identity/app.rb
```

From a clone of the kobako repository, prefix it with `bundle exec` to use
the local checkout instead of the released gem.

| File | Holds |
|---|---|
| `app.rb` | kobako's part: the Identity, the credential, and the runs |
| `platform.rb` | What a real platform provides: the issuer, OpenBao, and the network |

Everything stays on the machine. `platform.rb` makes a CA, serves the
issuer over TLS, and runs OpenBao with a certificate that CA issued. A
Network Mock routes `vault.example.com` to the container and trusts that CA.

## Expected Output

Both runs execute the same agent code, which holds no token and names no
tenant of its own:

```ruby
Identity.assume("reader")
Net::HTTP.get_response(URI("https://vault.example.com/v1/secret/data/tenants/acme")).code
```

```
$ ruby examples/workload-identity/app.rb
acme reads tenants/acme -> 200
globex reads tenants/acme -> 403
```

Only the identity the host gave each run differs, and OpenBao answers by it.

## Scope the Requests

**Hiding a token does not limit what the token can do.** Whoever holds it
may ask OpenBao for the token itself: `auth/token/lookup-self` answers it in
the response body. The endpoint therefore allows `GET /v1/secret/data/**`
alone, so the credential is never asked for any other request.

| Request | Rules | Credential |
|---|---|---|
| `GET /v1/secret/data/tenants/acme` | Allowed | Sets the token |
| `GET /v1/auth/token/lookup-self` | Refused | Never asked |

## Other Relying Parties

The issuer serves standard OpenID Connect discovery, so any relying party
that federates workload identity can trust it. AWS takes it as an IAM OIDC
identity provider once the issuer's URL is reachable over public HTTPS. A
role's trust policy then conditions `AssumeRoleWithWebIdentity` on the
token's `sub` and `aud`. A credential for AWS would exchange the same
signed token there and sign each request with SigV4 instead of setting a
header token.
