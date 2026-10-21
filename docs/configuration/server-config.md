# Server config reference

The server config is the YAML file that describes your desired NetBird state.
The default name is `server.yaml`, but any `.yaml` or `.yml` file works. You can
also point NetState at a directory and it will merge every YAML file inside.

```sh
netstate ./server.yaml plan
netstate ./config plan
```

## Structure

The file has three optional top-level keys:

```yaml
groups: []
peers: []
policies: []
```

| Key | Type | Required | Default | Purpose |
| --- | --- | --- | --- | --- |
| `groups` | list | no | `[]` | Groups and their peer membership. |
| `peers` | list | no | `[]` | Peer names referenced by groups. |
| `policies` | list | no | `[]` | Access policies that reference groups. |

All three keys may be omitted. An empty file is valid, but it manages nothing.

## Resource order and dependencies

The dependency graph is simple:

```mermaid
flowchart LR
    P["peers"] --> G["groups"]
    G --> R["policies"]
```

- Peers must be declared before groups can reference them.
- Groups must be declared before policies can reference them.
- NetState validates the whole graph before it makes any API call.
- On apply, groups are reconciled first, then policies.

## Names

Every resource has a `name`:

- It must be non-empty.
- NetBird accepts any non-empty string, including spaces, symbols, unicode, and
  slashes. NetState follows the same rule.
- Names must be unique within their kind: no two groups with the same name, no
  two peers with the same name, and no two policies with the same name.

Duplicate names are rejected during validation.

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

peers:
  - name: alice
    description: Alice's laptop
  - name: bob
    description: Bob's laptop
  - name: web-01
    description: Production web node 1
  - name: web-02
    description: Production web node 2

policies:
  - name: allow-ssh
    description: SSH from admins to production
    enabled: true
    rules:
      - name: ssh
        description: TCP 22, inbound to production
        enabled: true
        action: accept
        protocol: tcp
        ports: ["22"]
        bidirectional: false
        sources: [admins]
        destinations: [prod-servers]
```

## Splitting the config across files

A directory is merged into one resource set:

```
config/
  groups.yaml
  peers.yaml
  policies/
    allow-ssh.yaml
    block-staging.yaml
```

References between files work because validation runs after the merge. This is
useful for team ownership or environment-specific files.

## Validation

Run validation before any API call:

```sh
netstate validate
```

It checks:

1. Field-level rules for every group, peer, and policy.
2. Duplicate names within each kind.
3. Duplicate entries inside lists, such as group members or rule sources.
4. The reference graph: group members must be declared peers, and policy sources
   and destinations must be declared groups.
5. The exactly-one-rule-per-policy constraint.

Errors name the resource and explain the problem, so you can fix the YAML
without calling the API.

## Next steps

- [Groups](../resources/groups.md)
- [Peers](../resources/peers.md)
- [Policies](../resources/policies.md)
