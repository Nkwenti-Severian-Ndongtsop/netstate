# Configuration reference

netstate reads two kinds of configuration:

- a **server config** (YAML) describing the desired state of your NetBird
  resources, and
- a **tool config** (JSON) describing how the binary behaves.

Point the CLI at both with the global flags; see the [CLI reference](cli-reference.md).

```
netstate [--config TOOL.json] [--state-file FILE] SERVER_DIR_OR_FILE <subcommand>
```

The `SERVER_DIR_OR_FILE` path is the *first* positional argument and defaults to
`.` (the current directory). If it is a directory, every `.yaml` / `.yml` file
inside is loaded and merged into one set of resources. If it is a file, that
single file is used.

## Server configuration

Top-level keys: `groups`, `peers`, `policies`. All are optional (default
empty).

### `groups`

A NetBird group is a named collection of peers — the building block of access
control, since policies reference groups.

| Field         | Type         | Required | Default | Notes |
| ------------- | ------------ | :------: | :-----: | ----- |
| `name`        | string       | yes      | —       | Unique per config; any non-empty string (NetBird accepts spaces, symbols, unicode) |
| `description` | string       | no       | `""`    | Recommended but not required |
| `peers`       | string list  | no       | `[]`    | Declared peer *names*; must exist in the `peers:` section and be unique within the group |

```yaml
groups:
  - name: admins
    description: Administrators
    peers:
      - alice
      - bob
```

Membership is **owned by the group**: if a dashboard session edits this group's
member list, netstate sees drift. Peer list ordering in YAML does not affect
drift detection (it is normalized before hashing).

### `peers`

| Field         | Type   | Required | Default | Notes |
| ------------- | ------ | :------: | :-----: | ----- |
| `name`        | string | yes      | —       | Unique per config; any non-empty string (same rule as group names) |
| `description` | string | no       | `""`    | Local-only metadata; not written back to NetBird |

```yaml
peers:
  - name: alice
    description: Alice's laptop
```

Peers are **read-only**. netstate never creates, renames, or deletes peers — a
peer is installed via the NetBird agent. What netstate *does* manage is each
declared group's membership against the live peer list, using these declared
names to match.

### `policies`

A NetBird policy is a firewall rule set. **Declare exactly one rule per
policy.**

> Why: NetBird's API currently applies only the *first* rule of a policy and
> silently drops the rest ([netbirdio/netbird#3583](https://github.com/netbirdio/netbird/issues/3583)).
> Rather than let you believe two rules are active, netstate rejects policies
> with more than one rule at validation time.

Policies contain a list of rules, but the list must have exactly one element
(count `0` or `≥ 2` is an error).

| Field         | Type    | Required | Default  | Notes |
| ------------- | ------- | :------: | :------: | ----- |
| `name`        | string  | yes      | —        | Unique per config; any non-empty string (same rule as group names) |
| `description` | string  | no       | `""`     | |
| `enabled`     | boolean | no       | `true`   | Overall policy on/off |
| `rules`       | list    | yes      | —        | Exactly one rule (see above) |

### Rule

| Field           | Type               | Required | Default  | Notes |
| --------------- | ------------------ | :------: | :------: | ----- |
| `name`          | string             | yes      | —        | Unique within the policy |
| `description`   | string             | no       | `""`     | |
| `enabled`       | boolean            | no       | `true`   | |
| `action`        | `accept` \| `drop` | yes      | —        | |
| `bidirectional` | boolean            | no       | `false`  | |
| `protocol`      | string             | no       | `all`    | `all`, `tcp`, `udp`, `icmp`, or `netbird-ssh` |
| `ports`         | string list        | no       | `[]`     | e.g. `["443"]` or `["8000-8999"]`; only for `tcp`/`udp` |
| `port_ranges`   | range list         | no       | `[]`     | `[{ start: 8000, end: 8999 }]`; mutually exclusive with `ports` |
| `sources`       | string list        | yes      | —        | Group names (>= 1); must resolve to declared groups |
| `destinations`  | string list        | yes      | —        | Group names (>= 1); must resolve to declared groups |

Glossary of the enforcement rules:

- `ports` and `port_ranges` are **mutually exclusive**.
- Protocols `all`, `icmp`, and `netbird-ssh` **do not accept ports**; `ports` /
  `port_ranges` with those protocols is an error.
- Ports are non-zero single numbers or `start-end` ranges where
  `0 < start <= end <= 65535`.
- Every `sources` and `destinations` entry must be a group declared in
  `groups:`, and each list must have no duplicates.

```yaml
policies:
  - name: allow-ssh
    description: SSH from admins to production
    enabled: true
    rules:
      - name: ssh
        description: TCP 22, inbound to prod only
        action: accept
        protocol: tcp
        ports: ["22"]
        bidirectional: false
        sources: [admins]
        destinations: [prod-servers]
```

## Tool configuration

Default file `netstate.config.json` (overridable with `--config`). If the file
does not exist, defaults are used — the tool still runs.

| Key                        | Type      | Default               | Notes |
| -------------------------- | --------- | --------------------- | ----- |
| `manualChanges.mode`       | string    | `"review"`            | `"review"` or `"reject"` — see below |
| `resources`                | string[]  | `[]`                  | Managed kinds: `"group"`, `"peer"`, `"policy"`; empty = nothing managed (opt-in) |
| `stateFile`                | string    | `"state.json"`        | Path to the ledger file (overridable with `--state-file`) |
| `netbird.managementUrl`    | string    | `https://api.netbird.io` | Self-hosted management API base URL |
| `netbird.apiToken`         | string    | —                     | Token; the `NETBIRD_API_TOKEN` env var always wins |

```json
{
  "manualChanges": { "mode": "review" },
  "resources": ["group", "peer", "policy"],
  "stateFile": "state.json",
  "netbird": {
    "managementUrl": "https://api.netbird.io",
    "apiToken": "do-not-commit-this"
  }
}
```

### `manualChanges.mode`

How `apply` treats changes detected outside the config file.

| Mode     | Behavior |
| -------- | -------- |
| `review` | Stage every manual change as `pending` and **do nothing** until a human runs `review --keep` / `--discard`. Default. |
| `reject` | Auto-revert modified/deleted declared resources to declared state, and delete manual-new *groups*. **Manual-new policies are never auto-deleted** in either mode — only an explicit `review --discard` removes a policy. |

### Environment variable

| Variable             | Purpose |
| -------------------- | ------- |
| `NETBIRD_API_TOKEN`  | API token; takes precedence over `netbird.apiToken`. |

## Validation

`netstate validate` runs the full fail-fast gate before any network call:

1. Field-level rules for every group, peer, and policy.
2. Duplicate names within each kind (groups, peers, policies) and within lists
   (group members, rule sources/destinations, rule names).
3. The reference graph: every `groups[].peers` resolves to a `peers:` entry;
   every rule `sources` / `destinations` resolves to a `groups:` entry.
4. The exactly-one-rule-per-policy constraint.

Errors carry the resource name and a concrete reason so a config review doesn't
need the API to find problems.