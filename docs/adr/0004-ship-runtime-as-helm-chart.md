# ADR 0004 — Ship the runtime as a Helm chart

- **Status:** Accepted
- **Date:** 2026-10-13
- **Revises:** an earlier draft of this ADR said "plain Kubernetes manifests,
  no Helm chart". That position was reversed before anything shipped: the
  runtime is packaged as a **Helm chart** so the user can install it on their
  local cluster and manage it through ArgoCD by monitoring a git repo.

## Context

Where should the Kubernetes runtime for `netstate` live, and how should it be
packaged?

The runtime pieces are: the declared NetBird state (`server.yaml`), the tool
config, the Sync-hook Job, the Secret (NetBird token + Discord webhook), and
the PVC for the state ledger. Two packaging options were considered:

1. **Plain Kubernetes manifests** in a git repo that ArgoCD watches.
2. **A Helm chart** that the user installs (standalone `helm install`, or via
   an ArgoCD Application that renders a Helm chart from a repo).

## Decision

Package the runtime as a **Helm chart** (`charts/netstate`). The chart owns
the ConfigMap, the Sync-hook Job, the Secret, the PVC, and an optional
ServiceAccount, with everything parameterized through `values.yaml`.

Rationale:

- The user wants to run this on their **local cluster** and test the ArgoCD
  flow of **monitoring a repo**. A Helm chart gives a clean, repeatable install
  (`helm install` / `helm template`) and is the natural unit to version and
  publish later in the release pipeline.
- ArgoCD renders Helm charts natively: the chart can live in the watched repo,
  or be published to a Helm repository / OCI registry.
- Secrets and PVC sizing are install-time concerns, which is exactly what
  Helm values are for.
- The obsolete CronJob chart that predates the ArgoCD design stays deleted;
  this chart implements the **Sync-hook Job** architecture (ADR 0001), not a
  CronJob.

## Consequences

- **Positive**
  - Repeatable installs and upgrades on any cluster (`helm upgrade`).
  - One artifact to version, test, publish, and roll back.
  - Values provide sensible defaults; secrets come from values or an existing
    Secret.
- **Negative / trade-offs**
  - Slightly more indirection than editing a flat manifest: chart template +
    values instead of YAML in the repo.
  - Chart tooling (`helm`) becomes a build/dependency of the deploy path.
- **Follow-up (next step):** design and validate the chart, then test the
  ArgoCD repo-monitoring flow against the local cluster.
