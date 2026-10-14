# NetState — Next Session Handoff

> **Purpose:** This file is a self-contained prompt for the model that continues
> this work. It captures the current state, what was decided, and exactly what
> to build next. Read this first, then `docs/argocd-deployment-design.md` for
> the deployment design and `docs/adr/README.md` for the decision records.

---

## 1. What NetState is

`netstate` is a **Rust CLI** that does declarative, GitOps-style reconciliation
of a **NetBird** organization. It keeps NetBird's Groups, Peer group-membership,
and Access Policies in sync with YAML checked into a repo, and treats manual
dashboard changes as **reviewable events** (a `pending` decision in a state
ledger) instead of silently overwriting them.

Commands: `validate`, `plan`, `apply`, `review`, `history`, `ping`.

---

## 2. Current state

**Committed (origin/main):**
- `95a1d67` — NetBird parity, API error hardening, `ping`, debug logging,
  local CI check (158 tests).
- `ceddca2` — rustls-based static Docker image + ArgoCD deployment design;
  `charts/` (obsolete CronJob chart) deleted.

**Uncommitted (this session — do not lose):**
- **Discord notifications** — when a manual change is *newly* staged as
  `pending`, netstate posts to a Discord webhook (config
  `notifications.discord.webhookUrl` or `NETSTATE_DISCORD_WEBHOOK` env var).
  Notify-once dedup lives in the ledger's `manual_detected` history event.
  Best-effort: a webhook failure never fails reconciliation. `--fail-on-pending`
  stays an optional CI gate (not the default). 172 tests pass.
- **Architecture Decision Records** (`docs/adr/`, ADRs 0001–0005) and a living
  `docs/TODO.md`. **ADR 0004 was revised**: the runtime is a **Helm chart**, not
  plain manifests (the user reversed the earlier "no Helm" decision).
- **Helm chart** `charts/netstate` — ConfigMap (server.yaml +
  netstate.config.json), ArgoCD **Sync-hook Job**, Secret, PVC, optional
  ServiceAccount. Validated: `helm lint` clean, `helm template` correct across
  all value branches, `helm package` works.

**Not committed** (no plain `deploy/` manifests — the user rejected them).

---

## 3. The plan the user gave

Moving gradually, in this order:

1. ~~Design the Helm chart~~ → **done this session.**
2. **Test it on the user's local cluster** — specifically test the ArgoCD flow
   of **monitoring a repo**; then test everything; then **push**.
3. **Next:** release flow + pipeline for the **Docker image** and the **Helm
   chart** (GitHub Releases).
4. **Finally:** documentation with a tool whose colors resemble **NetBird /
   NetState** branding.

---

## 4. The Helm chart

`charts/netstate` (`version 0.1.0`, `appVersion 0.1.0`).

| File | Purpose |
|---|---|
| `Chart.yaml` | Chart metadata |
| `values.yaml` | `serverConfig`, `toolConfig`, `existingSecret`, `secret`, `persistence`, `job`, `securityContext`, `resources`, `serviceAccount`, scheduling |
| `values.schema.json` | JSON schema (validated by `helm lint`) |
| `templates/_helpers.tpl` | name/label/secret/pvc/SA helpers + `netstate.toolConfigJson` |
| `templates/configmap.yaml` | `server.yaml` + `netstate.config.json` (sync-wave 0) |
| `templates/secret.yaml` | Created only when `existingSecret.name` is empty and a secret value is set (sync-wave 0) |
| `templates/pvc.yaml` | State ledger PVC, `fsGroup: 10001` (sync-wave 0) |
| `templates/job.yaml` | Sync-hook Job `netstate apply --json` (sync-wave 1) |
| `templates/serviceaccount.yaml` | Off by default (no cluster perms needed) |
| `templates/NOTES.txt` | Install/verify instructions |

Key behaviors:
- Job runs `apply --json` on every ArgoCD sync; ConfigMap/Secret/PVC apply first
  (sync-wave 0 vs 1).
- `NETBIRD_API_TOKEN` from the Secret; `NETSTATE_DISCORD_WEBHOOK` optional.
- Non-root UID 10001, read-only root fs, all capabilities dropped.
- `job.extraArgs` supports `--fail-on-pending` (opt-in hard gate).
- Default image `ghcr.io/nkwenti-severian-ndongtsop/netstate:<appVersion>` —
  **not published yet**; must be built/pushed before cluster testing.

Validate:
```sh
helm lint charts/netstate
helm template netstate charts/netstate --namespace netstate
```

---

## 5. Verified facts about the real NetBird API (from live testing)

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

## 6. How to verify your work

```sh
./scripts/ci-check.sh            # mirrors CI: fmt, clippy, test, e2e, audit
cargo test                       # 172 tests
cargo clippy --all-targets --all-features
cargo fmt -- --check
helm lint charts/netstate
helm template netstate charts/netstate --namespace netstate
```

Real-API testing (user's personal NetBird cloud token):
`NETBIRD_API_TOKEN=<token>` — use `netstate ping` first, then `plan` (read-only)
before any `apply`. Always clean up any temp resources you create.

> **Toolchain note:** this Linux environment has no system Rust/C toolchain.
> A user-local toolchain was installed via `rustup` (`~/.cargo`) and a
> user-local GCC via extracted debs (`~/toolchain`); `helm` is in `~/.local/bin`.
> Source `~/toolchain-env.sh` before any cargo/helm/gcc command.

---

## 7. Immediate next steps (in order)

1. **Test on the user's local cluster** (user provides cluster/ArgoCD access
   and a NetBird token / Discord webhook):
   - Build + push the image (`ghcr.io/nkwenti-severian-ndongtsop/netstate`) or
     point the chart at a local registry.
   - Stand up the ArgoCD **repo-monitoring** flow; `helm install netstate
     charts/netstate` with a real `secret.netbirdToken`.
   - Confirm the Sync-hook Job reconciles and the PVC persists `state.json`;
     confirm a Discord notification arrives exactly once per new pending change.
2. **Push** the completed work (currently uncommitted) once tests pass.
3. **Release pipeline**: GHCR image build/push + Helm chart package/publish +
   GitHub Releases.
4. **Final documentation** pass with NetBird/NetState-style colors.

See `docs/TODO.md` for the full living work list.
