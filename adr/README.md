# Architecture Decision Records (ADRs)

This directory records the significant architecture decisions for NetState.
Each ADR captures the context, the decision, and its consequences, so that
future sessions and contributors can reconstruct *why* the system is built
the way it is, without re-deriving it from the code.

A decision becomes "Accepted" when it is agreed and the work that implements
it is underway or done. Decisions are never silently revised: if a decision is
superseded, a new ADR supersedes it and the old one is marked "Superseded".

| ID | Decision | Status |
|----|----------|--------|
| [0001](0001-argocd-sync-hook-job.md) | Run reconciliation as an ArgoCD Sync-hook Job (event-driven), not a CronJob | Accepted |
| [0002](0002-state-ledger-on-pvc.md) | Keep the state ledger on a PersistentVolumeClaim, not git write-back | Accepted |
| [0003](0003-discord-webhook-notifications.md) | Alert on new pending manual changes via a Discord webhook | Accepted |
| [0004](0004-ship-runtime-as-helm-chart.md) | Ship the runtime as a Helm chart (revised: originally plain manifests) | Accepted |
| [0005](0005-sync-trigger-polling-first.md) | Trigger syncs by polling first; add Git webhooks later for near-realtime | Accepted |
| [0006](0006-release-pipeline-ghcr.md) | Publish the image and Helm chart to GHCR on a version tag | Accepted |

## How to read these

Each ADR is self-contained. The [deployment design](../docs/internal/argocd-deployment-design.md)
is the living design document that ADR 0001-0005 distill; if the two ever
disagree, the ADRs record the decision and the design doc records the detail.

## What's not an ADR

- The **Discord message format** and the **webhook URL resolution order** are
  implementation details, covered in the config reference and ADR 0003.
- Day-to-day tasks live in [TODO.md](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/blob/main/docs/internal/TODO.md).
