# NetState — Vision & Problem Statement

## What it is

`netstate` is a declarative, GitOps-style reconciliation tool for NetBird
access-control configuration. It lets teams describe their intended NetBird
state — Groups, Peer group membership, and Access Policies — as plain YAML,
version it in git, and have a single binary keep the live NetBird
organization in sync with that declared state.

Unlike a typical "apply and overwrite" IaC tool, `netstate` treats
changes made outside of git (via the NetBird dashboard or direct API calls)
as first-class, reviewable events rather than drift to be silently crushed.
Every manual change is detected, recorded with full before/after detail in a
structured state ledger, and surfaced for an explicit human decision — keep
it (adopt into git) or discard it (revert to declared state) — before it is
ever acted on.

## The problem

NetBird configuration today is managed in one of two ways:

- **Through the web UI** — fast for one-off changes, but with no version
  history, no review process, and no reproducibility. Two people can make
  conflicting changes with no record of why.
- **Via direct API / curl scripts** — scriptable, but ad hoc. Every team
  reinvents its own half-working automation, with no shared conventions for
  state tracking, dependency ordering, or safe re-application.

Neither path gives a team what they'd expect from modern infrastructure
management:

- A single source of truth that can be reviewed in a pull request before it
  takes effect.
- A record of *what changed, when, and whether it was ever declared* —
  useful for audits, incident review, and simple "why does this policy
  exist" questions six months later.
- A safe way to reconcile the reality that, in practice, people *will*
  sometimes change things through the dashboard — during an incident, while
  onboarding someone quickly, or just because it's faster in the moment —
  without that becoming untracked, permanent drift.

## What we want to achieve

- **Reproducibility.** Given a config repo, `netstate apply` should
  produce the same NetBird organization state every time, regardless of who
  runs it or when.
- **Granular, field-level visibility.** Not just "this resource changed" but
  exactly which field changed, from what, to what.
- **Manual changes as reviewable events, not errors.** Detected drift is
  staged with a `pending` decision in the state ledger. A human resolves it
  — `keep` or `discard` — through the tool, and that decision is committed
  to git like any other change.
- **A durable ledger, not just a snapshot.** Every resource carries a
  history of past states and decisions, so a team can ask "show me
  everything that's live today only because someone approved a manual
  change" at any point in the future, and act on that in bulk.
- **No dependency on external PR-automation.** Because the review surface
  *is* the config/state files themselves, normal git workflow (diff, PR,
  review, merge) is the entire review process. No bot, no separate service.
- **Cloud-native from day one.** A single static Rust binary, trivially
  containerized, running in CI or later as a scheduled job in Kubernetes via
  a Helm chart.

## Existing solutions, and what's missing

| Tool | What it does | Gap for our purposes |
|---|---|---|
| **NetBird Web UI** | Manual configuration, built-in audit event log | No version control, no review process, no reproducibility |
| **NetBird API / curl** | Full programmatic control | No structure, no dependency handling, no drift detection — DIY every time |
| **`terraform-provider-netbird`** (official) | Declarative resource management via HCL + Terraform state | Assumes git is the only writer; manual dashboard changes are treated as errors to overwrite, not events to review. State file has no field-level provenance or decision history. Heavier tooling (state backend, HCL) for a domain that's really just "groups, peers, policies" |
| **`netbirdio/kubernetes-operator`** | Deploys/joins NetBird client into Kubernetes workloads | Different problem entirely — manages *agents joining the mesh*, not *organization-level access-control config* |

**What `netstate` adds that none of the above do:** a diff-based
reconciliation ledger, purpose-built for network access control, where
manual changes are captured with field-level detail and explicitly decided
on by a human — with that decision permanently recorded — rather than
silently reverted or silently accepted.

## Non-goals for v1

- Not a full NetBird deployment/agent-management tool.
- Not managing Routes, DNS/nameservers, setup keys, or posture checks yet
  (planned for later releases — see the roadmap document).
- Not creating peers from scratch — peers must already exist (having joined
  via setup key/SSO); the tool manages their group membership only.
- Not auto-generating or opening pull requests on the user's behalf — the
  user's own git workflow is the review mechanism.
