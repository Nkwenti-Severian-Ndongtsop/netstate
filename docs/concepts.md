# Concepts

This page explains the model behind netstate: what the tool reconciles, how the
ledger works, and how drift detection decides what to flag.

## Declared vs live

Every reconcile run answers one question:

> Does the **live** NetBird organization match the **declared** state in the config file?

- **Declared** state is your YAML: `groups`, `peers`, `policies`.
- **Live** state is what the NetBird API returns right now.

`plan` computes the diff; `apply` closes it. Because `plan` and `apply` run the
same analysis, what you preview is exactly what will be applied.

## The statuses

For each tracked resource the engine classifies it as one of:

| Status           | When                                             | `apply` behavior                                |
| ---------------- | ------------------------------------------------ | ----------------------------------------------- |
| `in_sync`        | Declared and live, and they match                | nothing                                         |
| `declared_new`   | Declared but missing live; never applied         | create it                                       |
| `manual_new`     | Live but not declared (dashboard/API)            | per mode / decision — see below                 |
| `manual_modified`| Declared and live, live differs                  | restore **or** adopt — see below                |
| `manual_deleted` | Declared + previously applied, missing live      | restore **or** delete — see below               |

"Previously applied" matters: netstate won't recreate something it never put
there without a decision, and it won't overwrite a change it didn't make.

## The ledger

Everything netstate knows about a resource lives in a single JSON file —
`state.json` by default. Each entry (`key = kind/name`) has:

| Field           | Meaning |
| --------------- | ------- |
| `origin`        | `declared` (created by netstate from the config file) or `manual` (created/changed outside the config file) |
| `decision`      | `applied`, `pending`, `keep`, or `discard` |
| `declared_hash` | Sha-256 of the declared spec (missing for manual-only resources) |
| `applied_hash`  | Sha-256 of the spec netstate last applied |
| `history`       | Ordered event log: `apply`, `manual_detected`, `keep`, `discard` |

Hashes are canonical: group peer lists are sorted before hashing, policy specs
preserve rule order (order is real drift for `drop` rules). The hash is how
the engine tells "matches" from "differs" without stringly comparing API
responses.

`state.json` should normally not be committed: it is local state re-derived
from reality on every run and never contains secrets. Committing it is safe
but redundant.

## Decisions: the manual-change contract

When `plan` (or `apply`) detects a manual change, it records a **pending**
decision instead of acting. A human resolves it:

| Decision   | Meaning | Effect on next `apply` |
| ---------- | ------- | ---------------------- |
| `pending`  | no decision yet | skip the resource (never touch it) |
| `keep`     | adopt the manual change | leave live state alone; stop flagging it |
| `discard`  | revert the manual change | restore the declared state (or delete a manual-new resource) |

`keep` flips the ledger's mental model: the live state becomes *de facto*
declared — netstate records it as the applied state, so identical live state
stops looking like drift.

Decisions are mutable until `apply` runs. `history` preserves the full audit
trail across re-decisions.

## Modes

`manualChanges.mode` changes only how *un-decided* manual changes are handled:

| Mode     | Un-decided (`pending`) manual change |
| -------- | ------------------------------------ |
| `review` (default) | skipped — a human must decide via `review` |
| `reject`           | auto-restored/auto-deleted to declared state |

Two asymmetries are deliberate:

- **Manual-new groups** are deleted in `reject` mode (they're low-risk, and the
  whole org's group list should match git).
- **Manual-new policies are never auto-deleted, even in `reject` mode.**
  Removing a firewall rule because a config file forgot about it can drop
  production traffic. A policy is only deleted after an explicit
  `review --discard policy/<name>`.

## Reconciliation order

`apply` reconciles kinds in a fixed order — **groups first, then policies** —
because a policy's `sources`/`destinations` resolve to live group ids. A policy
declared alongside its brand-new groups is created after those groups exist.

Within each kind the write pass is batched: every planned write runs
concurrently (bounded to 8 in flight) and the ledger is committed only after
**all** writes in the pass succeed — an org that hits a mid-apply error keeps a
consistent, untouched ledger. Re-running `apply` after any failure is exactly
safe: it re-derives everything from current reality.

## The history event timeline

A manual-modified resource's history reads like:

```
manual_detected   dashboard changed "admins" membership
keep              you adopted it ("I meant to do that")
```

A discarded one reads like:

```
manual_detected   dashboard changed "admins" membership
discard           you rejected it
apply             declared state restored
```

## When it's safe to run in CI

Three properties make netstate CI-safe:

1. **Never surprises**: anything outside the config file is surfaced as `pending` (or is
   auto-restored/auto-deleted under `reject` mode) before a human decides.
2. **Idempotent**: a second `apply` with no changes performs zero writes; a
   repeat run after a failure simply re-reconciles.
3. **Machine-readable**: `--json` on `plan`/`apply`, `--fail-on-pending` exit
   code `2`, and a deterministic ledger.