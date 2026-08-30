# NetState — Release Roadmap

Each release is scoped to be independently useful and independently
shippable — no release depends on unfinished work from a *later* release.
Resource support grows in dependency order (Group → Peer → Policy), and
diff/review/ledger capability is proven on the simplest resource (Group)
before being extended.

## v0.1 — Foundation: parse, validate, apply Groups (no diff yet)

Goal: prove the config format, the loader, and a basic apply path end to
end, on the simplest possible resource.

- Server config YAML loader (single file or directory)
- Tool config JSON loader (`resources`, `manualChanges.mode`, `netbird`
  endpoint)
- `Group` resource: parse, validate, create/update via NetBird API
- `netstate validate` and `netstate apply` commands
- No diff engine yet — apply is one-directional (git → NetBird)
- No state ledger yet

## v0.2 — Diff engine & ledger, still Group-only

Goal: introduce drift detection and the review workflow on a single,
well-understood resource before generalizing it.

- State ledger (`state.json`): read/write, `lastAppliedHash` tracking
- Diff engine: classify Groups as `in-sync` / `manual-new` /
  `manual-modified` / `manual-deleted`
- `netstate plan` command (read-only diff report)
- `netstate review` command: resolve `pending` → `keep`/`discard` for
  Groups
- `manualChanges.mode: reject` enforced for Groups (auto-revert, no staging)

## v0.3 — Add Peer (group membership only)

Goal: introduce the dependency graph, since Peer is the first resource that
references another.

- Dependency Graph Resolver (`petgraph`): validates Peer → Group references
  resolve before anything is applied
- `Peer` resource: parse, validate, reconcile group membership only (no
  peer creation — peer must already exist in NetBird)
- Diff engine extended to Peer group-membership drift
- Apply order enforced: Group before Peer

## v0.4 — Add Policy, full dependency graph

Goal: complete the three-resource scope agreed for the initial full
release.

- `Policy` resource: source/destination groups, protocol/port rules,
  enabled flag
- Dependency graph extended: Policy → Group (and implicitly, Policy is
  most meaningful once Peer group membership is populated)
- Full apply order: Group → Peer → Policy
- Diff/review/ledger support extended uniformly across all three resource
  kinds
- `manualChanges.mode` (`review` / `reject`) enforced globally, not just
  per-resource-kind

## v0.5 — Hardening

Goal: make the tool trustworthy enough for real CI use before calling it
v1.

- Stronger validation errors (clear messages, fails before any API call)
- `netstate history` command: query ledger history, including
  bulk-listing all `origin: manual` resources currently `keep`-resolved
- CI-friendly output (machine-readable `plan` output, non-zero exit codes
  on pending manual changes if desired)
- Idempotency and re-run safety testing (running `apply` twice produces no
  spurious changes)

## v1.0 — Full three-resource release

Goal: the complete scope defined in this design process — Group, Peer
(group membership), and Policy — fully declarative, diff-aware, with a
reviewable manual-change ledger, running reliably in CI.

- Documentation: config schema reference, CLI reference, getting-started
  guide
- Distributed as a container image in addition to a bare binary
- Considered stable enough for real teams to adopt

## Post-v1.0 (future, not yet scoped in detail)

- Helm chart for Kubernetes-native scheduled reconciliation
- Additional resource kinds: Routes, DNS/nameservers, setup keys, posture
  checks
- Optional Slack/webhook notification on newly-detected pending manual
  changes
- Richer `plan` output formatting for PR-comment-friendly display
