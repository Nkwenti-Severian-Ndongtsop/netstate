# NetState, Next Session Handoff

> **Purpose:** This file is a self-contained prompt for the model that continues
> this work. Read this first, then `docs/internal/TODO.md`, the ADRs in
> `../../adr/README.md`, and `docs/deployment/performance.md`.

---

## 1. What NetState is

`netstate` is a **Rust CLI** that does declarative, GitOps-style reconciliation
of a **NetBird** organization. It keeps NetBird's groups, peer group-membership,
access policies, and posture checks in sync with YAML in git, and treats manual
dashboard changes as **reviewable events** (a `pending` decision in a state
ledger) instead of silently overwriting them.

Commands: `validate`, `plan`, `apply`, `review`, `history`, `ping`.

---

## 2. Current state

**Release 0.7.0 is prepared, not yet tagged.**

- `Cargo.toml`, `Cargo.lock`, and `charts/netstate/Chart.yaml`
  (`version` + `appVersion`) are all at **0.7.0**.
- `v0.6.0` is published and verified.
- `0.7.0` fixes posture-check scope handling and adds `linux/amd64` +
  `linux/arm64` images, SBOM/provenance attestations, and keyless cosign
  signatures for the image and chart.

**Verified locally (all green):**
- `cargo fmt -- --check`
- `cargo clippy --all-targets --all-features` with `-D warnings`
- `cargo test` — **265 tests**
- `cargo run -- validate examples/valid.yaml` (includes a network)
- `mkdocs build --strict`
- `helm lint` + `helm template` on the k3s VM.
- `git-cliff` renders clean release notes and `CHANGELOG.md`.

**Release automation (`.github/workflows/release.yml`):**
- The tag version is checked against `Cargo.toml`, `Cargo.lock`, `Chart.yaml`
  `version`, and `Chart.yaml` `appVersion` before publishing.
- Builds/pushes the image to GHCR and the chart OCI artifact.
- Generates release notes with `git-cliff` (`cliff.toml`), attaches the full
  `CHANGELOG.md`, and commits the refreshed changelog back to `main`.
- `concurrency` prevents two releases for the same ref from racing.
- CI now also runs `helm lint/template`, a Docker smoke build, and a changelog
  config check.

**On the VM (`lithe-snailfish`, k3s v1.36.5, Helm v3.22.1):**
- Namespace `netstate` exists with chart rev 8 (`0.1.1`) deployed and a bound
  PVC. No ArgoCD installed yet.
- GHCR image `0.1.1` runs as UID 10001; `helm pull` of chart `0.1.1` works.

---

## 3. Immediate next steps (in order)

1. **Commit the release prep** and open a PR (or commit to `main` if the user
   prefers). Do not tag until the user explicitly approves publishing.
2. **Tag `v0.7.0`** (`git tag v0.7.0 && git push origin v0.7.0`) and verify:
   - Release workflow passes; image/chart `0.7.0`; multi-arch and signature
     verification per `docs/deployment/supply-chain.md`.
   - GitHub Release body is the generated changelog.
   - `CHANGELOG.md` on `main` was updated.
   - Install the `0.2.0` chart on the VM and run a reconcile.
3. **ArgoCD repo-monitoring E2E** on the VM: install ArgoCD, create an
   Application that watches a config repo, confirm the Sync-hook Job runs and the
   PVC ledger persists.
4. **Docs publishing decision.** The repo is private; GitHub Pages needs a
   public repo or a paid plan. Either open-source the repo or deploy `site/` to
   Cloudflare Pages/Netlify. The workflow deploys only when
   `PAGES_ENABLED=true`.
5. **Chart UX fix.** `charts/netstate/values.yaml` defaults
   `toolConfig.resources` to `["group", "policy"]`. A `posture_checks` block in
   `serverConfig` is silently ignored unless `"posture_check"` is added. Either
   include it by default or fail/warn in `src/engine/scan.rs` when declared
   posture checks are out of scope.
6. **After launch:** the optional roadmap items (git write-back, operator,
   Slack, richer plan output) and the docs hosting / ArgoCD follow-ups.

---

## 4. How to verify

```sh
source ~/toolchain-env.sh
cargo fmt -- --check
cargo clippy --all-targets --all-features
cargo test                              # 188 tests
mkdocs build --strict
git cliff --tag v0.2.0 --output CHANGELOG.md
```

On the VM:

```sh
multipass exec lithe-snailfish -- bash -lc '
  export KUBECONFIG=$HOME/.kube/config
  helm lint /tmp/nschart/charts/netstate
  helm template netstate /tmp/nschart/charts/netstate --namespace netstate
'
```

Stream a local chart into the VM with:

```sh
tar czf - charts/netstate | multipass exec lithe-snailfish -- \
  bash -lc 'rm -rf /tmp/nschart && mkdir -p /tmp/nschart && tar xzf - -C /tmp/nschart'
```

---

## 5. Key files

| File | Purpose |
|---|---|
| `src/notify.rs` | Discord notification client + humanized message builder |
| `src/engine/scan.rs` | Scope handling, drift classification, pending detection |
| `src/resources/network.rs` | Network model, validation, and canonical spec |
| `src/api/networks.rs` | Network/resource/router API client |
| `src/resources/nameserver_group.rs` | DNS nameserver group model + validation |
| `src/api/nameserver_groups.rs` | Nameserver group API client |
| `src/resources/dns_settings.rs` | DNS settings singleton + validation |
| `src/api/dns_settings.rs` | DNS settings API client |
| `src/resources/setup_key.rs` | Setup key model, validation, secret-safe spec |
| `src/api/setup_keys.rs` | Setup key API client |
| `src/engine/apply/` | Per-resource appliers (groups, networks, policies, posture checks) |
| `src/engine/diff/` | Per-resource diffs (including nested network drift) |
| `src/config/tool.rs` | `resources` scope + Discord/webhook resolution |
| `charts/netstate/` | Helm chart (ConfigMap, Job, Secret, PVC, SA) |
| `cliff.toml` | Automated changelog grouping and templates |
| `.github/workflows/release.yml` | Version guard, image/chart publish, changelog |
| `docs/deployment/performance.md` | Min resources + live benchmarks |
| `adr/` | Decision records 0001-0006 |
| `docs/internal/TODO.md` | Living work list |

---

## 6. Secrets

The NetBird token and Discord webhook live in `/tmp/values-netstate.yaml` and
environment variables on the VM, never in git. The chart recommends
`existingSecret.name`.
