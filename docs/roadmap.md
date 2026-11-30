# Roadmap

NetState is usable today. This page shows what has shipped, what comes next, and
what is deliberately out of scope for now.

## Current release

**v0.7.0** is the current release. It hardens posture-check scope handling and
ships multi-arch, signed images with SBOM/provenance attestations.

## Shipped

### Core

- `validate`, `plan`, `apply`, `review`, `history`, and `ping` commands.
- Groups, peer membership, policies, posture checks, networks, DNS nameserver
  groups, the DNS settings singleton, and setup keys.
- A review ledger that records manual changes and human decisions.
- Dependency validation before any API call.
- Idempotent apply with bounded concurrency.
- Typed API errors for authentication, conflicts, validation, rate limits, and
  missing resources.
- Field-level diff summaries and JSON output.

### Safety and operations

- `RUST_LOG` levels from `error` to `trace`.
- `--json` output for CI.
- `--fail-on-pending` as an optional CI gate.
- A local CI mirror in `scripts/ci-check.sh`.
- Unit, integration, CLI, and end-to-end tests.

### Distribution

- A static musl binary in a ~9 MB `scratch` image, built for `amd64` and `arm64`.
- A Helm chart with a Sync-hook Job, ConfigMap, Secret, PVC, optional
  ServiceAccount, and hardened pod security.
- Discord notifications for new pending manual changes, with deduplication.
- A tag-driven release pipeline that publishes the image and chart to GHCR and
  creates a GitHub Release.
- Multi-architecture images (`linux/amd64`, `linux/arm64`) with SBOM/provenance
  attestations and keyless cosign signatures for the image and chart.
- An automated, commit-driven changelog: every release note and `CHANGELOG.md`
  is generated from the git history with `git-cliff`.
- This documentation site.

## Next

### 1. Documentation site deployment

The MkDocs site builds on every change. Publishing to GitHub Pages needs either
a public repository or a plan that supports Pages for private repositories. When
that is available, set the `PAGES_ENABLED` repository variable to `true`.

### 2. ArgoCD repository monitoring

The chart has been tested directly with Helm. The next step is an ArgoCD
Application that watches a config repository and drives the Sync-hook Job on
every change.

## Later

- **Git write-back for the ledger.** Store `state.json` in git while excluding
  it from ArgoCD syncs, so decisions are versioned without a sync loop.
- **A Kubernetes operator.** Watch a custom resource and reconcile continuously,
  instead of only on config changes.
- **More notification channels.** Slack is the next likely channel.
- **Richer plan output.** A format designed for pull request comments.

## Version history

| Version | Highlights |
| --- | --- |
| `0.7.0` | Posture-check scope enforcement; multi-arch images, signing, SBOM/provenance. |
| `0.6.0` | Setup keys: lifecycle, auto-groups, revocation, secret-safe handling. |
| `0.5.0` | DNS settings singleton: declarative `disabled_management_groups`. |
| `0.4.0` | DNS nameserver groups: resolvers, primary/match-domain routing, review. |
| `0.3.0` | Networks: address resources, routers, and reviewable drift. |
| `0.2.0` | Posture checks, policy posture references, modular per-resource engine, automated changelog. |
| `0.1.1` | TLS advisory fixes, release pipeline, documentation site. |
| `0.1.0` | First public release: groups, peers, policies, ledger, Discord, Helm chart. |

## How to help

- Try the [getting started guide](getting-started.md) and report friction.
- Open an issue with a clear reproduction and the `RUST_LOG=debug` output.
- Suggest a resource or workflow that would make NetState more useful for
  your team.
