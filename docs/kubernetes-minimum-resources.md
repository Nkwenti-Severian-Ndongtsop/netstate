# NetState — Kubernetes Minimum Resources & Benchmarks

> **What this is:** a friendly, practical guide to how much your cluster needs
> to run NetState's ArgoCD Sync-hook Job, with real numbers measured on a k3s
> test cluster against the live NetBird API.
>
> The short version: **NetState is tiny.** It runs as a short-lived Job that
> appears for a few seconds during each ArgoCD sync, reconciles your NetBird
> org, and disappears. There is no always-on server, so idle cost is zero.

---

## 1. The good news: what you actually need

Because NetState runs as a one-shot **Job** (not a server), the requirements
are small:

| Resource | Measured on the k3s test node | Comfortable minimum |
|---|---|---|
| CPU | 8 cores (shared) | **1 vCPU** is plenty |
| Memory | 22 GiB (shared) | **512 MiB–1 GiB** for the cluster |
| Ephemeral disk | ~48 GiB | ~2 GiB (image + logs) |
| Persistent storage | `local-path` (default) | **200 Mi PVC** for the state ledger |
| Kubernetes version | v1.34.5+k3s1 | >= 1.21 |
| Container runtime | containerd (k3s) | any |

> NetState is stateless between runs except for the small `state.json` ledger
> on the PVC — a few KB per resource.

## 2. The reconcile image (the whole thing is 7.93 MB)

| Item | Value |
|---|---|
| Image size | **7.93 MB** (scratch base: no shell, no CA bundle, no glibc) |
| Binary | ~5.1 MB, static, stripped |
| First-pull time (local registry) | **~194 ms** |
| Image | `ghcr.io/nkwenti-severian-ndongtsop/netstate:<appVersion>` by default |
| Rebuild (incremental, this VM) | ~2–9 min depending on cache |

## 3. Pod resources — requests vs reality

Chart defaults (`values.yaml` → `resources`):

| | Requests | Limits |
|---|---|---|
| CPU | 50m | 500m |
| Memory | 32Mi | 128Mi |

**Measured reality** — a full `plan` against the live org:

| Metric | Measured |
|---|---|
| Wall time (plan, read-only) | **1.23 s** |
| Peak memory (max RSS) | **~4.5 MiB** |
| CPU used | 0.06 s (user + system) |
| Whole Job wall time (pod up → done) | **4–10 s** depending on image pull |

So the 32 MiB request is ~7x headroom over actual use, and the 128 MiB limit
is generous. You could even shrink them, but the defaults are already tiny.

## 4. Persistent storage — the state ledger (ADR 0002)

| Item | Value |
|---|---|
| PVC | `netstate-state`, size **200 Mi** (chart default) |
| Access mode | `ReadWriteOnce` |
| Storage class | `local-path` on k3s (any standard class works) |
| Content | `state.json` — origin / decision / history per resource |
| Group | `fsGroup: 10001` so the non-root process can write |

The ledger is tiny (a handful of KB per resource), so 200 Mi is a floor, not a
usage target — even thousands of resources stay well under it. It survives Job
restarts — verified across many reconcile runs.

## 5. Secrets (kept out of the repo)

| Secret | Key | Where from |
|---|---|---|
| NetBird API token | `token` | `secret.netbirdToken` or `existingSecret` |
| Discord webhook URL (optional) | `discord-webhook` | `secret.discordWebhook` or `existingSecret` |

Never commit real values — pass them at install time.

## 6. End-to-end verification on the test cluster (all green)

| Check | Result |
|---|---|
| Chart installs (`helm install`) | ✅ deployed, revision 2 |
| **Image built from the repo `Dockerfile`** (musl + `scratch`) | ✅ 7.93 MB; Job pod `imageID` matched the build's config digest |
| Sync-hook Job runs `apply --json` | ✅ succeeded, 5 resources analyzed |
| PVC persists the ledger across runs | ✅ 5 `pending` entries, 1 event each |
| Discord notification **enabled + configured** | ✅ logged every run |
| Discord notification **sent** | ✅ `webhook notification delivered` |
| **Dedup** (re-run → no duplicate alert) | ✅ `no new pending changes to report` |
| `--json` logs stay clean (no banner) | ✅ only INFO + JSON |

Real notification log lines from the reconcile Job:

```
INFO notifications enabled via Discord; posting new pending manual changes count=5
INFO Discord webhook notification delivered
INFO notification sent on Discord for new pending manual changes count=5
```

## 7. Lesson learned: image tags vs `pullPolicy`

During testing, k3s kept using a **stale image** even after a new one was
pushed, because the tag (`:0.1.0`) was unchanged and `pullPolicy: IfNotPresent`
means "if the tag is present locally, don't pull".

For the release pipeline:
- Use **immutable, unique tags per release** (e.g. `:1.0.0`, never overwritten),
  so `IfNotPresent` is safe.
- Or set `image.pullPolicy: Always` when iterating on a fixed tag.
- This is the same discipline you'd use for any CI/CD image.

## 8. Cost of reconciliation

- **Trigger:** ArgoCD sync only (poll ~3 min, or webhook for near-realtime).
- **Runtime:** a Job pod exists for the few seconds of the reconcile, then is
  auto-cleaned (`ttlSecondsAfterFinished`).
- **Idle cost:** none. No Deployment, no StatefulSet, no always-on pod.
