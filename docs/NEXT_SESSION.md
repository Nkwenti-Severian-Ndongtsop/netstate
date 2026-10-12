# NetState — Next Session Handoff

> **Purpose:** This file is a self-contained prompt for the model that continues
> this work. It captures the current state, what was decided, and exactly what
> to build next. Read this first, then `docs/argocd-deployment-design.md` for
> the full deployment design.

---

## 1. What NetState is

`netstate` is a **Rust CLI** that does declarative, GitOps-style reconciliation
of a **NetBird** organization. It keeps NetBird's Groups, Peer group-membership,
and Access Policies in sync with YAML checked into a repo, and treats manual
dashboard changes as **reviewable events** (a `pending` decision in a state
ledger) instead of silently overwriting them.

Commands: `validate`, `plan`, `apply`, `review`, `history`, `ping`.

---

## 2. Current state (what is DONE and committed)

**HEAD = `95a1d67`** — "Add NetBird parity, API error hardening, ping command,
debug logging, and local CI check" (pushed to `origin/main`). 158 tests pass,
clippy + fmt clean.

Committed in that batch:
- **API error hardening** — maps real NetBird errors (401/403/404/409/422/429)
  to typed `ApiError` variants carrying the API's `message`; delete-of-missing
  is idempotent.
- **NetBird parity** — name validation relaxed to "non-empty only" (matches the
  real API); fail-fast on ambiguous duplicate peer names.
- **Wording** — "outside git" → "outside the config file".
- **Debug/trace instrumentation** — `RUST_LOG` (error/warn/info/debug/trace);
  trace logs API request/response bodies, debug logs diff classification.
- **`netstate ping`** command.
- **CLI integration tests** (`tests/cli_integration.rs`, 8 tests).
- **`scripts/ci-check.sh`** — mirrors the GitHub Actions pipeline locally.

---

## 3. Current working tree (UNCOMMITTED — do not lose)

These are staged/new but **not committed**:

- `Cargo.toml` / `Cargo.lock` — switched `reqwest` to **rustls**
  (`default-features = false, features = ["json","rustls-tls","http2","charset"]`)
  and added an optimized `[profile.release]` (`lto`, `codegen-units=1`,
  `strip`, `panic="abort"`).
- `Dockerfile` — multi-stage, **scratch** runtime, static musl binary,
  BuildKit cache mounts, `--locked`. Image is **7.9MB**; binary is static,
  stripped, 5.1MB. Verified: `--help` and real-API `ping` work in-container.
- `.dockerignore`
- `charts/` — **OBSOLETE CronJob Helm chart. DELETE IT.** The user rejected
  CronJob; the deployment is now ArgoCD event-driven (see §5).
- `docs/argocd-deployment-design.md` — the approved deployment design.

> **Action for the next model:** commit the rustls + Dockerfile work, and
> **remove `charts/`** (the CronJob chart). Do NOT commit the design doc as
> "done" — it's a living design.

---

## 4. Verified facts about the real NetBird API (from live testing)

- Auth header `Authorization: Token <token>` works (also `Bearer`).
- Base URL `https://api.netbird.io`.
- Error body is JSON `{"message": "...", "code": <int>}`.
- Status codes: 401 invalid token, 404 GET-not-found, **400** delete-not-found,
  **409** duplicate name, **422** validation.
- Group/peer/policy response shapes match the code's DTOs (extra fields ignored).
- NetBird name rule is **non-empty only** (accepts spaces, symbols, unicode,
  slashes, 300-char names).
- NetBird allows **duplicate peer names** (the user's org has duplicates).

---

## 5. The approved deployment design (build this next)

Full detail: **`docs/argocd-deployment-design.md`**. Summary:

**Architecture: ArgoCD Sync-Hook Job (event-driven, NOT a CronJob).**
- The netstate config (`server.yaml`) lives in a **single git repo** that an
  **ArgoCD Application** watches.
- The config is a **ConfigMap**; a **Sync-hook Job** runs `netstate apply`
  every time ArgoCD syncs (i.e. when the config changes).
- **Trigger: polling** (ArgoCD default ~3 min). **State: PVC** for the ledger.
- **Operator: later** (follow-up). **No Helm chart** for the runtime — plain
  manifests in a single repo.

**Deliverable to build:**
1. Plain K8s manifests: `netstate-config.yaml` (ConfigMap with `server.yaml` +
   `netstate.config.json`), `reconcile-job.yaml` (Sync-hook Job), Secret,
   PVC, and an `Application.yaml` (ArgoCD). Use `sync-wave` so the ConfigMap
   applies before the hook Job.
2. **Discord notification feature** in netstate (see §6).

---

## 6. Next feature to build: Discord notification

When netstate detects a **new** pending manual change (in `review` mode), post
a message to a **Discord webhook**. Discord only for now.

- Add to tool config (`netstate.config.json`):
  ```json
  {
    "manualChanges": { "mode": "review" },
    "notifications": { "discord": { "webhookUrl": "..." } }
  }
  ```
- Also support `NETSTATE_DISCORD_WEBHOOK` env var (preferred; never commit the
  URL).
- Notify only on **new** pending changes (not every run) to avoid spam.
- Message: resource kind/name, what changed, how to review.
- **Test against the user's personal Discord server** (they will provide a
  webhook URL).
- `--fail-on-pending` stays an optional flag (not the default).

---

## 7. How to verify your work

```sh
./scripts/ci-check.sh            # mirrors CI: fmt, clippy, test, e2e, audit
cargo test                       # 158 tests
cargo clippy --all-targets --all-features
cargo fmt -- --check
```

Real-API testing (user's personal NetBird cloud token):
`NETBIRD_API_TOKEN=<token>` — use `netstate ping` first, then `plan` (read-only)
before any `apply`. Always clean up any temp resources you create.

---

## 8. Key files map

| File | Purpose |
|---|---|
| `src/api/transport.rs`, `src/api/errors.rs` | API client + typed errors |
| `src/engine/scan.rs`, `src/engine/diff.rs` | Reconciliation brain |
| `src/resources/names.rs` | Name validation (non-empty only) |
| `src/cli/commands.rs`, `src/cli/args.rs` | CLI commands (incl. `ping`) |
| `src/logging.rs` | `RUST_LOG` levels |
| `Dockerfile` | 7.9MB scratch image |
| `scripts/ci-check.sh` | Local CI mirror |
| `docs/argocd-deployment-design.md` | Approved deployment design |
| `docs/NEXT_SESSION.md` | This handoff |

---

## 9. Immediate next steps (in order)

1. Commit the rustls + Dockerfile + `.dockerignore` work; **delete `charts/`**.
2. Build the **Discord notification** feature in netstate (config + env var +
   notify-on-new-pending + tests).
3. Build the **ArgoCD plain manifests** (ConfigMap, Sync-hook Job, Secret, PVC,
   Application) per the design doc.
4. Test Discord against the user's personal server; validate manifests with
   `kubectl`/ArgoCD once the user provides VM/cluster access.
