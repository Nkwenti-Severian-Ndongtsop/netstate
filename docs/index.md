<div class="ns-hero" markdown>
<span class="ns-eyebrow">Declarative NetBird reconciliation · v0.7.0</span>

# NetState

Keep your entire NetBird organization in sync with YAML in git: groups, peer
membership, policies, posture checks, networks, DNS, and setup keys. Dashboard
changes become reviewable events instead of silent surprises.

[Get started](getting-started.md){ .md-button .md-button--primary }
[Resource reference](resources/index.md){ .md-button }
</div>

## What you can manage

| Resource | Declared under | What NetState reconciles |
| --- | --- | --- |
| [Groups](resources/groups.md) | `groups:` | Name, description, and peer membership. |
| [Peers](resources/peers.md) | `peers:` | Read-only. NetState never creates or deletes a peer. |
| [Policies](resources/policies.md) | `policies:` | Firewall rules, groups, and posture-check references. |
| [Posture checks](resources/posture-checks.md) | `posture_checks:` | Client, OS, location, network, process, and certificate conditions. |
| [Networks](resources/networks.md) | `networks:` | Address resources and the routers that advertise them. |
| [Nameserver groups](resources/nameserver-groups.md) | `nameserver_groups:` | Primary and match-domain DNS resolvers. |
| [DNS settings](resources/dns-settings.md) | `dns_settings:` | Account-level disabled-management groups. |
| [Setup keys](resources/setup-keys.md) | `setup_keys:` | Enrollment tokens, revocation, and auto-groups. Secrets are never stored. |

## Why NetState

<div class="grid cards" markdown>

- :material-shield-check: **Reviewable drift**

    A change made in the NetBird dashboard is staged as `pending` in a ledger.
    You decide whether to keep it or discard it. Nothing is overwritten
    silently.

- :material-source-branch: **GitOps native**

    Declare your organization in YAML, review it in a pull request, and let
    ArgoCD or CI run a short reconcile Job. No always-on server.

- :material-feather: **Tiny footprint**

    The production image is about 9 MB. The reconcile Job requests 50m CPU and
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
    docker run --rm \
      -e NETBIRD_API_TOKEN \
      -v "$PWD:/config" \
      ghcr.io/nkwenti-severian-ndongtsop/netstate:0.7.0 plan
    ```

    The published image is multi-arch (`linux/amd64`, `linux/arm64`), signed
    with cosign, and carries SBOM/provenance attestations.

=== "Helm"

    ```sh
    kubectl create namespace netstate --dry-run=client -o yaml | kubectl apply -f -

    kubectl -n netstate create secret generic netstate-secrets \
      --from-literal=token="$NETBIRD_API_TOKEN"

    helm upgrade --install netstate \
      oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate \
      --version 0.7.0 \
      --namespace netstate \
      --set existingSecret.name=netstate-secrets
    ```

    Add `--from-literal=discord-webhook="$NETSTATE_DISCORD_WEBHOOK"` to the
    Secret to enable Discord alerts. The
    [Kubernetes guide](deployment/kubernetes.md) covers Secret managers and the
    chart-created Secret alternative.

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

    Complete YAML references for groups, peers, policies, posture checks,
    networks, DNS, and setup keys.

- [CLI reference](cli-reference.md)

    Every command, flag, exit code, and JSON output shape.

- [Kubernetes and Helm](deployment/kubernetes.md)

    Install the chart, configure secrets, review changes, and size the Job.

- [Supply chain](deployment/supply-chain.md)

    Verify multi-arch images and cosign signatures.

- [Troubleshooting](deployment/troubleshooting.md)

    Fix the most common API, configuration, and cluster problems.

</div>

## Production ready

- **Safe by default.** Re-running `apply` is a no-op when everything is in sync.
  Manual policies, networks, DNS, and setup keys are never deleted automatically;
  removal requires an explicit `review --discard`.
- **Explicit review.** `review --keep` adopts a manual change. `review
  --discard` restores the declared state.
- **Typed API errors.** Authentication, validation, conflicts, and rate limits
  are reported with the NetBird error message.
- **Small and static.** The image uses musl and `scratch`. It contains only the
  binary, with no shell and no package manager.
- **Signed supply chain.** Multi-arch images with SBOM/provenance attestations
  and keyless cosign signatures for the image and chart.
- **Tested.** 265 unit, integration, CLI, and end-to-end tests, plus a local CI
  mirror in `scripts/ci-check.sh`.

!!! tip "New to NetState?"
    Start with [Getting started](getting-started.md). It takes about ten
    minutes and ends with a safe, read-only `plan` against your own NetBird
    organization.
