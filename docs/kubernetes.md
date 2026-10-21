# Kubernetes & Helm

NetState ships as a **Helm chart** (`charts/netstate`) that runs reconciliation
as a short-lived **ArgoCD Sync-hook Job**. There is no Deployment, no
StatefulSet, and no always-on process — a pod appears for a few seconds during
each sync, reconciles NetBird, and disappears.

> **Design background:** see [ADR 0004 (Helm chart)](adr/0004-ship-runtime-as-helm-chart.md)
> and the [ArgoCD design](argocd-deployment-design.md).

## Architecture

```mermaid
flowchart TB
    subgraph Git["Config repo (git)"]
        S["server.yaml + tool config"]
    end
    subgraph Argo["ArgoCD"]
        A["Application"]
    end
    subgraph K8s["Kubernetes"]
        CM["ConfigMap"]
        SEC["Secret<br/>(NetBird token / Discord)"]
        PVC[("PVC<br/>state.json")]
        JOB["Sync-hook Job<br/>netstate apply"]
    end
    NB["NetBird API"]
    D["Discord"]

    Git -->|change detected| A
    A -->|sync| CM
    CM --> JOB
    SEC --> JOB
    PVC <--> JOB
    JOB --> NB
    JOB -.->|new pending change| D
```

The chart creates:

| Resource | Purpose |
| --- | --- |
| `ConfigMap` | `server.yaml` (declared state) + `netstate.config.json` |
| `Secret` | `token` (NetBird API) and optional `discord-webhook` |
| `PersistentVolumeClaim` | The `state.json` review ledger |
| `ServiceAccount` | Optional; no Kubernetes RBAC is needed |
| `Job` | The reconcile workload (`apply`) |

All namespaced resources carry `argocd.argoproj.io/sync-wave`: the ConfigMap,
Secret, and PVC are wave `0`, the Job is wave `1`, so the Job always reads the
current config.

## Prerequisites

- Kubernetes >= 1.21 (tested on k3s)
- Helm 3
- A NetBird API token ([create one](https://app.netbird.io/) under *Account →
  Personal access tokens*)
- The container image in a registry your cluster can pull from (GHCR; see below)

## Image

The default repository is:

```
ghcr.io/nkwenti-severian-ndongtsop/netstate
```

The tag defaults to the chart's `appVersion` when `image.tag` is empty. For
releases, **use immutable tags** (e.g. `0.1.0`, never overwritten) so
`pullPolicy: IfNotPresent` is safe. While iterating on a reused tag, set
`image.pullPolicy: Always` or the cluster may serve a stale image (see
[Troubleshooting](#troubleshooting)).

Build it yourself from the repository root:

```sh
docker build -t ghcr.io/nkwenti-severian-ndongtsop/netstate:0.1.0 .
docker push ghcr.io/nkwenti-severian-ndongtsop/netstate:0.1.0
```

The image is a multi-stage build: `rust:1.94-alpine` + `musl-dev` compiles a
fully static binary, and the runtime stage is `scratch` (7.93 MB total).

## Install

!!! tip "Published releases"
    Once a release is tagged, install the chart straight from GHCR (see
    [Releasing](releasing.md)):

    ```sh
    helm upgrade --install netstate \
      oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate \
      --version 0.1.0 \
      --namespace netstate --create-namespace \
      --set existingSecret.name=netstate-secrets
    ```

    The steps below use the local `charts/netstate` checkout.

### 1. Create the Secret (recommended)

Keep tokens out of `values.yaml` and shell history:

```sh
kubectl create namespace netstate --dry-run=client -o yaml | kubectl apply -f -

kubectl -n netstate create secret generic netstate-secrets \
  --from-literal=token="$NETBIRD_API_TOKEN" \
  --from-literal=discord-webhook="$NETSTATE_DISCORD_WEBHOOK"
```

The second key is optional; omit it to disable notifications.

### 2. Install the chart

```sh
helm upgrade --install netstate charts/netstate \
  --namespace netstate --create-namespace \
  --set image.repository=ghcr.io/nkwenti-severian-ndongtsop/netstate \
  --set image.tag=0.1.0 \
  --set existingSecret.name=netstate-secrets
```

Or let the chart create the Secret from values (fine for a quick test, but
prefer `existingSecret` in production):

```sh
helm upgrade --install netstate charts/netstate \
  --namespace netstate --create-namespace \
  --set image.tag=0.1.0 \
  --set secret.netbirdToken="$NETBIRD_API_TOKEN" \
  --set secret.discordWebhook="$NETSTATE_DISCORD_WEBHOOK"
```

### 3. Verify

```sh
kubectl -n netstate get job,pod
kubectl -n netstate logs -l app.kubernetes.io/instance=netstate --tail=-1
```

A successful run prints the startup banner, the per-resource result, and a
summary line such as:

```
apply summary: 0 added, 2 in sync, 0 deleted, 0 kept, 3 pending review
```

Add `--json` via `job.extraArgs` if you want a machine-readable document
instead (the banner is then suppressed).

The Job is deleted automatically after `job.ttlSecondsAfterFinished` (default
300 s).

## Declaring state

Edit `serverConfig` in `values.yaml` (or the ConfigMap) — this is the GitOps
source of truth:

```yaml
serverConfig: |
  groups:
    - name: prod-servers
      peers: [web-01, web-02]
    - name: admins
      peers: [alice]
  peers:
    - name: web-01
    - name: web-02
    - name: alice
  policies:
    - name: allow-ssh
      rules:
        - name: ssh
          action: accept
          protocol: tcp
          ports: ["22"]
          sources: [admins]
          destinations: [prod-servers]
```

`toolConfig` is rendered into `netstate.config.json`:

```yaml
toolConfig:
  resources: ["group", "policy"]   # peers are read-only
  manualChanges:
    mode: review                   # stage dashboard changes for review
  netbird:
    managementUrl: ""              # empty = https://api.netbird.io
  stateFile: /state/state.json
```

## Key values

| Value | Default | Notes |
| --- | --- | --- |
| `image.repository` | `ghcr.io/nkwenti-severian-ndongtsop/netstate` | Registry path |
| `image.tag` | chart `appVersion` | Use immutable release tags |
| `image.pullPolicy` | `IfNotPresent` | `Always` while iterating on a tag |
| `serverConfig` | example groups/policies | Declared NetBird state |
| `toolConfig.resources` | `["group", "policy"]` | Managed kinds |
| `toolConfig.manualChanges.mode` | `review` | or `reject` |
| `existingSecret.name` | `""` | Recommended; keys `token` / `discord-webhook` |
| `secret.netbirdToken` | `""` | Used only when no existing Secret |
| `persistence.size` | `200Mi` | Ledger PVC size |
| `persistence.existingClaim` | `""` | Reuse a claim |
| `job.extraArgs` | `[]` | e.g. `["--fail-on-pending"]` |
| `job.ttlSecondsAfterFinished` | `300` | Auto-clean finished Jobs |
| `logging.level` | `info` | Sets `RUST_LOG` |
| `resources.requests` | `50m` / `32Mi` | Measured use is ~4.5 MiB |
| `resources.limits` | `500m` / `128Mi` | Plenty of headroom |
| `serviceAccount.create` | `false` | No RBAC required |

See [`values.yaml`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/blob/main/charts/netstate/values.yaml)
for every option, including `imagePullSecrets`, `nodeSelector`, `tolerations`,
and `affinity`.

## Reviewing manual changes

A dashboard change is staged as `pending`; the Job skips it and (optionally)
posts a Discord alert. Resolve it with a one-off pod that mounts the same
ConfigMap and PVC:

```yaml
apiVersion: batch/v1
kind: Job
metadata:
  name: netstate-review
  namespace: netstate
spec:
  ttlSecondsAfterFinished: 600
  template:
    spec:
      restartPolicy: Never
      securityContext:
        runAsNonRoot: true
        runAsUser: 10001
        runAsGroup: 10001
        fsGroup: 10001
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: netstate
          image: ghcr.io/nkwenti-severian-ndongtsop/netstate:0.1.0
          # list pending changes; add --keep <name> or --discard <name> to act
          args: ["review"]
          volumeMounts:
            - name: config
              mountPath: /config
              readOnly: true
            - name: state
              mountPath: /state
          securityContext:
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities:
              drop: ["ALL"]
      volumes:
        - name: config
          configMap:
            name: netstate-config
        - name: state
          persistentVolumeClaim:
            claimName: netstate-state
```

```sh
kubectl apply -f review-job.yaml
kubectl -n netstate logs job/netstate-review
```

Then edit `args` to `["review", "--keep", "prod-servers"]` (or `--discard`,
`--keep-all`, `--discard-all`) and re-apply.

To make a pending change **fail the sync** instead of only alerting, add the
hard gate:

```sh
helm upgrade netstate charts/netstate -n netstate \
  --reuse-values --set job.extraArgs[0]=--fail-on-pending
```

## Security

The chart is secure by default:

- Runs as non-root **UID/GID 10001**, `runAsNonRoot: true`.
- `readOnlyRootFilesystem: true`, `allowPrivilegeEscalation: false`, all
  capabilities dropped, `seccompProfile: RuntimeDefault`.
- `fsGroup: 10001` makes the PVC writable by the non-root process.
- No Kubernetes RBAC: the Job only calls the NetBird API; the ServiceAccount is
  optional and the token is not mounted by default.
- Secrets live in a Kubernetes `Secret` (prefer `existingSecret`), never in the
  ConfigMap or git.

## Resource requirements

NetState is tiny. Measured on a k3s test cluster against the live API:

| Metric | Measured |
| --- | --- |
| Image | 7.93 MB |
| Binary | ~5.1 MB, static, stripped |
| `plan` wall time | 1.23 s |
| Peak RSS | ~4.5 MiB |
| Whole Job (pod up → done) | 4–10 s |

See [Minimum resources](kubernetes-minimum-resources.md) for the full table and
benchmarks.

## Troubleshooting

| Symptom | Cause / fix |
| --- | --- |
| Job uses an old build | Reused tag + `IfNotPresent`. Use an immutable tag or set `image.pullPolicy: Always`. |
| `401` / `invalid token` | The Secret key is `token` (not `apiToken`); check `existingSecret.name` and `tokenKey`. |
| Job stuck `ContainerCreating` | First-time image unpack on a slow link; check `kubectl describe pod` events. |
| `declared peer(s) not found` | netstate never creates peers — install the NetBird agent or remove the peer from the declaration. |
| No Discord message | Expected on repeat runs: only **newly** pending changes alert. See [Notifications](notifications.md). |
| Need more detail | Set `logging.level: debug` (maps to `RUST_LOG`). |
