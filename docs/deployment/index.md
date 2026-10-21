# Deployment overview

NetState runs anywhere a container or a static binary can run. Most teams use
the Helm chart, because it packages the Kubernetes resources, the security
settings, and the ArgoCD integration.

## Three ways to run it

| Option | Best for | Guide |
| --- | --- | --- |
| Helm chart | Kubernetes and ArgoCD | [Kubernetes and Helm](kubernetes.md) |
| Container | A scheduled CI job or a one-off run | [Getting started](../getting-started.md) |
| Static binary | A laptop, a server, or a custom scheduler | [Getting started](../getting-started.md) |

## How the chart works

The chart does not run a long-lived server. It creates a short-lived Job that
runs `netstate apply`, reconciles NetBird, and exits.

```mermaid
flowchart TB
    subgraph Git["Config repo"]
        S["server.yaml"]
    end
    subgraph Argo["ArgoCD or CI"]
        A["Application or pipeline"]
    end
    subgraph K8s["Kubernetes"]
        CM["ConfigMap"]
        SEC["Secret"]
        PVC[("PVC")]
        J["Sync-hook Job"]
    end
    NB["NetBird API"]
    D["Discord"]

    S --> A
    A --> CM
    CM --> J
    SEC --> J
    PVC <--> J
    J --> NB
    J -.-> D
```

The chart creates:

| Resource | Purpose |
| --- | --- |
| `ConfigMap` | `server.yaml` and `netstate.config.json`. |
| `Secret` | The NetBird token and an optional Discord webhook. |
| `PersistentVolumeClaim` | The review ledger, `state.json`. |
| `ServiceAccount` | Optional. NetState needs no Kubernetes permissions. |
| `Job` | The reconcile workload. |

## What you configure

- **Declared state.** Put it in `serverConfig` or in a ConfigMap you manage
  yourself.
- **Credentials.** Use an existing Secret or let the chart create one.
- **Review behavior.** Keep the default `review` mode, or switch to `reject`.
- **Scheduling.** Run it from ArgoCD, a CI pipeline, or a Kubernetes CronJob you
  manage yourself.

## Next steps

- [Kubernetes and Helm](kubernetes.md): install and configure the chart.
- [ArgoCD](argocd.md): wire the chart into a GitOps flow.
- [Notifications](notifications.md): alert Discord about new manual changes.
- [Performance](performance.md): understand the small resource footprint.
- [Troubleshooting](troubleshooting.md): fix common problems.
