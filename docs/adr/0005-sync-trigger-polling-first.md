# ADR 0005 — Trigger syncs by polling first; add Git webhooks later

- **Status:** Accepted
- **Date:** 2026-10-13

## Context

Reconciliation runs as an ArgoCD Sync-hook Job (ADR 0001). ArgoCD decides
*when* to sync. The requirement is "near-realtime" — config change → reconcile
in seconds, not minutes.

ArgoCD offers two mechanisms to detect repo changes:

1. **Polling** (default): ArgoCD re-fetches the git repo every ~3 minutes.
2. **Webhooks**: GitHub/GitLab push a notification to ArgoCD, triggering a
   sync within seconds.

## Decision

Ship v1.0.0 with **polling** (the ArgoCD default, ~3 minutes) and configure a
**Git webhook** as an opt-in follow-up when near-realtime latency matters.

Polling is the default because it requires no extra infrastructure, no exposed
ArgoCD endpoint, and no webhook secret management. A 3-minute worst-case
latency is acceptable for reconciling declarative NetBird state — the system is
correct under polling, just not realtime.

## Consequences

- **Positive**
  - Zero setup beyond the Application manifest; works behind firewalls.
  - Correct and predictable behavior.
- **Negative / trade-offs**
  - Worst-case ~3 minutes between a merged config change and the reconcile run.
- **Follow-up:** configure the GitHub/GitLab → ArgoCD webhook (server-side
  secret + `argocd-cm` notification config) for near-realtime syncs. This is
  the single biggest lever for the "fast and near-realtime" requirement.
