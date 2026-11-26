<div class="ns-hero" markdown>
<span class="ns-eyebrow">Declarative NetBird reconciliation</span>

# NetState

Keep your NetBird groups, peer membership, access policies, and posture checks
in sync with YAML in git. Dashboard changes become reviewable events instead of
silent surprises.

[Get started](getting-started.md){ .md-button .md-button--primary }
[Deploy with Helm](deployment/kubernetes.md){ .md-button }
</div>

## Why NetState

<div class="grid cards" markdown>

- :material-shield-check: **Reviewable drift**

    A change made in the NetBird dashboard is staged as `pending` in a ledger.
    You decide whether to keep it or discard it. Nothing is overwritten
    silently.

- :material-source-branch: **GitOps native**

    Declare groups, peers, and policies in YAML, review them in a pull request,
    and let ArgoCD or CI run a short reconcile Job. No always-on server.

- :material-feather: **Tiny footprint**

    The production image is 7.93 MB. The reconcile Job requests 50m CPU and
    32 MiB of memory, runs for a few seconds, and then disappears.

- :material-bell-ring: **Useful alerts**

    When a new manual change appears, NetState can post a Discord message with
    the resource name, what changed, and how to review it.

</div>

## How it works

```mermaid
flowchart LR
    G["server.yaml<br/>in git"] -->|pull request| A["ArgoCD or CI"]
    A -->|sync| J["reconcile Job<br/>netstate apply"]
    J -->|read and write| N[("NetBird API")]
    J <-->|decisions| L[("PVC<br/>state.json")]
    J -.->|new pending change| D["Discord"]
```

1. You describe the desired state in `server.yaml`.
2. ArgoCD notices the change, or CI runs on a schedule or pull request.
3. A short-lived Job runs `netstate apply`.
4. NetState reconciles NetBird, records decisions in `state.json`, and alerts
   Discord when a new manual change needs a human decision.

## Quick start

=== "Binary"

    ```sh
    git clone https://github.com/Nkwenti-Severian-Ndongtsop/netstate.git
    cd netstate
    cargo build --release
    export PATH="$PWD/target/release:$PATH"

    export NETBIRD_API_TOKEN=<token>
    netstate ping
    netstate validate examples/valid.yaml
    netstate plan examples/valid.yaml
    netstate apply examples/valid.yaml
    ```

=== "Docker"

    ```sh
    docker build -t netstate:local .
    docker run --rm \
      -e NETBIRD_API_TOKEN \
      -v "$PWD:/config" \
      netstate:local plan
    ```

=== "Helm"

    ```sh
    helm upgrade --install netstate \
      oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate \
      --version 0.2.0 \
      --namespace netstate --create-namespace \
      --set existingSecret.name=netstate-secrets
    ```

## Documentation map

<div class="grid cards" markdown>

- [Getting started](getting-started.md)

    Install NetState, write your first files, and run a safe reconcile.

- [Concepts](concepts.md)

    Learn how declared state, live state, drift, and the review ledger fit
    together.

- [Configuration](configuration/index.md)

    Understand the server config and the tool config, including every field.

- [Resource reference](resources/index.md)

    Complete YAML references for groups, peers, and policies.

- [CLI reference](cli-reference.md)

    Every command, flag, exit code, and JSON output shape.

- [Kubernetes and Helm](deployment/kubernetes.md)

    Install the chart, configure secrets, review changes, and size the Job.

- [Troubleshooting](deployment/troubleshooting.md)

    Fix the most common API, configuration, and cluster problems.

- [Releasing](deployment/releasing.md)

    How the image and chart are published to GitHub Container Registry.

</div>

## Production ready

- **Safe by default.** Policies are never deleted automatically. Re-running
  `apply` is a no-op when everything is in sync.
- **Explicit review.** `review --keep` adopts a manual change. `review
  --discard` restores the declared state.
- **Typed API errors.** Authentication, validation, conflicts, and rate limits
  are reported with the NetBird error message.
- **Small and static.** The image uses musl and `scratch`. It contains only the
  binary, with no shell and no package manager.
- **Tested.** The project has unit, integration, CLI, and end-to-end tests, plus
  a local CI mirror in `scripts/ci-check.sh`.

!!! tip "New to NetState?"
    Start with [Getting started](getting-started.md). It takes about ten
    minutes and ends with a safe, read-only `plan` against your own NetBird
    organization.
