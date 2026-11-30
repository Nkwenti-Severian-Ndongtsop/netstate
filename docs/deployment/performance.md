# Performance and sizing

NetState is small. It runs as a short-lived Job, does its work, and exits. There
is no always-on server and no idle cost.

The numbers below were measured on a single-node k3s cluster against a real
NetBird organization.

## Cluster requirements

| Resource | Measured on the test node | Comfortable minimum |
| --- | --- | --- |
| CPU | 8 shared cores | 1 vCPU |
| Memory | 22 GiB shared | 512 MiB to 1 GiB for the cluster |
| Ephemeral disk | about 48 GiB | about 2 GiB for the image and logs |
| Persistent storage | `local-path` | 200 MiB PVC for the ledger |
| Kubernetes | v1.36.5+k3s1 | 1.21 or newer |
| Container runtime | containerd | any |

The only persistent state is the small `state.json` ledger. It is a few KB per
resource.

## Image size

| Item | Value |
| --- | --- |
| Image | about 9 MB |
| Base | `scratch`, with no shell, no CA bundle, and no glibc |
| Binary | about 5.1 MB, static and stripped |
| First pull | about 194 ms from a local registry |

The image contains only the `netstate` binary. The binary uses rustls, which
embeds its own root certificates, so no system CA bundle is needed.

## Pod resources

Chart defaults:

| | Request | Limit |
| --- | --- | --- |
| CPU | 50m | 500m |
| Memory | 32Mi | 128Mi |

Measured usage for a full `plan` against the live organization:

| Metric | Measured |
| --- | --- |
| Wall time | 1.23 s |
| Peak memory | about 4.5 MiB |
| CPU used | 0.06 s (user plus system) |
| Whole Job, pod start to finish | 4 to 10 s, depending on image pull |

The 32 MiB request leaves about 7x headroom. The defaults are already small, and
you can lower them further if your cluster is tight.

## Storage

| Item | Value |
| --- | --- |
| PVC | `netstate-state` |
| Size | 200 MiB by default |
| Access mode | `ReadWriteOnce` |
| Storage class | `local-path` on k3s, or any standard class |
| Content | `state.json`, with origin, decision, and history per resource |
| Ownership | `fsGroup: 10001`, so the non-root process can write |

The ledger is tiny. Even thousands of resources stay well under 200 MiB. The
size is a floor, not a usage target.

## Secrets

| Secret | Key | Source |
| --- | --- | --- |
| NetBird API token | `token` | `secret.netbirdToken` or `existingSecret` |
| Discord webhook, optional | `discord-webhook` | `secret.discordWebhook` or `existingSecret` |

Never commit real values. Pass them at install time or use a secret manager.

## Verified behavior

| Check | Result |
| --- | --- |
| Chart installs with Helm | Passed |
| Image built from the repo `Dockerfile` | about 9 MB, musl and `scratch` |
| Multi-arch image | `linux/amd64` and `linux/arm64` |
| Sync-hook Job runs `apply` | Passed |
| PVC keeps the ledger across runs | Passed |
| Discord notification is sent | Passed |
| Re-run does not duplicate the alert | Passed |
| `--json` output stays clean | Passed when `job.extraArgs` includes `--json` |

Example notification log lines:

```text
INFO notifications enabled via Discord; posting new pending manual changes count=5
INFO Discord webhook notification delivered
INFO notification sent on Discord for new pending manual changes count=5
```

## Image tags and pull policy

A reused tag plus `pullPolicy: IfNotPresent` can serve a stale image. This
happened during testing on k3s.

Use one of these:

- **Immutable tags per release**, such as `0.7.0`, so `IfNotPresent` is safe.
- **`pullPolicy: Always`** while iterating on a fixed tag.

The release pipeline publishes one immutable tag per version. Prefer it.

## Cost of reconciliation

- **Trigger:** an ArgoCD sync, a CI job, or any scheduler you choose.
- **Runtime:** a pod exists for a few seconds per run.
- **Idle cost:** none. There is no Deployment and no always-on pod.
- **Storage cost:** one small PVC per installation.
