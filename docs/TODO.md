# NetState — What Needs To Be Done

This is the living work list. The authoritative design is
[`argocd-deployment-design.md`](argocd-deployment-design.md) and the decisions
are recorded in [ADRs](adr/README.md).

## Done

- [x] `netstate` CLI: `validate`, `plan`, `apply`, `review`, `history`, `ping`.
- [x] Reconciliation engine: groups, peer membership, policies; reviewable
      `pending` ledger for manual changes.
- [x] NetBird parity: non-empty name rule, duplicate-peer fail-fast, typed API
      errors (401/403/404/409/422/429), idempotent delete-of-missing.
- [x] `RUST_LOG` debug/trace instrumentation; `--json` mode skips the banner so
      machine/Job logs stay clean.
- [x] `scripts/ci-check.sh` local CI mirror; 172 tests green.
- [x] Static, musl, 7.9 MB Docker image (scratch runtime).
- [x] **Discord notifications** for newly-staged pending manual changes
      (`notifications.discord.webhookUrl` + `NETSTATE_DISCORD_WEBHOOK` env;
      notify-once dedup via the ledger's `manual_detected` event). Logs confirm
      every run whether notifications are enabled/configured and when one is
      sent (channel-ready: Discord now, Slack later).
- [x] ArgoCD deployment design approved and recorded as ADRs 0001–0005.
- [x] **Helm chart** (`charts/netstate`) designed and validated: ConfigMap,
      Sync-hook Job, Secret, PVC, optional ServiceAccount; `RUST_LOG` default
      `info` so reconcile logs (incl. notification confirmations) are visible.
- [x] **On-cluster test (local k3s, real NetBird + Discord): all green.** See
      `docs/kubernetes-minimum-resources.md` §6 for the verified checklist and
      benchmarks.

## Next (in order)

1. **Release flow and pipeline.**
   - GitHub Actions to build + push the **Docker image** to GHCR on tag/release.
   - GitHub Actions to **package + publish the Helm chart** (GH Pages index or
     OCI) on release.
   - **GitHub Releases** wiring: changelog, image + chart versioned together.
   - Use **immutable image tags** (unique per release) so `pullPolicy:
     IfNotPresent` is safe — or `Always` while iterating on a fixed tag
     (stale-image lesson, min-resources doc §7).
   - (Consider an ADR for the release pipeline and chart repository choice.)

2. **Test the ArgoCD repo-monitoring flow** (user's local cluster).
   - The chart + reconcile were tested directly via Helm; next is wiring the
     ArgoCD Application to monitor a config repo and drive the Sync-hook Job.

3. **Final documentation pass.**
   - Choose a documentation tool for the site (user wants colors similar to
     **NetBird / NetState** branding).
   - Document everything built so far (CLI, engine, Discord, deployment,
     release flow).

4. **Optional, later.**
   - `--fail-on-pending` as the hard CI gate in the Job args (currently the
     Job runs plain `apply --json`; pending changes alert via Discord instead).
   - Git write-back of the ledger with an `.argocd-ignore`d path (ADR 0002).
   - Kubernetes Operator for continuous drift detection (ADR 0001).
   - Additional notification channels beyond Discord (Slack) (ADR 0003).

## How to verify

```sh
./scripts/ci-check.sh            # mirrors CI: fmt, clippy, test, e2e, audit
cargo test                       # full suite (172 tests at last count)
cargo clippy --all-targets --all-features
cargo fmt -- --check
helm lint charts/netstate        # chart sanity
helm template netstate charts/netstate   # render the manifests
```

Real-API testing (user's personal NetBird cloud token):
`NETBIRD_API_TOKEN=<token>` — use `netstate ping` first, then `plan` (read-only)
before any `apply`. Always clean up any temp resources you create.
