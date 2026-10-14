# NetState — Kubernetes Minimum Resources & Benchmarks

This document records the **minimum resources needed** to run NetState's
ArgoCD Sync-hook Job deployment, plus benchmarks gathered from the local k3s
cluster. Numbers marked *"pending live measurement"* are filled in during the
on-cluster test; everything else is measured/known today.

> The deployment is deliberately small: a single Job pod that runs `netstate
> apply`, mounts a ConfigMap (declared state) and a PVC (state ledger), and
> exits. There is no long-running server, so steady-state footprint is zero —
> resources are consumed only during each reconcile (per ArgoCD sync).

## 1. Cluster minimum requirements

Measured against the local k3s node (`cypher`, Ubuntu 24.04):

| Resource | This cluster | Comfortable minimum for NetState |
|---|---|---|
| CPU | 8 cores | 1 vCPU (reconcile uses ~1 core briefly) |
| Memory | 22 GiB | 512 MiB–1 GiB |
| Ephemeral storage | ~48 GiB | ~2 GiB (image pull + logs) |
| Persistent storage | `local-path` (default) | 1 GiB PVC (state ledger) |
| Kubernetes | v1.34.5+k3s1 | >= 1.21 (Job `ttlSecondsAfterFinished`, `secretKeyRef.optional`) |
| Container runtime | containerd (k3s) | any |

NetState itself is stateless between runs except for the small `state.json`
ledger on the PVC (see §4).

## 2. The reconcile image

| Item | Value |
|---|---|
| Image size | **7.93 MB** (scratch runtime, no shell/CA/glibc) |
| Binary | 5.33 MB (5,327,904 bytes), static-pie, stripped, musl |
| Build time (this VM, BuildKit, cold cache) | ~9.5 min |
| Image | `ghcr.io/nkwenti-severian-ndongtsop/netstate:<appVersion>` (default; local tag `netstate:0.1.0` used for testing) |

## 3. Pod resource requests / limits (chart defaults)

Set in `charts/netstate/values.yaml` → `resources`:

| | Requests | Limits |
|---|---|---|
| CPU | 50m | 500m |
| Memory | 32Mi | 128Mi |

These are conservative. A reconcile run is short (seconds) and bursty: the
engine fetches live groups/peers/policies in parallel and writes concurrently.

## 4. Persistent storage (state ledger, ADR 0002)

| Item | Value |
|---|---|
| PVC | `netstate-state`, size **1 GiB** (chart default) |
| Access mode | `ReadWriteOnce` |
| Storage class | `local-path` (default on k3s) |
| Content | `state.json` ledger (KBs) — origin/decision/history per resource |
| GID | pod `fsGroup: 10001` so UID 10001 can write |

1 GiB is far more than the ledger needs (it grows a few KB per resource); the
size is a floor for the storage class, not a usage target.

## 5. Secrets

| Secret | Key | Source |
|---|---|---|
| NetBird API token | `token` | `secret.netbirdToken` or `existingSecret` |
| Discord webhook URL (optional) | `discord-webhook` | `secret.discordWebhook` or `existingSecret` |

## 6. Benchmarks — recorded during the on-cluster test

Filled in when the reconcile Job runs against the real NetBird API:

| Metric | Value |
|---|---|
| Job run duration (total) | *pending live measurement* |
| Pod startup → binary start | *pending live measurement* |
| Peak CPU during reconcile | *pending live measurement* |
| Peak memory during reconcile | *pending live measurement* |
| Number of API calls (groups/peers/policies) | *pending live measurement* |
| PVC utilization after N syncs | *pending live measurement* |
| `plan` vs `apply` wall time | *pending live measurement* |

Measurement method: `kubectl get job -o jsonpath` (start/completion times),
`kubectl top pod` (CPU/memory), `kubectl get pvc` / `du` on the ledger, and
`netstate plan --json` output.

## 7. Cost of reconciliation

- **Trigger:** ArgoCD sync only (poll ~3 min or webhook). No periodic load.
- **Runtime:** a Job pod exists for the seconds of the reconcile, then is
  auto-deleted (`ttlSecondsAfterFinished: 300`).
- **Idle cost:** none (no Deployment/StatefulSet, no always-on pod).
