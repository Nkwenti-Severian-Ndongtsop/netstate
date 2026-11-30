# Vision

NetState exists because network access control deserves the same care as the
rest of your infrastructure.

## What NetState is

NetState is a declarative, GitOps-style reconciliation tool for NetBird access
control. Teams describe groups, peer membership, and access policies in plain
YAML, keep that file in git, and let NetState keep the live organization in sync.

Unlike tools that simply overwrite whatever is live, NetState treats changes made
in the dashboard as first-class, reviewable events. It records the change, shows
you what happened, and waits for a human decision before it acts.

## The problem

NetBird configuration is usually managed in one of two ways.

**Through the web UI.** It is fast for one-off changes, but there is no version
history, no review process, and no reproducibility. Two people can make
conflicting changes with no record of why.

**Through direct API calls or scripts.** This is scriptable, but ad hoc. Every
team reinvents its own automation, with no shared conventions for state
tracking, dependency order, or safe re-application.

Neither approach gives a team what modern infrastructure management provides:

- A single source of truth that can be reviewed in a pull request before it
  takes effect.
- A record of what changed, when, and whether it was ever declared. This matters
  for audits, incident review, and simple questions such as "why does this
  policy exist?"
- A safe way to handle the reality that people sometimes change things in the
  dashboard during an incident, while onboarding someone, or because it is
  faster in the moment, without creating permanent untracked drift.

## What NetState aims for

- **Reproducibility.** Given a config repo, `netstate apply` produces the same
  NetBird state every time, regardless of who runs it.
- **Field-level visibility.** Not just "this resource changed", but which field
  changed, from what, to what.
- **Manual changes as reviewable events.** Detected drift becomes a `pending`
  entry in the ledger. A human chooses `keep` or `discard`, and the decision is
  recorded.
- **A durable ledger.** Every resource has a history, so a team can ask "show me
  everything that is live only because someone approved a manual change" at any
  time.
- **No external review service.** The review surface is the config and the
  ledger. Normal git workflow is the process.
- **Cloud-native from day one.** A static Rust binary, a tiny container image,
  and a Helm chart that runs as an ArgoCD Sync-hook Job.

## How it compares

| Tool | What it does | Gap for NetState's use case |
| --- | --- | --- |
| NetBird web UI | Manual configuration and an audit log | No version control, no review process, no reproducibility. |
| NetBird API and curl | Full programmatic control | No structure, no dependency handling, no drift detection. |
| `terraform-provider-netbird` | Declarative resources with HCL and Terraform state | Assumes git is the only writer. Manual changes are errors to overwrite, not events to review. Heavier tooling for a small domain. |
| `netbirdio/kubernetes-operator` | Joins NetBird clients to Kubernetes workloads | A different problem. It manages agents joining the mesh, not organization-level access control. |

NetState adds a diff-based reconciliation ledger built for network access
control. Manual changes are captured with field-level detail, decided by a
human, and permanently recorded.

## Non-goals

- NetState is not a NetBird deployment or agent-management tool.
- It does not manage the legacy routes API; use networks instead. It also does
  not manage SSO, billing, or organization settings. See the
  [roadmap](roadmap.md).
- It does not create peers. Peers must already be enrolled, and NetState manages
  their group membership.
- It does not open pull requests for you. Your git workflow is the review
  mechanism.
