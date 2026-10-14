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
- [x] `RUST_LOG` debug/trace instrumentation.
- [x] `scripts/ci-check.sh` local CI mirror; 172 tests green.
- [x] Static, musl, 7.9 MB Docker image (scratch runtime).
- [x] **Discord notifications** for newly-staged pending manual changes
      (`notifications.discord.webhookUrl` + `NETSTATE_DISCORD_WEBHOOK` env;
      notify-once dedup via the ledger's `manual_detected` event).
- [x] ArgoCD deployment design approved and recorded as ADRs 0001–0005.
- [x] **Helm chart** (`charts/netstate`) designed and validated: ConfigMap,
      Sync-hook Job, Secret, PVC, optional ServiceAccount; `helm lint` and
      `helm template` clean across all value branches (ADR 0004).

## Next (in order)

1. **Test the Helm chart + ArgoCD on the user's local cluster.**
   - Test the ArgoCD setup of **monitoring a repo** (the config repo, or this
     repo's chart) against the local cluster.
   - Build/push the netstate image to a registry the cluster can pull
     (`ghcr.io/nkwenti-severian-ndongtsop/netstate`) or a local registry.
   - `helm install netstate charts/netstate` with a real `secret.netbirdToken`;
     confirm the Sync-hook Job runs `netstate apply` and the PVC persists
     `state.json` across runs.
   - Test the Discord notification once (user's personal server webhook).
   - Push the completed work (currently uncommitted) once tests pass.

2. **Release flow and pipeline.**
   - GitHub Actions to build + push the **Docker image** to GHCR on tag/release.
   - GitHub Actions to **package + publish the Helm chart** (GH Pages index or
     OCI) on release.
   - **GitHub Releases** wiring: changelog, image + chart versioned together.
   - (Consider an ADR for the release pipeline and chart repository choice.)

3. **Final documentation pass.**
   - Choose a documentation tool for the site (the user wants something with
     colors similar to **NetBird / NetState** branding).
   - Document everything built so far (CLI, engine, Discord, deployment,
     release flow).

4. **Optional, later.**
   - `--fail-on-pending` as the hard CI gate in the Job args (currently the
     Job runs plain `apply --json`; pending changes alert via Discord instead).
   - Git write-back of the ledger with an `.argocd-ignore`d path (ADR 0002).
   - Kubernetes Operator for continuous drift detection (ADR 0001).
   - Additional notification channels beyond Discord (ADR 0003).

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
