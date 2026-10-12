# CLI reference

```
netstate [GLOBAL OPTIONS] [PATH] <COMMAND> [OPTIONS]
```

`PATH` is the server config — a directory (`default: .`) or a single YAML file.
Global options must appear **before** the subcommand.

## Global options

| Option | Description |
| ------ | ----------- |
| `PATH` | Server config file or directory. Defaults to `.`. |
| `--config <FILE>` | Path to the tool config JSON. Defaults to `netstate.config.json`. |
| `--state-file <FILE>` | Overrides `stateFile` in the tool config. Defaults to `state.json`. |
| `--json` | Pure machine-readable JSON output on **stdout** for `plan` / `apply`. The banner and all diagnostics move to stderr. |
| `--fail-on-pending` | With `apply`: exit code `2` if any manual change is still pending review. For CI gating. |

## Commands

### `validate`

Parse and validate the server config, resolving the full dependency graph.
Makes **no** API calls and modifies nothing.

```
netstate validate
```

Prints `Validation passed: N groups, M peers, K policies.` on success.

### `plan`

Fetch the live org, compare against the declared state, and print what `apply`
would do. Writing nothing, but it **stages** newly-detected manual changes as
`pending` in the ledger so they can be reviewed.

```
netstate plan [--json]
```

Human output:

```
plan:
  = group admins              in sync
  + group new-app             will be created
  ! group admins              PENDING — created outside the config file
  ~ policy allow-ssh          discard — restored on apply (...)
```

`--json` prints a document with `analyzed`, `pending`, and a `resources` array:

```json
{
  "analyzed": 5,
  "pending": 3,
  "resources": [
    { "kind": "group", "name": "new-app", "status": "declared_new", "decision": "pending" },
    { "kind": "group", "name": "admins", "status": "manual_modified", "decision": "pending",
      "declared": ["...spec summary..."], "live": ["...live summary..."] }
  ]
}
```

`status` is one of `in_sync | declared_new | manual_new | manual_modified |
manual_deleted`. Resources carrying `declared`/`live` include their spec summary
lines.

### `apply`

Reconcile the live org to the declared state, honoring the `manualChanges.mode`
and any recorded `keep` / `discard` decisions. This is the only command that
writes to NetBird.

```
netstate apply [--json] [--fail-on-pending]
```

Human output:

```
+ created   group "new-app"
= group "admins"          already in sync
- deleted   group "rogue" (rejected manual resource)
^ kept manual policy "allow-everything"
! policy "allow-ssh"        skipped — pending review
apply summary: 1 added, 1 in sync, 1 deleted, 1 kept, 1 pending review
```

`--json` prints a `changes` list plus a `summary`:

```json
{
  "changes": [
    { "action": "created", "kind": "group", "name": "new-app" }
  ],
  "summary": { "added": 1, "in_sync": 1, "deleted": 0, "kept": 0, "pending": 1 }
}
```

`action` is one of `created | unchanged | deleted | restored | kept_manual |
skipped_pending`.

With `--fail-on-pending`, `apply` exits `2` whenever `summary.pending > 0` —
after still applying everything else. Pair with `--json` for a CI gate:

```sh
netstate apply --json --fail-on-pending   # exit 0 = clean, exit 2 = review needed
```

### `review`

List pending manual changes, or resolve them.

```
netstate review                              # list pending
netstate review --keep <NAME>...             # adopt manual changes
netstate review --discard <NAME>...          # revert to declared state
netstate review --keep-all                   # adopt everything pending
netstate review --discard-all                # revert everything pending
```

`<NAME>` is a bare resource name or a kind-qualified key (`group/x`,
`policy/y`). Bare names resolve across every tracked kind; ambiguity is an error
with a hint to qualify. Decisions are **mutable** — you can re-review any
manual entry before the next `apply`. Resources tracked as applied (declared,
in sync) cannot be reviewed.

Listing output:

```
pending manual changes:
  - group/admins
  - policy/allow-everything
```

Resolution output: `N resolved, M still pending`.

### `ping`

Verify connectivity and credentials against the NetBird API. Sends a
lightweight authenticated request and reports whether the configured endpoint
is reachable and the token is accepted. Makes no changes to your organization.

```
netstate ping
```

```
connected to NetBird API at https://api.netbird.io
```

On failure it exits `1` with an actionable error (e.g. `authentication failed
... token invalid`). Use this first when something isn't working — it isolates
network/credential problems from config problems.

### `history`

Inspect the state ledger, one block per resource with decisions, origins, and
a timestamped event log.

```
netstate history [--manual-kept]
```

`--manual-kept` restricts the listing to `origin: manual` resources that have
been adopted with a `keep` decision — the CI answer to *"what dashboard
changes are officially in effect?"*

```
group/admins
  decision: keep
  origin:   manual
  declared: dc8287fa1374
  2026-09-16T01:00:00Z keep kept manual change for group 'admins'

policy/allow-everything
  decision: pending
  origin:   manual
  declared: -
  2026-09-16T01:02:00Z manual_detected policy 'allow-everything' created outside the config file
```

Event names: `apply`, `manual_detected`, `keep`, `discard`. Timestamps are
RFC 3339 UTC.

## Exit codes

| Code | Meaning |
| :--: | ------- |
| `0`  | Success. For `apply`, also means no pending manual change remained (or `--fail-on-pending` was not given). |
| `1`  | Error — config, validation, API, or ledger problem. stderr carries the reason. |
| `2`  | `apply --fail-on-pending` found ≥ 1 pending manual change. |

All other commands return `0` or `1`.

## Debugging with `RUST_LOG`

Structured logs are controlled by the `RUST_LOG` environment variable. Set it
to the level that matches the problem you're chasing:

| Level   | What you see |
| ------- | ------------ |
| `error` | Only errors (quietest) |
| `warn`  | Warnings + errors (default) |
| `info`  | What the tool is doing (config loaded, resources created, ...) |
| `debug` | API requests/responses, why each resource was classified, apply decisions |
| `trace` | Raw API request/response bodies (noisiest) |

```sh
RUST_LOG=debug netstate plan      # why is my group showing as drift?
RUST_LOG=trace netstate apply     # see the exact API payloads
```

`netstate ping` is the fastest way to rule out network/credential issues before
digging into logs.

## Examples

```sh
# CI gate: fail the pipeline while a manual change awaits review
netstate apply --json --fail-on-pending

# Adopt a dashboard-created group permanently
netstate review --keep group/edge-agents

# Revert a manual firewall change
netstate review --discard policy/allow-ssh

# Show every adopted manual resource
netstate history --manual-kept

# Self-hosted API, custom ledger
netstate --config ops/netstate.config.json --state-file ops/state.json ops/server plan
```