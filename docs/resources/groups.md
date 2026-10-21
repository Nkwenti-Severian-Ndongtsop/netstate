# Groups

A NetBird group is a named collection of peers. Groups are the building blocks
of access control: policies reference groups for their sources and
destinations.

NetState manages groups completely. It creates missing groups, restores declared
membership, and flags manual changes for review.

## Complete example

```yaml
groups:
  - name: admins
    description: Administrators
    peers:
      - alice
      - bob

  - name: prod-servers
    description: Production fleet
    peers:
      - web-01
      - web-02

  - name: empty-group
    description: A group with no members yet
    peers: []
```

## Fields

| Field | Type | Required | Default | Description |
| --- | --- | --- | --- | --- |
| `name` | string | <span class="ns-pill ns-pill--required">required</span> | none | The group name. Must be non-empty and unique among groups. |
| `description` | string | <span class="ns-pill ns-pill--optional">optional</span> | `""` | A human description. Recommended, but not required. |
| `peers` | list of strings | <span class="ns-pill ns-pill--optional">optional</span> | `[]` | Peer names that belong to the group. |

### `name`

The name is the identity of the group. NetState uses it to find the matching
live group.

```yaml
groups:
  - name: admins
```

Any non-empty string is valid. Spaces, symbols, unicode, and slashes are
accepted:

```yaml
groups:
  - name: "Platform / SRE"
```

Names must be unique within the `groups` list.

### `description`

A short description of the group. NetState does not write this field back to
NetBird, so it is local metadata for humans.

```yaml
groups:
  - name: admins
    description: People who can manage the network
```

An empty or missing description is allowed, but a description makes reviews and
dashboards easier to understand.

### `peers`

The peer names that belong to this group.

```yaml
groups:
  - name: admins
    peers:
      - alice
      - bob
```

Rules:

- Every name must also be declared under the top-level `peers:` key.
- A name may appear only once in the list.
- Order does not matter. NetState sorts the list before comparing, so reordering
  peers does not count as drift.
- An empty list is valid. It removes all members from the group.

NetState never creates a peer. If a declared peer does not exist in NetBird, the
run fails with a clear message so you can install the NetBird agent or fix the
name.

## Membership is owned by the group

The `peers` list is the single source of truth for membership. If someone adds
or removes a peer in the NetBird dashboard, the live group no longer matches the
declaration. NetState records that as a manual change.

## Drift behavior

| Situation | Status | What happens in `review` mode |
| --- | --- | --- |
| Group exists and members match | In sync | Nothing. |
| Group is declared but missing and was never applied | Declared new | Created on `apply`. |
| Group exists live but is not declared | Manual new | Staged as `pending`. Not deleted until you discard it. |
| Group exists but its members differ | Manual modified | Staged as `pending`. Not overwritten until you discard it. |
| Group was applied before and is now missing | Manual deleted | Staged as `pending`. Not recreated until you discard it. |

In `reject` mode, modified or deleted declared groups are restored, and
manual-new groups are deleted. Manual-new policies are never deleted
automatically.

## Validation rules

- `name` must be non-empty.
- `name` must be unique among groups.
- `peers` entries must be unique within the group.
- Every `peers` entry must be declared under `peers:`.
- A declared peer must exist in NetBird. Duplicate peer names in NetBird are
  rejected when NetState needs to match them.

## Common mistakes

### Forgetting to declare a peer

```yaml
groups:
  - name: admins
    peers: [alice]

# Missing:
# peers:
#   - name: alice
```

Validation fails because `alice` is not declared. Add the peer to the top-level
`peers:` list.

### Adding a peer that is not enrolled in NetBird

Declaring `alice` under `peers:` is not enough. The peer must exist in NetBird
with the same name. NetState does not create peers.

### Using a group before declaring it in a policy

Policies can only reference groups that appear under `groups:`. Validation
catches missing references before any API call.

## CLI examples

Create or reconcile groups:

```sh
netstate apply
```

Preview group changes without applying them:

```sh
netstate plan
```

Adopt a manual group change:

```sh
netstate review --keep group/admins
```

Restore the declared membership:

```sh
netstate review --discard group/admins
```
