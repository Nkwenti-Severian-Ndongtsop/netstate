# Kubernetes and Helm

The NetState Helm chart runs reconciliation as a short-lived Job. There is no
Deployment, no StatefulSet, and no always-on process. A pod appears during a
sync, reconciles NetBird, and exits.

This page covers installation, every value, secrets, the review workflow, and
day-two operations.

## Prerequisites

- Kubernetes 1.21 or newer. The chart is tested on k3s.
- Helm 3.8 or newer, which is required for OCI charts.
- A NetBird API token.
- The peers you manage already enrolled in NetBird.
- Network access from the cluster to `api.netbird.io` and, if you enable it,
  `discord.com`.

## Install

### From GHCR (recommended)

The chart is published as an OCI artifact. Create the namespace and Secret
first, then install:

```sh
kubectl create namespace netstate --dry-run=client -o yaml | kubectl apply -f -

kubectl -n netstate create secret generic netstate-secrets \
  --from-literal=token="$NETBIRD_API_TOKEN"

helm upgrade --install netstate \
  oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate \
  --version 0.7.0 \
  --namespace netstate \
  --set existingSecret.name=netstate-secrets
```

Add `--from-literal=discord-webhook="$NETSTATE_DISCORD_WEBHOOK"` to the Secret
to enable Discord alerts. If you already manage the Secret with External
Secrets, SealedSecrets, or SOPS, create it there and run only the `helm`
command.

The image tag defaults to the chart `appVersion`, which is `0.7.0` for this
release.

### From a local checkout

```sh
kubectl create namespace netstate --dry-run=client -o yaml | kubectl apply -f -

kubectl -n netstate create secret generic netstate-secrets \
  --from-literal=token="$NETBIRD_API_TOKEN"

helm upgrade --install netstate charts/netstate \
  --namespace netstate \
  --set existingSecret.name=netstate-secrets
```

### Preview the manifests

```sh
helm template netstate charts/netstate --namespace netstate
helm lint charts/netstate
```

## Credentials

### Recommended: an existing Secret

Create the Secret yourself, ideally with External Secrets, SealedSecrets, or
SOPS:

```sh
kubectl create namespace netstate --dry-run=client -o yaml | kubectl apply -f -

kubectl -n netstate create secret generic netstate-secrets \
  --from-literal=token="$NETBIRD_API_TOKEN" \
  --from-literal=discord-webhook="$NETSTATE_DISCORD_WEBHOOK"
```

The `discord-webhook` key is optional. Omit it to disable notifications.

Then point the chart at it:

```sh
--set existingSecret.name=netstate-secrets
```

The default keys are `token` and `discord-webhook`. Override them with
`existingSecret.tokenKey` and `existingSecret.discordWebhookKey` if your Secret
uses different names.

### Quick test: let the chart create the Secret

```sh
helm upgrade --install netstate charts/netstate \
  --namespace netstate --create-namespace \
  --set secret.netbirdToken="$NETBIRD_API_TOKEN" \
  --set secret.discordWebhook="$NETSTATE_DISCORD_WEBHOOK"
```

This works for a test, but it puts the values in the Helm release. Prefer an
existing Secret in production.

## Values reference

Every value is optional and has a default. Override only what you need.

### Naming

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `nameOverride` | string | `""` | Replaces the chart name in resource names. |
| `fullnameOverride` | string | `""` | Replaces the full generated name. |

### Image

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `image.repository` | string | `ghcr.io/nkwenti-severian-ndongtsop/netstate` | Image repository. |
| `image.tag` | string | chart `appVersion` | Image tag. Use an immutable release tag. |
| `image.pullPolicy` | string | `IfNotPresent` | Use `Always` while iterating on a reused tag. |
| `imagePullSecrets` | list | `[]` | Pull secrets for a private registry. |

### Declared state

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `serverConfig` | string | example groups and policy | The contents of `server.yaml`. |

`serverConfig` is rendered into the ConfigMap. It is the GitOps source of truth
for the NetBird resources.

### Tool config

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `toolConfig.resources` | list | `["group", "policy"]` | Managed resources. Add `"posture_check"`, `"network"`, `"nameserver_group"`, `"dns_settings"`, or `"setup_key"` to manage those resources. |
| `toolConfig.manualChanges.mode` | string | `review` | `review` or `reject`. |
| `toolConfig.netbird.managementUrl` | string | `""` | Empty means `https://api.netbird.io`. |
| `toolConfig.stateFile` | string | `/state/state.json` | Ledger path inside the container. |

The chart renders these into `netstate.config.json`. Keep `stateFile` on the
mounted PVC.

### Secrets

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `existingSecret.name` | string | `""` | Use an existing Secret instead of creating one. |
| `existingSecret.tokenKey` | string | `token` | Key for the NetBird token. |
| `existingSecret.discordWebhookKey` | string | `discord-webhook` | Key for the Discord webhook. |
| `secret.netbirdToken` | string | `""` | Token used when no existing Secret is set. |
| `secret.discordWebhook` | string | `""` | Webhook used when no existing Secret is set. |

### Persistence

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `persistence.enabled` | boolean | `true` | Create a PVC for the ledger. |
| `persistence.size` | string | `200Mi` | PVC size. The ledger is tiny. |
| `persistence.storageClass` | string | `""` | Empty uses the cluster default. |
| `persistence.accessMode` | string | `ReadWriteOnce` | PVC access mode. |
| `persistence.existingClaim` | string | `""` | Use an existing PVC. |

### Job

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `job.extraArgs` | list | `[]` | Extra arguments after `apply`. |
| `job.backoffLimit` | integer | `2` | Retries before the Job is marked failed. |
| `job.ttlSecondsAfterFinished` | integer | `300` | Delete the finished Job after this many seconds. Set `0` to keep it. |
| `job.annotations` | map | `{}` | Extra annotations on the Job. |

The Job runs:

```text
netstate apply
```

Add arguments with `job.extraArgs`:

| Goal | Value |
| --- | --- |
| Machine-readable JSON output | `["--json"]` |
| Fail the sync while a change is pending | `["--fail-on-pending"]` |
| Both | `["--json", "--fail-on-pending"]` |

### Security

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `securityContext.pod.runAsUser` | integer | `10001` | Container UID. |
| `securityContext.pod.runAsGroup` | integer | `10001` | Container GID. |
| `securityContext.pod.runAsNonRoot` | boolean | `true` | Refuse to run as root. |
| `securityContext.pod.fsGroup` | integer | `10001` | Makes the PVC writable by the container. |
| `securityContext.pod.seccompProfile.type` | string | `RuntimeDefault` | Seccomp profile. |
| `securityContext.container.readOnlyRootFilesystem` | boolean | `true` | Read-only root filesystem. |
| `securityContext.container.allowPrivilegeEscalation` | boolean | `false` | Blocks privilege escalation. |
| `securityContext.container.capabilities.drop` | list | `["ALL"]` | Drops all Linux capabilities. |

### Resources

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `resources.requests.cpu` | string | `50m` | CPU request. |
| `resources.requests.memory` | string | `32Mi` | Memory request. |
| `resources.limits.cpu` | string | `500m` | CPU limit. |
| `resources.limits.memory` | string | `128Mi` | Memory limit. |

Measured usage is about 4.5 MiB of memory and 0.06 seconds of CPU for a plan
against a real organization. The defaults are generous.

### Logging

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `logging.level` | string | `info` | Sets `RUST_LOG`. Values: `error`, `warn`, `info`, `debug`, `trace`. |

### Service account

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `serviceAccount.create` | boolean | `false` | Create a ServiceAccount. |
| `serviceAccount.name` | string | `""` | Use an existing ServiceAccount. |
| `serviceAccount.annotations` | map | `{}` | Annotations, for example for workload identity. |

NetState needs no Kubernetes RBAC. The ServiceAccount is only useful for
workload identity or a future write-back feature.

### Scheduling

| Value | Type | Default | Description |
| --- | --- | --- | --- |
| `nodeSelector` | map | `{}` | Node selector. |
| `tolerations` | list | `[]` | Tolerations. |
| `affinity` | map | `{}` | Affinity rules. |

## Declaring NetBird state

Set `serverConfig` in a values file:

```yaml
serverConfig: |
  groups:
    - name: admins
      description: Administrators
      peers: [alice, bob]
    - name: prod-servers
      description: Production fleet
      peers: [web-01, web-02]
  peers:
    - name: alice
    - name: bob
    - name: web-01
    - name: web-02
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

For every field, see the [resource reference](../resources/index.md).

## Verify a run

```sh
kubectl -n netstate get job,pod
kubectl -n netstate logs -l app.kubernetes.io/instance=netstate --tail=-1
```

A successful run prints the banner and a summary:

```text
apply summary: 0 added, 2 in sync, 0 deleted, 0 kept, 3 pending review
```

The Job is deleted after `job.ttlSecondsAfterFinished`. If it has already
disappeared, run `helm upgrade` again or delete the Job so the next sync
recreates it.

## Review a manual change

A dashboard change is staged as `pending`. The Job skips it and can notify
Discord. To resolve it, run a one-off review Job with the same ConfigMap and
PVC.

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
          image: ghcr.io/nkwenti-severian-ndongtsop/netstate:0.7.0
          args: ["review"]
          env:
            - name: NETBIRD_API_TOKEN
              valueFrom:
                secretKeyRef:
                  name: netstate-secrets
                  key: token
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

To act, change `args` to one of:

```yaml
args: ["review", "--keep", "prod-servers"]
args: ["review", "--discard", "prod-servers"]
args: ["review", "--keep-all"]
args: ["review", "--discard-all"]
```

Then re-apply the Job and run the reconcile Job again.

## Upgrades

```sh
helm upgrade netstate \
  oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate \
  --version <new-version> \
  --namespace netstate \
  --reuse-values
```

Use an immutable image tag for every release. If you reuse a tag while testing,
set `image.pullPolicy=Always` so the cluster does not serve a stale image.

## ArgoCD

The chart is designed for ArgoCD. See [ArgoCD](argocd.md) for an Application
example, sync waves, and the hook behavior.

## Performance and sizing

See [Performance](performance.md) for measured numbers and minimum cluster
requirements.

## Troubleshooting

See [Troubleshooting](troubleshooting.md) for authentication, validation,
pending changes, stale images, and PVC problems.
