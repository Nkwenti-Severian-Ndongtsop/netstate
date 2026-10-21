# NetState

![NetState](images/banner.png)

**Declarative, GitOps-style reconciliation for [NetBird](https://netbird.io).**

NetState keeps your NetBird **groups**, **peer membership**, and **access
policies** in sync with YAML checked into git — and treats changes made in the
dashboard as **reviewable events** instead of silently overwriting them.

[Get started](getting-started.md){ .md-button .md-button--primary }
[Deploy with Helm](kubernetes.md){ .md-button }

## Why NetState

- **Declarative.** Groups, peer membership, and policies live in YAML, reviewed
  through pull requests like any other infrastructure.
- **Reviewable drift.** A dashboard change is staged as `pending` in a ledger,
  not clobbered. You explicitly `keep` (adopt) or `discard` (revert) it.
- **GitOps-native.** Runs as an ArgoCD **Sync-hook Job**: a config change (or a
  periodic poll) triggers a few-second reconcile, then the pod disappears.
- **Tiny.** A 7.93 MB static image, a 50m/32Mi request, and no idle cost.
- **Safe by default.** Policies are never auto-deleted; re-running `apply` is a
  no-op when everything is in sync.

## How it works

```mermaid
flowchart LR
    G["server.yaml<br/>(git repo)"] -->|ArgoCD sync| CM["ConfigMap"]
    CM --> J["reconcile Job<br/>netstate apply"]
    J -->|read/write| NB[("NetBird API")]
    J <-->|decisions| PVC[("PVC<br/>state.json")]
    J -.->|new pending change| D["Discord webhook"]
```

1. You declare the desired state in `server.yaml`.
2. ArgoCD notices the change and syncs the Application.
3. A short-lived **Job** runs `netstate apply --json`.
4. The Job reconciles NetBird, records decisions in `state.json` on a PVC, and
   alerts Discord when a **new** manual change needs review.

## Quick start

```sh
git clone https://github.com/Nkwenti-Severian-Ndongtsop/netstate.git
cd netstate
cargo build --release
export PATH="$PWD/target/release:$PATH"

export NETBIRD_API_TOKEN=<token>
netstate ping
netstate validate examples/valid.yaml
netstate plan examples/valid.yaml     # read-only
netstate apply examples/valid.yaml
```

Prefer containers? Build the production image from the repo's `Dockerfile`:

```sh
docker build -t ghcr.io/nkwenti-severian-ndongtsop/netstate:0.1.0 .
```

## Documentation map

| I want to… | Read |
| --- | --- |
| Install and run my first reconcile | [Getting started](getting-started.md) |
| Understand declared vs live and the ledger | [Concepts](concepts.md) |
| Write `server.yaml` / `netstate.config.json` | [Config reference](config-reference.md) |
| Look up a command, flag, or exit code | [CLI reference](cli-reference.md) |
| Run it on Kubernetes with Helm | [Kubernetes & Helm](kubernetes.md) |
| Publish an image + chart release | [Releasing](releasing.md) |
| Get Discord alerts for manual changes | [Notifications](notifications.md) |
| Understand the engine internals | [Architecture](architecture.md) |
| See the deployment decisions | [ADRs](adr/README.md) |
| Check resource requirements | [Minimum resources](kubernetes-minimum-resources.md) |
