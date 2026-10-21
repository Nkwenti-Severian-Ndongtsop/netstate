# NetState — Architecture

**Language: Rust** — single static binary, no runtime dependencies, cheap
containerization, and a natural fit for a CLI that will later run
unattended in CI and in Kubernetes.

## Component overview

- **CLI (`clap`)** — entry point. Commands: `validate`, `plan`, `apply`,
  `review`, `history`.
- **Config Loader** — reads the *server config* (YAML: Group/Peer/Policy
  files, single file or directory) and the *tool config* (JSON: manual-change
  mode, resource scope, NetBird API endpoint). Parsing via `serde` +
  `serde_yaml` / `serde_json`.
- **Dependency Graph Resolver** — builds a graph from cross-references
  (Policy → Group, Peer → Group) using `petgraph`, validates every reference
  resolves, and produces a topological apply order: **Group → Peer →
  Policy**. Fails fast on unresolved references, before any API call.
- **NetBird API Client** — thin async wrapper (`reqwest` + `tokio`) around
  NetBird's management API. Responsible for fetching live state and pushing
  create/update/delete calls.
- **Diff Engine** — compares three views per resource: `declaredSpec` (from
  YAML), `liveSpec` (from the API), and the last-known `lastAppliedHash`
  (from the state ledger). Classifies each resource as `in-sync`,
  `manual-new`, `manual-modified`, or `manual-deleted`, with a field-level
  diff for modifications.
- **State Store** — reads/writes `state.json`, the append-only ledger
  described in the design conversation. Only ever written by the tool
  itself, never hand-edited.
- **Reconciler / Apply Engine** — given the graph order and the diff
  results, applies `in-sync`/declared changes automatically, and for
  `pending`-decision resources, either applies the resolved `keep`/`discard`
  outcome or leaves them untouched pending review, depending on
  `manualChanges.mode`.

## Data flow

```mermaid
flowchart TD
    subgraph Git["Git repo"]
        YAML["Server config (YAML)\nGroup / Peer / Policy"]
        JSONcfg["Tool config (JSON)\nmode, scope, endpoint"]
        StateFile["state.json\n(ledger, tool-owned)"]
    end

    CLI["CLI (clap)\nvalidate / plan / apply / review / history"]

    CLI --> Loader["Config Loader\n(serde_yaml / serde_json)"]
    Loader --> YAML
    Loader --> JSONcfg
    Loader --> Graph["Dependency Graph Resolver\n(petgraph)\nGroup -> Peer -> Policy"]

    Graph --> Diff["Diff Engine"]
    API["NetBird API Client\n(reqwest + tokio)"]
    Diff <--> API
    API <--> NB["NetBird Management API"]

    Diff --> StateFile
    StateFile --> Diff

    Diff --> Reconciler["Reconciler / Apply Engine"]
    Reconciler --> API
    Reconciler --> StateFile

    CLI --> Review["review command"]
    Review --> StateFile

    CLI --> History["history command"]
    History --> StateFile
```

## Command surface (initial)

| Command | Purpose |
|---|---|
| `netstate validate <path>` | Parse config, resolve dependency graph, fail on bad/missing references. No API calls. |
| `netstate plan <path>` | Fetch live state, run the diff engine, print what would change — including any newly-detected manual changes — without applying anything. |
| `netstate apply <path>` | Run `plan`, then apply in-sync/declared changes in dependency order. Resources with `decision: pending` are skipped (in `review` mode) or reverted to declared state (in `reject` mode). |
| `netstate review` | Interactively (or via flags) resolve `pending` entries in the state ledger to `keep`/`discard`. |
| `netstate history [--resource ...]` | Query the ledger's append-only history — e.g. list everything currently live with `origin: manual`. |

## Deployment shape

- **v1**: CLI binary, run in any CI pipeline (GitHub Actions, GitLab CI,
  etc.) against a git-checked-out config repo.
- **Later**: same binary packaged into a minimal container image, deployed
  via a **Helm chart** as a scheduled Job/CronJob in Kubernetes, mounting
  the config repo (or syncing from git via an init container) and pushing
  ledger changes back via a git-write step, keeping the same
  git-is-source-of-truth model in a cloud-native runtime.

## Crate choices (initial)

- `clap` — CLI argument parsing
- `serde`, `serde_yaml`, `serde_json` — config and state (de)serialization
- `reqwest`, `tokio` — async HTTP client for the NetBird API
- `petgraph` — dependency graph construction and topological sort
- `sha2` — hashing applied specs for `lastAppliedHash`
- `tracing` — structured logging for CI-friendly output
