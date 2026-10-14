# ADR 0001 — Run reconciliation as an ArgoCD Sync-hook Job, not a CronJob

- **Status:** Accepted
- **Date:** 2026-10-13
- **Supersedes:** (none — replaces the earlier CronJob proposal, which was
  never implemented)

## Context

NetState reconciles a NetBird organization against declarative YAML checked
into git. The deployment question is: *how and when does `netstate apply` run
in production?*

The first instinct was a Kubernetes **CronJob** on a fixed schedule (e.g.
`*/15 * * * *`). That has structural problems:

- It reconciles on a timer regardless of whether anything changed — wasted runs
  and no way to be "near-realtime".
- Latency is bounded by the cron interval, never by the change itself.
- It duplicates change detection that the GitOps tool already does.

ArgoCD is the chosen GitOps tool and already watches the config repo. It has a
built-in mechanism — **Sync hooks** — to run a Job as part of every sync.

## Decision

Deploy `netstate apply` as an **ArgoCD Sync-hook Job**. The netstate config is
a **ConfigMap** managed by an ArgoCD Application; whenever ArgoCD syncs the
Application (i.e. whenever the config changes), it runs the Sync-hook Job,
which executes `netstate apply --json`.

- Reconciliation is **event-driven**: it happens on config change, not on a
  timer.
- It is **ArgoCD-native**: no new scheduler, no CronJob, no webhook receiver
  inside NetState.
- The hook Job is **idempotent and fast**, so running it on every sync is safe.
- `--fail-on-pending` remains available as an optional CI gate, but is not the
  default (see ADR 0003).

## Consequences

- **Positive**
  - Near-realtime reconciliation on config change (seconds with a Git webhook,
    ~3 minutes with polling — see ADR 0005).
  - Zero new runtime code: the existing `netstate` CLI is reused as-is.
  - ArgoCD's UI surfaces sync success/failure, including hook Job failures.
- **Negative / trade-offs**
  - Reconciliation only runs when the Application is synced — drift caused by
    *live* NetBird changes is only re-detected on the next config-driven sync
    (acceptable: those changes are surfaced as `pending` review items, and a
    self-healing **operator** is the follow-up, not v1.0.0).
  - A pending manual change blocks future syncs only when `--fail-on-pending`
    is used (opt-in, per ADR 0003).

## Alternatives considered

- **CronJob** — rejected (above).
- **Kubernetes Operator (CRD + controller)** — deferred to a follow-up. It
  would give continuous drift detection and self-healing, but adds a controller
  framework and weeks of work. v1.0.0 ships the Sync-hook Job.
