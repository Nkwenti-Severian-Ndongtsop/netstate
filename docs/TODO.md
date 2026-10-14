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

1. **Test the Helm chart + ArgoCD on the user's local cluster.** ⏳ *Ready to
   test — not yet run.*
   - Local k3s confirmed: v1.34.5, 8 CPU / 22 GiB, `local-path` storage.
   - Image built and verified: `netstate:0.1.0`, 7.93 MB, static binary.
   - Chart validated: `helm lint` clean, `helm template` renders 4 resources,
     `helm package` works.
   - **One prep item before the run:** get the image into the cluster —
     push to GHCR (`ghcr.io/nkwenti-severian-ndongtsop/netstate`, docker is
     already logged in) OR import into k3s containerd (`sudo k3s ctr images
     import` — the containerd socket is root-only on this VM).
   - Then: install the chart with a real NetBird token + Discord webhook;
     test the ArgoCD flow of **monitoring a repo**; verify the Sync-hook Job
     reconciles, the PVC persists `state.json`, and Discord notifies exactly
     once per new pending change. Record benchmarks in
     `docs/kubernetes-minimum-resources.md` §6.
   - Push any remaining uncommitted docs (`README.md`,
     `docs/kubernetes-minimum-resources.md`) once tests pass.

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
