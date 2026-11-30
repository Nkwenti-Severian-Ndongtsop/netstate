# CLI reference

```text
netstate [GLOBAL OPTIONS] [PATH] <COMMAND> [OPTIONS]
```

`PATH` is the server config. It can be a directory or a single YAML file, and it
defaults to `.`. Global options must come before the subcommand.

## Global options

| Option | Default | Description |
| --- | --- | --- |
| `PATH` | `.` | Server config file or directory. |
| `--config <FILE>` | `netstate.config.json` | Tool config JSON. |
| `--state-file <FILE>` | `state.json` | Overrides `stateFile` from the tool config. |
| `--json` | off | Print only the JSON document on stdout for `plan` and `apply`. The banner is skipped, and logs go to stderr. |
| `--fail-on-pending` | off | With `apply`, exit with code `2` if any manual change is still pending. |

## Commands

### `validate`

```sh
netstate validate
```

Parses and validates the server config, including the full dependency graph. It
makes no API calls and changes nothing.

On success it prints:

```text
Validation passed: 3 groups, 4 peers, 2 policies, 0 posture checks, 0 networks, 0 nameserver groups, 0 dns settings, 0 setup keys.
```

### `plan`

```sh
netstate plan [--json]
```

Fetches the live organization, compares it with the declared state, and prints
what `apply` would do. It does not modify NetBird, but it may update the local
ledger when it stages new manual changes.

Human output:

```text
plan:
  = group admins              in sync
  + group new-app             will be created
  ! group admins              PENDING, created outside the config file
  ~ policy allow-ssh          discard, restored on apply (...)
```

With `--json`, stdout contains a document with `analyzed`, `pending`, and a
`resources` array:

```json
{
  "analyzed": 5,
  "pending": 3,
  "resources": [
    {
      "kind": "group",
      "name": "new-app",
      "status": "declared_new",
      "decision": "pending"
    },
    {
      "kind": "group",
      "name": "admins",
      "status": "manual_modified",
      "decision": "pending",
      "declared": ["..."],
      "live": ["..."]
    }
  ]
}
```

`status` is one of `in_sync`, `declared_new`, `manual_new`,
`manual_modified`, or `manual_deleted`. Resources with a `declared` or `live`
field include a readable spec summary.

### `apply`

```sh
netstate apply [--json] [--fail-on-pending]
```

Reconciles the live organization to the declared state. It honors
`manualChanges.mode` and any recorded `keep` or `discard` decisions. This is the
only command that writes to NetBird.

Human output:

```text
+ created   group "new-app"
= group "admins"          already in sync
- deleted   group "rogue" (rejected manual resource)
^ kept manual policy "allow-everything"
! policy "allow-ssh"      skipped, pending review
apply summary: 1 added, 1 in sync, 1 deleted, 1 kept, 1 pending review
```

With `--json`, stdout contains a `changes` list and a `summary`:

```json
{
  "changes": [
    { "action": "created", "kind": "group", "name": "new-app" }
  ],
  "summary": {
    "added": 1,
    "in_sync": 1,
    "deleted": 0,
    "kept": 0,
    "pending": 1
  }
}
```

`action` is one of `created`, `unchanged`, `deleted`, `restored`,
`kept_manual`, or `skipped_pending`.

With `--fail-on-pending`, `apply` still applies everything it can, then exits
with code `2` when at least one manual change remains pending. Pair it with
`--json` for a CI gate:

```sh
netstate apply --json --fail-on-pending
```

Exit `0` means clean. Exit `2` means a review is needed.

### `review`

```sh
netstate review                         # list pending changes
netstate review --keep <NAME>...        # adopt manual changes
netstate review --discard <NAME>...     # revert to declared state
netstate review --keep-all              # adopt everything pending
netstate review --discard-all           # revert everything pending
```

`<NAME>` can be a bare resource name or a resource-qualified key such as `group/x`
or `policy/y`. Bare names are resolved across every tracked resource type. If a bare name
matches more than one resource type, NetState asks you to qualify it.

Decisions are mutable. You can review an entry again before the next `apply`.
Resources tracked as applied and in sync cannot be reviewed.

Listing output:

```text
pending manual changes:
  - group/admins
  - policy/allow-everything
```

Resolution output:

```text
2 resolved, 1 still pending
```

### `ping`

```sh
netstate ping
```

Sends a lightweight authenticated request to the NetBird API. It reports whether
the endpoint is reachable and the token is accepted, and it makes no changes.

```text
connected to NetBird API at https://api.netbird.io
```

On failure it exits `1` with an actionable message. Use it first when something
is wrong, because it separates network and credential problems from config
problems.

### `history`

```sh
netstate history [--manual-kept]
```

Prints the state ledger, one block per resource, with decisions, origins, and a
timestamped event log.

`--manual-kept` limits the output to `origin: manual` resources that were adopted
with a `keep` decision. It answers the question: which dashboard changes are
officially in effect?

```text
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

Event names are `apply`, `manual_detected`, `keep`, and `discard`. Timestamps
are RFC 3339 in UTC.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. For `apply`, this also means no pending change remained, or `--fail-on-pending` was not used. |
| `1` | An error occurred. The reason is printed to stderr. |
| `2` | `apply --fail-on-pending` found at least one pending manual change. |

All other commands return `0` or `1`.

## Debugging with RUST_LOG

Logs are controlled by the `RUST_LOG` environment variable.

| Level | What you see |
| --- | --- |
| `error` | Only errors. |
| `warn` | Warnings and errors. This is the default. |
| `info` | What the tool is doing, including config loading and resource writes. |
| `debug` | API requests and responses, resource classification, and apply decisions. |
| `trace` | Raw API request and response bodies. This is the noisiest level. |

```sh
RUST_LOG=debug netstate plan      # why is this group showing as drift?
RUST_LOG=trace netstate apply     # see the exact API payloads
```

`netstate ping` is the fastest way to rule out network and credential issues
before reading logs.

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
