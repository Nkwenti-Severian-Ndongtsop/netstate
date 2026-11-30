# Architecture

NetState is a single Rust binary. It has no runtime dependencies, which makes it
easy to run on a laptop, in CI, or as a short-lived Kubernetes Job.

## Design goals

- **One binary.** No server, no database, no sidecar.
- **Safe reconciliation.** Manual changes are recorded, not silently
  overwritten.
- **Small footprint.** A static binary in a multi-arch `scratch` image.
- **Clear failure modes.** Typed errors and structured logs.
- **GitOps friendly.** The declared state lives in git, and the runtime can be
  a Sync-hook Job.

## Components

| Component | Responsibility |
| --- | --- |
| CLI | Parses commands and global flags. Entry point for every run. |
| Config loader | Reads `server.yaml` and `netstate.config.json`. Supports a single file or a merged directory. |
| Dependency validator | Checks field rules, duplicate names, and references across peers, groups, policies, posture checks, networks, DNS, and setup keys. Runs before any API call. |
| API client | Async client for the NetBird management API, with retries and typed errors. |
| Scan and diff engine | Fetches live state, classifies each resource, and stages manual changes. |
| Apply engine | Creates, updates, and deletes resources in dependency order, with bounded concurrency. |
| State store | Reads and writes the `state.json` ledger atomically. |
| Review engine | Lists pending changes and records `keep` or `discard` decisions. |
| Notifier | Sends best-effort Discord messages for new pending changes. |
| Logging | `RUST_LOG` levels with structured fields. |

## Data flow

```mermaid
flowchart TD
    CLI["CLI"] --> CFG["Config loader"]
    CFG --> VAL["Dependency validator"]
    VAL --> SCAN["Scan and diff"]
    SCAN <--> API["NetBird API client"]
    API <--> NB["NetBird management API"]
    SCAN <--> LEDGER[("state.json")]
    SCAN --> APPLY["Apply engine"]
    APPLY --> API
    APPLY --> LEDGER
    CLI --> REVIEW["Review engine"]
    REVIEW --> LEDGER
    SCAN --> NOTIFY["Notifier"]
    NOTIFY -.-> DISCORD["Discord"]
```

## The reconciliation loop

1. **Load and validate.** Parse the config and check the whole graph. No network
   calls happen until validation passes.
2. **Fetch live state.** Read groups, peers, policies, posture checks, networks,
   nameserver groups, DNS settings, and setup keys in parallel.
3. **Classify.** Compare declared and live state. Each resource becomes in sync,
   declared new, manual new, manual modified, or manual deleted.
4. **Stage.** Record new manual changes as `pending` in the ledger.
5. **Plan or apply.** `plan` prints the result. `apply` performs the writes that
   the decisions allow.
6. **Commit.** Write the ledger once the network writes succeed.

The scan is shared by `plan` and `apply`, so both commands classify resources in
exactly the same way.

## Ordering and concurrency

Posture checks and groups are reconciled first. Setup keys, DNS settings,
nameserver groups, and networks then resolve group references, and policies are
reconciled last because they reference groups and posture checks. Within each
resource type, NetState plans every resource first, runs the writes with a
bounded concurrency of eight, and then commits the ledger.

If a write fails, the batch is abandoned and the ledger is not updated. You
never get a ledger that claims a write succeeded when it did not.

## The ledger

`state.json` is the durable record of decisions and history. Each entry stores:

- `declared_hash`: the hash of the declared configuration.
- `applied_hash`: the hash of the configuration NetState last applied.
- `origin`: `declared` or `manual`.
- `decision`: `applied`, `pending`, `keep`, or `discard`.
- `history`: timestamped events.

Writes are atomic: NetState writes a temporary file and renames it, so a crash
cannot leave a truncated ledger.

## Safety properties

- Validation runs before any network call.
- A manual change is never overwritten while it is `pending`.
- Manual-new policies, networks, nameserver groups, and setup keys are never
  deleted automatically.
- Deleting a resource that is already gone is treated as success.
- Retries are limited and use backoff, including `Retry-After` for rate limits.
- Secrets are redacted from debug logs, and setup-key plaintext is never stored
  or logged.

## Deployment shape

The same binary supports several runtimes:

| Runtime | How it runs |
| --- | --- |
| Laptop or CI | `netstate apply` from a checkout. |
| Container | The `scratch` image with the static binary. |
| Kubernetes | A Helm chart that creates a Sync-hook Job, a ConfigMap, a Secret, and a PVC. |

The Kubernetes Job is idempotent, so it is safe to run on every ArgoCD sync.

## Main crates

| Crate | Use |
| --- | --- |
| `clap` | Command line parsing. |
| `serde`, `serde_yaml`, `serde_json` | Config and ledger serialization. |
| `reqwest`, `tokio` | Async HTTP client and runtime. |
| `rustls` | Pure-Rust TLS, which keeps the image static. |
| `sha2` | Stable spec hashes. |
| `thiserror` | Typed errors. |
| `tracing`, `tracing-subscriber` | Structured logging. |
| `chrono` | Timestamp formatting. |
| `figlet-rs`, `owo-colors` | The terminal banner. |

## Related pages

- [Concepts](concepts.md)
- [CLI reference](cli-reference.md)
- [Kubernetes and Helm](deployment/kubernetes.md)
- [Roadmap](roadmap.md)
