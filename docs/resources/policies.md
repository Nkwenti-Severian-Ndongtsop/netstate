# Policies

A NetBird policy is a firewall rule set. It defines what traffic is allowed or
dropped between groups.

NetState manages policies completely: it creates missing policies, restores
declared rules, and stages manual changes for review. A manual-new policy is
never deleted automatically, even in `reject` mode.

!!! warning "One rule per policy"
    NetBird's API currently applies only the first rule of a policy. NetState
    rejects policies with zero rules or more than one rule, so the declaration
    always matches what NetBird actually enforces. Declare one rule per policy
    until the upstream API supports more.

## Complete example

```yaml
policies:
  - name: allow-ssh
    description: SSH from admins to production
    enabled: true
    rules:
      - name: ssh
        description: TCP 22, inbound to production
        enabled: true
        action: accept
        bidirectional: false
        protocol: tcp
        ports: ["22"]
        sources:
          - admins
        destinations:
          - prod-servers
```

## Policy fields

| Field | Type | Required | Default | Description |
| --- | --- | --- | --- | --- |
| `name` | string | <span class="ns-pill ns-pill--required">required</span> | none | Policy name. Must be non-empty and unique among policies. |
| `description` | string | <span class="ns-pill ns-pill--optional">optional</span> | `""` | Human description. |
| `enabled` | boolean | <span class="ns-pill ns-pill--optional">optional</span> | `true` | Turns the whole policy on or off. |
| `source_posture_checks` | list of strings | <span class="ns-pill ns-pill--optional">optional</span> | `[]` | Posture check names applied to the policy's source groups. |
| `rules` | list | <span class="ns-pill ns-pill--required">required</span> | none | Exactly one rule. |

### `name`

The policy identity. NetState matches the declared policy to the live policy by
name.

```yaml
policies:
  - name: allow-ssh
```

Any non-empty string is valid. Names must be unique among policies.

### `description`

A human description of the policy. It is optional.

### `enabled`

Turns the policy on or off without deleting it.

```yaml
policies:
  - name: allow-ssh
    enabled: false
```

The default is `true`.

### `source_posture_checks`

<span class="ns-pill ns-pill--optional">optional</span>

Posture check names applied to the policy's source groups. Every name must be
declared under `posture_checks:`, and `"posture_check"` must be in the tool
config's `resources` list.

```yaml
policies:
  - name: allow-ssh
    source_posture_checks:
      - corporate-devices
    rules:
      - name: ssh
        action: accept
        protocol: tcp
        ports: ["22"]
        sources: [admins]
        destinations: [prod-servers]
```

All referenced posture checks must pass for the source peer to be allowed. See
[Posture checks](posture-checks.md) for the full field reference.

### `rules`

A list with **exactly one** rule. Zero rules is an error because a policy
without a rule does nothing. More than one rule is an error because NetBird
would silently ignore the extra rules.

```yaml
rules:
  - name: ssh
    action: accept
    protocol: tcp
    ports: ["22"]
    sources: [admins]
    destinations: [prod-servers]
```

## Rule fields

| Field | Type | Required | Default | Description |
| --- | --- | --- | --- | --- |
| `name` | string | <span class="ns-pill ns-pill--required">required</span> | none | Rule name. Must be non-empty. |
| `description` | string | <span class="ns-pill ns-pill--optional">optional</span> | `""` | Human description. |
| `enabled` | boolean | <span class="ns-pill ns-pill--optional">optional</span> | `true` | Turns this rule on or off. |
| `action` | string | <span class="ns-pill ns-pill--required">required</span> | none | `accept` or `drop`. |
| `bidirectional` | boolean | <span class="ns-pill ns-pill--optional">optional</span> | `false` | Allow traffic in both directions. |
| `protocol` | string | <span class="ns-pill ns-pill--optional">optional</span> | `all` | `all`, `tcp`, `udp`, `icmp`, or `netbird-ssh`. |
| `ports` | list of strings | <span class="ns-pill ns-pill--optional">optional</span> | `[]` | Ports or ranges, such as `"443"` or `"8000-8999"`. |
| `port_ranges` | list of objects | <span class="ns-pill ns-pill--optional">optional</span> | `[]` | Port ranges as `{start, end}` objects. |
| `sources` | list of strings | <span class="ns-pill ns-pill--required">required</span> | none | Source group names. At least one. |
| `destinations` | list of strings | <span class="ns-pill ns-pill--required">required</span> | none | Destination group names. At least one. |

### `action`

What happens to matching traffic.

| Value | Meaning |
| --- | --- |
| `accept` | Allow the traffic. |
| `drop` | Block the traffic. |

```yaml
action: accept
```

### `bidirectional`

When `true`, the rule applies in both directions. When `false`, it applies from
the sources to the destinations only.

```yaml
bidirectional: true
```

The default is `false`.

### `protocol`

The traffic type.

| Value | Uses ports | Meaning |
| --- | --- | --- |
| `all` | No | Every protocol. This is the default. |
| `tcp` | Yes | TCP traffic. |
| `udp` | Yes | UDP traffic. |
| `icmp` | No | ICMP, such as ping. |
| `netbird-ssh` | No | NetBird's SSH access protocol. |

Ports and port ranges are only valid with `tcp` and `udp`. Using them with
`all`, `icmp`, or `netbird-ssh` is a validation error.

### `ports`

A list of port strings. Each entry is a single port or an inclusive range.

```yaml
protocol: tcp
ports: ["22", "443", "8000-8999"]
```

Rules:

- Each value must be a number from 1 to 65535.
- A range uses `start-end`, where `start` is less than or equal to `end`.
- `ports` and `port_ranges` are mutually exclusive. Use one or the other.

### `port_ranges`

The structured form of the same idea. It is useful when your config is generated
from another system.

```yaml
protocol: udp
port_ranges:
  - start: 8000
    end: 8999
```

Rules:

- `start` and `end` must be from 1 to 65535.
- `start` must be less than or equal to `end`.
- `port_ranges` and `ports` are mutually exclusive.

### `sources` and `destinations`

Lists of group names. Every name must be declared under `groups:`.

```yaml
sources:
  - admins
destinations:
  - prod-servers
  - staging-servers
```

Rules:

- Each list must contain at least one group.
- Each list must not contain duplicates.
- Every group must be declared in `server.yaml`.
- A group may appear in both `sources` and `destinations` when the rule is
  symmetric.

## Protocol and port matrix

| Protocol | `ports` | `port_ranges` |
| --- | --- | --- |
| `all` | Not allowed | Not allowed |
| `tcp` | Allowed | Allowed |
| `udp` | Allowed | Allowed |
| `icmp` | Not allowed | Not allowed |
| `netbird-ssh` | Not allowed | Not allowed |

## Examples

### Allow SSH from admins to production

```yaml
policies:
  - name: allow-ssh
    description: SSH from admins to production
    enabled: true
    rules:
      - name: ssh
        action: accept
        protocol: tcp
        ports: ["22"]
        sources: [admins]
        destinations: [prod-servers]
```

### Allow HTTPS in both directions

```yaml
policies:
  - name: allow-https
    rules:
      - name: https
        action: accept
        protocol: tcp
        ports: ["443"]
        bidirectional: true
        sources: [prod-servers]
        destinations: [prod-servers]
```

### Drop all traffic from staging to production

```yaml
policies:
  - name: block-staging
    description: Staging must not reach production
    rules:
      - name: block-all
        action: drop
        protocol: all
        sources: [staging-servers]
        destinations: [prod-servers]
```

### NetBird SSH

```yaml
policies:
  - name: netbird-ssh
    rules:
      - name: ssh
        action: accept
        protocol: netbird-ssh
        sources: [admins]
        destinations: [prod-servers]
```

### UDP port range

```yaml
policies:
  - name: allow-media
    rules:
      - name: media
        action: accept
        protocol: udp
        port_ranges:
          - start: 8000
            end: 8999
        sources: [prod-servers]
        destinations: [prod-servers]
```

### ICMP

```yaml
policies:
  - name: allow-ping
    rules:
      - name: ping
        action: accept
        protocol: icmp
        sources: [admins]
        destinations: [prod-servers]
```

## Drift behavior

| Situation | Status | What happens in `review` mode |
| --- | --- | --- |
| Policy exists and matches | In sync | Nothing. |
| Policy is declared but missing and never applied | Declared new | Created on `apply`. |
| Policy exists live but is not declared | Manual new | Staged as `pending`. Never deleted automatically, even in reject mode. |
| Policy exists but its rules differ | Manual modified | Staged as `pending`. Restored when you discard. |
| Policy was applied before and is now missing | Manual deleted | Staged as `pending`. Recreated when you discard. |

A manual-new policy is deleted only by an explicit
`netstate review --discard <policy>` followed by an `apply`.

## Validation rules

- Policy `name` must be non-empty and unique among policies.
- `rules` must contain exactly one rule.
- Rule `name` must be non-empty.
- `action` must be `accept` or `drop`.
- `protocol` must be one of the five supported values.
- `ports` and `port_ranges` cannot both be set.
- Ports are only valid with `tcp` and `udp`.
- Port values must be between 1 and 65535, with `start <= end`.
- `sources` and `destinations` must each contain at least one group.
- Group names in a rule must not be duplicated.
- Every referenced group must be declared.
- Every `source_posture_checks` name must be declared under `posture_checks:`.
- `"posture_check"` must be in the tool config's `resources` list when a policy
  declares `source_posture_checks`.

## Common mistakes

### Declaring two rules

```yaml
rules:
  - name: ssh
  - name: https
```

This is rejected. Split it into two policies:

```yaml
policies:
  - name: allow-ssh
    rules: [...]
  - name: allow-https
    rules: [...]
```

### Using ports with `all` or `icmp`

```yaml
protocol: all
ports: ["22"]
```

Ports only make sense for `tcp` and `udp`. Use `protocol: tcp` or remove the
ports.

### Referencing an undeclared group

```yaml
sources: [admins]
# groups:
#   - name: admins  # missing
```

Add the group under `groups:`.

### Mixing `ports` and `port_ranges`

Use one form. They mean the same thing, but they cannot be combined in a single
rule.

### Referencing an undeclared posture check

```yaml
source_posture_checks: [corporate-devices]
# posture_checks:
#   - name: corporate-devices  # missing
```

Add the posture check under `posture_checks:` and include `"posture_check"` in
the tool config's `resources` list. See [Posture checks](posture-checks.md).

## CLI examples

Create or reconcile policies:

```sh
netstate apply
```

Preview policy changes:

```sh
netstate plan
```

Adopt a manual policy change:

```sh
netstate review --keep policy/allow-ssh
```

Delete a manual policy that is not declared:

```sh
netstate review --discard policy/allow-ssh
netstate apply
```
