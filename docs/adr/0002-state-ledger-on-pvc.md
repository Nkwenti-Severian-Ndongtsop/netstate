# ADR 0002 — Keep the state ledger on a PersistentVolumeClaim

- **Status:** Accepted
- **Date:** 2026-10-13

## Context

NetState keeps a state ledger (`state.json`) recording, per resource, its
origin, decision, and full history. This ledger is the durable record that
drives `plan` / `review` / `apply` and the "notify only once" dedup for manual
changes. In the Kubernetes deployment the Job is **ephemeral**, so the ledger
must live somewhere that survives across runs.

Two candidates:

1. **PersistentVolumeClaim (PVC)** mounted at `/state`.
2. **Git write-back**: the Job commits `state.json` back to the config repo
   after each run, so the ledger is versioned in git.

## Decision

Use a **PVC mounted at `/state`** for v1.0.0. The `netstate.config.json` in the
ConfigMap sets `"stateFile": "/state/state.json"`.

Git write-back was rejected for v1.0.0 because committing the ledger back into
the repo ArgoCD watches would **re-trigger a sync** — a feedback loop. It would
work only with an `.argocd-ignore`d ledger path (a separate directory or an
ignore pattern), which adds complexity and risks an endless-loop misconfig.

## Consequences

- **Positive**
  - Simple, reliable, no git loop; the Job is stateless otherwise.
  - The ledger survives Job restarts and re-runs.
- **Negative / trade-offs**
  - The ledger is **not** versioned in git, so `state.json` history is not
    reviewable in the repo. The `netstate history` command reads the ledger for
    auditability instead.
  - The PVC is per-cluster; it does not move with the repo.
- **Follow-up (not v1.0.0):** git write-back with an excluded ledger path, if
  versioned ledger history is ever required.
