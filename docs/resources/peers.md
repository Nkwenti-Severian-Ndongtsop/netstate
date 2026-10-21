# Peers

A NetBird peer is a device enrolled in your network. NetState treats peers as
**read-only**. It reads the live peer list to reconcile group membership, but it
never creates, renames, or deletes a peer.

That design is deliberate. A peer exists because the NetBird agent is installed
on a real device. Creating one from a config file would not make that device
appear.

## Complete example

```yaml
peers:
  - name: alice
    description: Alice's laptop
  - name: bob
    description: Bob's workstation
  - name: web-01
    description: Production web node 1
```

## Fields

| Field | Type | Required | Default | Description |
| --- | --- | --- | --- | --- |
| `name` | string | <span class="ns-pill ns-pill--required">required</span> | none | The peer name. Must be non-empty and unique among declared peers. |
| `description` | string | <span class="ns-pill ns-pill--optional">optional</span> | `""` | Local metadata for humans. Not written to NetBird. |

### `name`

The peer name exactly as it appears in NetBird. NetState matches by name, so a
typo means the peer will not be found.

```yaml
peers:
  - name: alice
```

Names must be unique in the `peers` list. NetBird itself allows duplicate peer
names, but NetState needs an unambiguous name to reconcile membership. If a
declared peer or a declared group member matches more than one live peer, the
run fails fast with an error instead of guessing.

### `description`

A human description. It is stored only in your config file. The NetBird peer API
does not expose a writable description field, so NetState does not send it.

```yaml
peers:
  - name: alice
    description: Alice's laptop
```

## Why peers are read-only

- A peer is enrolled by installing the NetBird agent on a device.
- Deleting a peer from a config file would disconnect a real machine.
- Renaming a peer would break its identity and its group membership.
- NetState focuses on what it can safely own: group membership and policies.

If you need to remove a device, do it in NetBird. Then update the config file so
the declaration matches reality.

## Membership lives on the group

Peers do not have a `groups` field in `server.yaml`. Membership is declared on
the group:

```yaml
groups:
  - name: admins
    peers:
      - alice
      - bob

peers:
  - name: alice
  - name: bob
```

This keeps one source of truth. A peer can belong to many groups without
repeating its configuration.

## Duplicate peer names

NetBird allows two peers to share a name. NetState identifies peers by name, so a
duplicate makes membership ambiguous.

NetState only checks names that the declaration actually uses: declared peers
and declared group members. If one of those names matches more than one live
peer, the run fails with a message like:

```
peer name(s) are ambiguous: raven match(es) more than one live peer.
```

Fix it by renaming the duplicate in NetBird or removing it from the declaration.

## What happens when a peer disappears

If a peer is removed from NetBird, the group membership in NetBird changes. On
the next run, the affected group is classified as **manual modified** and staged
for review.

NetState does not recreate peers. You either enroll the device again or update
the declaration to remove the peer from the group.

## Common mistakes

### Declaring a peer that is not enrolled

Validation accepts the name, but `plan` and `apply` fail because the peer is
missing live. Install the NetBird agent or fix the name.

### Expecting NetState to create a peer

It will not. Peers are devices, not API objects that can be invented safely.

### Relying on a duplicate name

If two devices share a name, NetState cannot tell them apart. Rename one of them
before using that name in a group.

## Related pages

- [Groups](groups.md): membership and drift behavior.
- [Policies](policies.md): rules that reference groups.
