# Concepts

NetState has a small set of ideas. Once they click, the tool is easy to reason
about. This page explains them in plain language.

## Declared state and live state

**Declared state** is what you write in `server.yaml`. It is the source of
truth for the resources NetState manages.

**Live state** is what currently exists in NetBird. It can differ from the
declaration because someone used the dashboard, another automation changed it,
or a resource was deleted.

NetState compares the two, classifies the difference, and then either fixes it
or asks you what to do.

```mermaid
flowchart LR
    D["Declared state<br/>server.yaml"] --> C{"Compare"}
    L["Live state<br/>NetBird API"] --> C
    C --> S["In sync"]
    C --> P["Declared new<br/>create on apply"]
    C --> M["Manual drift<br/>stage for review"]
```

## Resources

NetState works with eight resources:

| Resource | Managed by NetState | What it represents |
| --- | --- | --- |
| `group` | Yes | A named collection of peers. |
| `peer` | No, read-only | A device enrolled in NetBird. |
| `policy` | Yes | A firewall rule set that references groups and posture checks. |
| `posture_check` | Yes | Device conditions that a policy can require. |
| `network` | Yes | Remote address resources and the routers that advertise them. |
| `nameserver_group` | Yes | DNS resolvers distributed to selected groups. |
| `dns_settings` | Yes | Account-level DNS management switches (singleton). |
| `setup_key` | Yes | Enrollment tokens with auto-assigned groups. |

Peers must already exist. NetState reads them and reconciles which groups they
belong to, but it never creates, renames, or deletes a peer.

Groups, policies, posture checks, networks, nameserver groups, DNS settings, and
setup keys are managed. NetState creates missing ones, restores their declared
configuration, and removes manual resources when you ask it to.

DNS settings is a singleton. Its ledger key is `dns_settings/default`.

## How a resource is classified

Every resource ends up in one of these states:

| Status | Meaning | What `apply` does |
| --- | --- | --- |
| **In sync** | Live matches declared. | Nothing. |
| **Declared new** | Declared, not live, and never applied before. | Creates or writes it. |
| **Manual new** | Live but not declared. | Stages it as `pending` in review mode. |
| **Manual modified** | Declared and live, but the live configuration differs. | Stages it as `pending` in review mode. |
| **Manual deleted** | Declared and previously applied, but missing live. | Stages it as `pending` in review mode. |

The three manual states are the interesting ones. They mean a human changed
something outside the config file. NetState records the change and waits.

## The ledger

The ledger is a JSON file, usually called `state.json`. It is the durable record
of what NetState knows about each resource and what you decided.

For every resource, the ledger stores:

- the hash of the declared configuration,
- the hash of the configuration NetState last applied,
- where the live state came from (`declared` or `manual`),
- the current decision,
- a history of events.

The history is append-only. It records when a manual change was detected, when
it was kept or discarded, and when a declared state was applied.

!!! note "The ledger is not the config"
    `server.yaml` says what you want. `state.json` says what happened and what
    you decided. Keep the ledger on durable storage, such as a Kubernetes PVC,
    so decisions survive restarts.

## Decisions

A decision tells NetState how to treat a resource:

| Decision | Meaning |
| --- | --- |
| `applied` | Declared state was applied and live matches it. |
| `pending` | A manual change was detected and awaits your decision. |
| `keep` | Adopt the manual change. The live state becomes the source of truth. |
| `discard` | Reject the manual change. The next `apply` restores the declared state. |

When a resource is `pending`, NetState leaves the live resource alone. It does
not overwrite it and it does not delete it. That is the core safety property.

## Manual change modes

The tool config has two modes:

### `review` (default)

NetState stages manual changes as `pending`, skips them during `apply`, and can
notify you. A human resolves them with `netstate review --keep` or `--discard`.

This is the mode for teams that want visibility and control.

### `reject`

NetState treats manual changes as mistakes and reverts them automatically:

- A modified declared resource is restored.
- A deleted declared resource is recreated. Setup keys are recreated with a new
  secret.
- A manual-new group or posture check is deleted.
- Manual-new policies, networks, nameserver groups, and setup keys are
  **never** deleted automatically, even in reject mode. Removing access, DNS,
  or enrollment tokens by accident is too dangerous. Use an explicit
  `review --discard` if you really want one gone.

## Apply order and dependencies

NetState applies resources in dependency order:

1. Posture checks
2. Groups
3. Setup keys
4. DNS settings
5. Nameserver groups
6. Networks
7. Policies

Policies reference groups and posture checks, so those must exist first.
Networks and DNS resources reference groups (and routers reference peers), so
groups are reconciled before them. Peers are read-only, so there is no peer
apply step; group membership is reconciled as part of the group.

Within each resource type, NetState plans every resource first, runs the network writes
concurrently, and only then commits the ledger. If a write fails, the ledger is
not updated, so you never end up with a half-recorded state.

## Idempotency

Running `apply` twice in a row is safe. When everything is in sync, the second
run reports no changes and writes nothing.

This is what makes NetState suitable for ArgoCD Sync hooks, CI jobs, and
scheduled runs.

## What NetState does not do

- It does not create or delete peers. Install the NetBird agent on a device to
  enroll it.
- It does not delete manual policies, networks, nameserver groups, or setup keys
  automatically.
- It does not manage the legacy routes API; networks are the supported model.
- It does not accept policies with more than one rule, because the NetBird API
  currently applies only the first rule.
- It never stores or logs setup-key secrets; see
  [setup keys](resources/setup-keys.md).

## A safe mental model

Think of NetState as a careful reviewer:

1. It reads your declaration and the live organization.
2. It fixes declared resources that are missing.
3. It notices anything a human changed and writes it down.
4. It waits for you before touching those manual changes.
5. It keeps a permanent record of every decision.

That is the whole model. The rest of the documentation is details.
