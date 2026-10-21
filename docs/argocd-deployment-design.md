# NetState Kubernetes Deployment — Design (ArgoCD, event-driven)

> **Status: DESIGN — for review. Not implemented, not committed.**
>
> This document replaces the earlier CronJob idea. A CronJob is the wrong
> solution for this problem: it reconciles on a fixed schedule regardless of
> whether anything changed, and it can never be "near-realtime." This design
> makes netstate **event-driven** — reconciliation is triggered by a change to
> the config, and it is fast and near-realtime because it rides on ArgoCD's
> existing change detection.

> **Revision (2026-10-13):** the packaging decision in §10 was reversed — the
> runtime is now shipped as a **Helm chart** (`charts/netstate`), not plain
> manifests. See [ADR 0004](adr/0004-ship-runtime-as-helm-chart.md).

---

## 1. Requirements

1. **Event-driven, not scheduled.** Reconciliation runs when the netstate
   config changes — not on a timer.
2. **Near-realtime.** Config change → reconcile should be seconds, not minutes.
3. **ArgoCD-native.** ArgoCD is the recommended GitOps tool; we leverage it
   rather than fighting it.
4. **Production-ready.** Secure by default, observable, and a clean manual-
   change review workflow.
5. **Reuses the existing `netstate` CLI as-is.** No new binary, no operator
   framework required for v1.0.0.

---

## 2. Why not a CronJob

| Concern | CronJob | This design |
|---|---|---|
| Trigger | Fixed schedule (`*/15 * * * *`) | Config change (webhook/poll) |
| Latency | Up to the cron interval | Seconds (webhook) |
| Wasted runs | Runs even when nothing changed | Runs only on change |
| "Near-realtime" | No | Yes |
| Drift detection | Only at the tick | On every config change |

A CronJob also can't react to a config change *immediately* — it waits for the
next tick. ArgoCD already watches the repo; we should use that signal.

---

## 3. Recommended architecture: ArgoCD Sync-Hook Job

The core idea: **the netstate config lives in a git repo that an ArgoCD
Application manages. The config is a ConfigMap. A Sync-hook Job runs
`netstate apply` every time ArgoCD syncs — i.e. every time the config
changes.**

```mermaid
flowchart LR
    subgraph Git["Config repo (git)"]
        CFG["netstate-config.yaml<br/>(ConfigMap: server.yaml + tool config)"]
        JOB["reconcile-job.yaml<br/>(Sync-hook Job)"]
        SEC["netbird-token.yaml<br/>(Secret)"]
        PVC["state-pvc.yaml<br/>(PersistentVolumeClaim)"]
    end

    subgraph ArgoCD["ArgoCD"]
        APP["Application<br/>(watches repo, webhook/poll)"]
    end

    subgraph K8s["Kubernetes cluster"]
        CM["ConfigMap<br/>netstate-config"]
        HOOK["Sync-hook Job<br/>netstate apply"]
        PV["PVC<br/>state.json ledger"]
        TOK["Secret<br/>NETBIRD_API_TOKEN"]
    end

    NB["NetBird API"]

    Git -->|"change detected<br/>(webhook = near-instant)"| ArgoCD
    ArgoCD -->|"sync"| K8s
    CM --> HOOK
    TOK --> HOOK
    PV --> HOOK
    HOOK -->|"apply / reconcile"| NB
```

### 3.1 How the trigger works

1. A developer edits `server.yaml` (groups/peers/policies) in the config repo
   and opens a PR.
2. The PR is reviewed and merged to `main`.
3. **ArgoCD detects the change** — near-instantly via a GitHub/GitLab webhook,
   or within ~3 minutes via polling.
4. ArgoCD **syncs** the Application:
   - updates the `netstate-config` ConfigMap,
   - runs the **Sync-hook Job**, which executes `netstate apply`.
5. The Job reconciles NetBird to the new config.

Because the hook Job is idempotent and fast, running it on every sync is safe.

### 3.2 Repo layout (managed by ArgoCD)

```
netstate/                     # ArgoCD Application path
  netstate-config.yaml        # ConfigMap: server.yaml + netstate.config.json
  reconcile-job.yaml          # Sync-hook Job (runs netstate apply)
  netbird-token.yaml          # Secret (or reference an existing one)
  state-pvc.yaml              # PVC for the state ledger
  kustomization.yaml          # optional, if using kustomize
```

### 3.3 Key manifests (sketch)

**ConfigMap** — the declared NetBird state:

```yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: netstate-config
data:
  server.yaml: |
    groups:
      - name: admins
        peers: [alice, bob]
    peers:
      - name: alice
      - name: bob
    policies:
      - name: allow-ssh
        rules:
          - name: ssh
            action: accept
            protocol: tcp
            ports: ["22"]
            sources: [admins]
            destinations: [admins]
  netstate.config.json: |
    {
      "resources": ["group", "policy"],
      "manualChanges": { "mode": "review" },
      "stateFile": "/state/state.json"
    }
```

**Sync-hook Job** — runs reconciliation on every sync:

```yaml
apiVersion: batch/v1
kind: Job
metadata:
  name: netstate-reconcile
  annotations:
    argocd.argoproj.io/hook: Sync
    argocd.argoproj.io/hook-delete-policy: HookSucceeded
spec:
  template:
    spec:
      restartPolicy: Never
      containers:
        - name: netstate
          image: ghcr.io/org/netstate:1.0.0
          args: ["apply", "--fail-on-pending"]
          env:
            - name: NETBIRD_API_TOKEN
              valueFrom:
                secretKeyRef: { name: netbird-token, key: token }
          volumeMounts:
            - { name: config, mountPath: /config }
            - { name: state,  mountPath: /state }
      volumes:
        - name: config
          configMap: { name: netstate-config }
        - name: state
          persistentVolumeClaim: { claimName: netstate-state }
```

**ArgoCD Application**:

```yaml
apiVersion: argoproj.io/v1alpha1
kind: Application
metadata:
  name: netstate
spec:
  destination:
    namespace: netstate
    server: https://kubernetes.default.svc
  source:
    repoURL: https://github.com/org/netstate-config
    path: netstate
    targetRevision: main
  syncPolicy:
    automated:
      prune: true
      selfHeal: true
    syncOptions:
      - CreateNamespace=true
```

### 3.4 Sync ordering

Use `argocd.argoproj.io/sync-wave` to guarantee the ConfigMap is applied before
the hook Job reads it:

- ConfigMap → `sync-wave: "0"`
- Sync-hook Job → `sync-wave: "1"`

### 3.5 Manual-change review workflow

When someone edits NetBird through the dashboard, netstate detects it and
stages a `pending` decision in the ledger instead of overwriting it.

- With `--fail-on-pending`, the hook Job **fails** → ArgoCD sync **fails** →
  the team is alerted. This is the CI gate, now as a GitOps signal.
- To resolve, run a one-off review Job:

  ```sh
  kubectl create job --from=cronjob/... netstate-review   # (no cronjob — see below)
  kubectl exec -it <pod> -- netstate review --keep <name>
  ```

  Because there is no CronJob, the review is triggered manually or via a
  separate `review` Job manifest (a `Sync` hook that runs `netstate review`
  is not appropriate — review is a human decision, not an automated sync step).

> **Open question (see §9):** should `--fail-on-pending` be the default? It
> makes the app "red" until a human reviews, which is the point of surfacing
> manual changes — but it also means a pending change blocks all future syncs
> of the app. We can make this a configurable flag.

---

## 4. State management (the ledger)

`state.json` is the durable record of manual-change decisions. It must survive
across runs.

| Option | How | Pros | Cons |
|---|---|---|---|
| **PVC (recommended)** | A `PersistentVolumeClaim` mounted at `/state` | Simple, reliable, no git loop | Ledger not in git |
| **git-write-back** | Commit `state.json` back to the repo after each run | Ledger is versioned in git | **Causes an ArgoCD re-sync loop** unless the path is excluded from the Application |

**Recommendation: PVC for v1.0.0.** git-write-back is possible but requires
excluding the ledger path from the ArgoCD Application (e.g. a separate
directory or `.argocd-ignore`) to avoid a feedback loop — worth a follow-up,
not v1.0.0.

---

## 5. Alternative: a Kubernetes Operator (CRD)

A more "professional" but heavier option: a controller that watches a
`NetBirdConfig` custom resource and reconciles NetBird continuously.

```mermaid
flowchart LR
    subgraph K8s["Kubernetes"]
        CRD["NetBirdConfig CRD"]
        OP["netstate-operator<br/>(controller)"]
    end
    Git -->|"ArgoCD syncs CR"| CRD
    CRD -->|"watch/event"| OP
    OP -->|"reconcile"| NB["NetBird API"]
```

| | Sync-hook Job (v1.0.0) | Operator |
|---|---|---|
| New code | None (reuses CLI) | Operator framework (kube-rs/controller-runtime) |
| Trigger | Config change (via ArgoCD) | CR change + continuous drift loop |
| Drift detection | On config change only | Continuous (self-healing) |
| Complexity | Low | High |
| Time to ship | Days | Weeks |

**Recommendation:** ship the **Sync-hook Job** for v1.0.0 (fast, ArgoCD-native,
zero new code). Consider an **operator** later if you need continuous drift
detection beyond config changes.

---

## 6. Security

- Run as non-root (image UID `10001`), `readOnlyRootFilesystem: true`, drop
  all capabilities, `seccompProfile: RuntimeDefault`.
- `NETBIRD_API_TOKEN` from a `Secret` (never in the ConfigMap or git).
- Minimal RBAC: the hook Job needs no cluster permissions (it only calls the
  NetBird API); a ServiceAccount is only needed if git-write-back is used.
- The ConfigMap holds no secrets (only the declared NetBird state).

---

## 7. Observability

- **Logs**: `netstate apply` emits the banner and a human-readable summary; add
  `--json` for a structured document. `RUST_LOG`
  controls verbosity (`debug`/`trace` for diagnosis).
- **Sync status**: ArgoCD surfaces sync success/failure in the UI and via
  notifications (Slack/webhook) — the `--fail-on-pending` failure is visible
  here.
- **Metrics**: (future) a Prometheus counter of reconcile runs/outcomes.

---

## 8. Near-realtime: webhooks

ArgoCD polls git every ~3 minutes by default. For **near-realtime**, configure
a **webhook** from GitHub/GitLab to ArgoCD so a push to `main` triggers an
immediate sync. This is the single biggest lever for the "fast and near
realtime" requirement.

---

## 9. Decisions (reviewed)

| # | Question | Decision |
|---|----------|----------|
| 1 | `--fail-on-pending` default? | **Optional, not default.** Manual changes are surfaced by a **Discord webhook notification** (review mode). `--fail-on-pending` remains available as a CI gate. |
| 2 | State: PVC or git-write-back? | **PVC** for v1.0.0. |
| 3 | Webhook or polling? | **Polling** (ArgoCD default ~3 min). |
| 4 | Operator now or later? | **Later.** Sync-hook Job for v1.0.0. |
| 5 | Config repo location / Helm? | **Single repo (A), plain manifests, no Helm chart** — see §10. |

### 9.1 Discord notification (new netstate feature)

When netstate detects a **new** pending manual change (in `review` mode), it
sends a message to a **Discord webhook**. This is the alerting mechanism that
replaces "fail the sync" as the default.

- Supported: **Discord only** for now (a webhook URL).
- Configurable in the tool config (`netstate.config.json`), e.g.:

  ```json
  {
    "manualChanges": { "mode": "review" },
    "notifications": {
      "discord": { "webhookUrl": "https://discord.com/api/webhooks/..." }
    }
  }
  ```

- Behavior: on `apply` (and optionally `plan`), if a manual change is newly
  staged as `pending`, post a concise message (resource kind/name, what
  changed, and how to review). Only notify on **new** pending changes, not on
  every run (avoid spam).
- The webhook URL is a secret — read from the tool config or an env var
  (`NETSTATE_DISCORD_WEBHOOK`), never committed.
- **To be tested against the user's personal Discord server.**

---

## 10. Config repo location & Helm (decided)

**Decision: (A) Single repo, plain manifests, no Helm chart for the runtime.**

One repo holds everything ArgoCD watches: the ConfigMap (`server.yaml`), the
Sync-hook Job, the Secret, the PVC, and the ArgoCD Application. Edit
`server.yaml` → PR → merge → ArgoCD syncs → job runs. The config is a plain
ConfigMap in the repo (not a Helm value), which is the most ArgoCD-idiomatic
and simplest setup.

The CronJob chart scaffolded earlier is obsolete and will be removed.

---

## 11. What this means for the deliverable

The v1.0.0 deliverable is a set of **plain Kubernetes manifests** (ConfigMap,
Sync-hook Job, Secret, PVC) plus an **ArgoCD Application** manifest, living in
a git repo ArgoCD watches. No CronJob, no Helm chart for the runtime. The
netstate binary gains **Discord webhook notification** support.
