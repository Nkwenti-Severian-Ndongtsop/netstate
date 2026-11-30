# NetState, What Needs To Be Done

This is the living work list. The authoritative design is
[`argocd-deployment-design.md`](argocd-deployment-design.md) and the decisions
are recorded in [ADRs](../../adr/README.md).

## Done

- [x] `netstate` CLI: `validate`, `plan`, `apply`, `review`, `history`, `ping`.
- [x] Reconciliation engine: groups, peer membership, policies; reviewable
      `pending` ledger for manual changes.
- [x] NetBird parity: non-empty name rule, duplicate-peer fail-fast, typed API
      errors (401/403/404/409/422/429), idempotent delete-of-missing.
- [x] `RUST_LOG` debug/trace instrumentation; `--json` mode skips the banner so
      machine/Job logs stay clean.
- [x] `scripts/ci-check.sh` local CI mirror; 188 tests green.
- [x] Static, musl, 7.9 MB Docker image (scratch runtime).
- [x] **Discord notifications** for newly-staged pending manual changes
      (`notifications.discord.webhookUrl` + `NETSTATE_DISCORD_WEBHOOK` env;
      notify-once dedup via the ledger's `manual_detected` event). Logs confirm
      every run whether notifications are enabled/configured and when one is
      sent (channel-ready: Discord now, Slack later).
- [x] ArgoCD deployment design approved and recorded as ADRs 0001-0005.
- [x] **Helm chart** (`charts/netstate`) designed and validated: ConfigMap,
      Sync-hook Job, Secret, PVC, optional ServiceAccount; `RUST_LOG` default
      `info` so reconcile logs (incl. notification confirmations) are visible.
- [x] **On-cluster test (local k3s, real NetBird + Discord): all green.** See
      `docs/deployment/performance.md` §6 for the verified checklist and
      benchmarks.
- [x] **Dockerfile image verified on-cluster**: built `netstate:musl`
      (7.93 MB, musl + `scratch`), imported into k3s, and the Helm Job's pod
      `imageID` matched the build's config digest.
- [x] **MkDocs documentation site**: Material theme, full navigation
      (getting started → config/CLI → deployment → ADRs), Mermaid diagrams, and
      a GitHub Pages workflow (`.github/workflows/docs.yml`).
- [x] **Posture checks** (`posture_checks`): every NetBird check type (client
      version, OS version, geo location, network range, process, certificate),
      validation, policy `source_posture_checks` references, tests, and a live
      create/verify/delete cycle against the real org.
- [x] **Modular engine**: `engine/apply/` and `engine/diff/` are split into
      per-resource modules with a shared `Applier` / `WriteOp` layer. Adding a
      resource is now a self-contained module plus one registration line.

## Next (in order)

1. **Release flow and pipeline.**
   - [x] GitHub Actions to build + push the **Docker image** to GHCR on tag/release.
   - [x] GitHub Actions to **package + publish the Helm chart** (OCI) on release.
   - [x] **GitHub Releases** wiring: changelog, image + chart versioned together.
   - [x] Use **immutable image tags** (unique per release) so `pullPolicy:
         IfNotPresent` is safe, or `Always` while iterating on a fixed tag
         (stale-image lesson, min-resources doc §7).
   - [x] Recorded as [ADR 0006](../../adr/0006-release-pipeline-ghcr.md).
   - [x] Verify with real tags (`v0.1.0`, `v0.1.1`): image runs, chart pulls
         from GHCR, and the GHCR packages are public.
   - [x] **Automated professional changelog**: `cliff.toml` + `git-cliff`
         generate the GitHub Release body and a committed `CHANGELOG.md` from
         every commit; the version tag is verified against `Cargo.toml`,
         `Cargo.lock`, and `Chart.yaml` before publishing.

2. **Test the ArgoCD repo-monitoring flow** (user's local cluster).
   - The chart + reconcile were tested directly via Helm; next is wiring the
     ArgoCD Application to monitor a config repo and drive the Sync-hook Job.

3. **Documentation polish.**
   - The site is set up with **MkDocs Material** (`mkdocs.yml`) and a GitHub
     Pages workflow; enable Pages (Settings → Pages → GitHub Actions) to publish.
   - Finish the branding pass (palette currently deep orange/cyan to match the
     NetState banner) and review the new Kubernetes/Helm + Notifications pages.
   - Document the release flow once the pipeline exists.

4. **Remaining optional work.**
   - [x] Networks: address resources, routers, nested drift, review/restore.
   - [x] DNS nameserver groups: primary/match-domain routing and review.
   - [x] DNS settings singleton (`disabled_management_groups`).
   - [x] Setup keys: lifecycle, revocation, auto-groups, secret-safe handling.
   - Later: git write-back, Kubernetes operator, Slack, richer plan output
     (see the roadmap).
   - [x] Posture checks fail loudly when declared but out of scope.
   - [x] Multi-arch images + SBOM/provenance attestations + keyless signing.

5. **Optional, later.**
   - `--fail-on-pending` as the hard CI gate in the Job args (currently the
     Job runs plain `apply`; pending changes alert via Discord instead).
   - Git write-back of the ledger with an `.argocd-ignore`d path (ADR 0002).
   - Kubernetes Operator for continuous drift detection (ADR 0001).
   - Additional notification channels beyond Discord (Slack) (ADR 0003).
   - Replace the unmaintained `chrono` and `serde_yaml`/`unsafe-libyaml`
     dependencies (cargo audit warnings, no fixed releases yet).

## How to verify

```sh
./scripts/ci-check.sh            # mirrors CI: fmt, clippy, test, e2e, audit
cargo test                       # full suite (188 tests at last count)
cargo clippy --all-targets --all-features
cargo fmt -- --check
helm lint charts/netstate        # chart sanity
helm template netstate charts/netstate   # render the manifests
```

Real-API testing (user's personal NetBird cloud token):
`NETBIRD_API_TOKEN=<token>`, use `netstate ping` first, then `plan` (read-only)
before any `apply`. Always clean up any temp resources you create.
