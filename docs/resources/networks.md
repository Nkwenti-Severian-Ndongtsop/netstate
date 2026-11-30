# Networks

A NetBird **network** is a named container for remote address resources and the
routers that advertise them. Networks replace the older routes API.

NetState reconciles the network, its nested `resources`, and its nested
`routers` as one unit. With `"network"` in the tool config's `resources`, a
network is created if missing, restored when it drifts, and surfaced for review
when it is created or changed outside the config file.

## Complete example

```yaml
networks:
  - name: office
    description: Office LAN behind the gateway

    resources:
      - name: office-subnet
        description: Office network
        address: 192.168.10.0/24
        enabled: true
        groups:
          - prod-servers

      - name: nas
        description: Office NAS
        address: 192.168.10.20
        enabled: true
        groups:
          - prod-servers

      - name: intranet
        description: Internal site
        address: "*.internal.example.com"
        enabled: true
        groups:
          - ops

    routers:
      - peer: gateway-01
        metric: 100
        masquerade: true
        enabled: true

      - peer_groups:
          - branch-routers
        metric: 200
        masquerade: true
        enabled: true
```

## Fields

### Network

| Field | Type | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string | yes | — | Unique network name. |
| `description` | string | no | `""` | Human description stored in NetBird. |
| `resources` | list | no | `[]` | Address resources exposed by the network. |
| `routers` | list | no | `[]` | Routers that advertise the network. |

### Network resource

| Field | Type | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string | yes | — | Unique name within the network. |
| `description` | string | no | `""` | Human description. |
| `address` | string | yes | — | A host, CIDR subnet, or domain. |
| `enabled` | boolean | no | `true` | Whether the resource is active. |
| `groups` | list of strings | yes | — | Declared group names that may reach the resource. At least one is required. |

### Network router

| Field | Type | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `peer` | string | one of | — | A declared peer name that routes the network. |
| `peer_groups` | list of strings | one of | — | Declared group names used for high availability. |
| `metric` | integer | no | `9999` | Route metric, `1` (highest priority) to `9999` (lowest). |
| `masquerade` | boolean | no | `true` | Whether the router masquerades traffic. |
| `enabled` | boolean | no | `true` | Whether the router is active. |

Exactly one of `peer` or `peer_groups` must be set on each router.

## Address forms

`address` accepts the same forms as the NetBird API:

- A host: `1.1.1.1`, `2001:db8::1`
- A subnet: `192.168.178.0/24`, `2001:db8::/32`
- A domain: `example.com`, `*.example.com`

NetState validates IP addresses and CIDR prefixes locally. Domain names are
accepted as long as they are non-empty and contain no whitespace, matching
NetBird's permissive domain handling.

## References

- `resources[].groups[]` must name a group declared under `groups:`.
- `routers[].peer` must name a peer declared under `peers:`. Peers are never
  created by NetState.
- `routers[].peer_groups[]` must name groups declared under `groups:`.

NetState validates all references before calling the NetBird API.

## Identity and drift

The network is matched by `name`. Resources are matched by `name` within the
network. Routers have no name in the NetBird API, so NetState matches them by
identity:

- a single peer (`peer: gateway-01`), or
- the sorted set of peer groups (`peer_groups: [branch-a, branch-b]`).

Changing a router's peer or peer-group set is therefore a delete plus a create,
not an update. Changing its `metric`, `masquerade`, or `enabled` is an update.

A dashboard change to any field, including descriptions and nested resources or
routers, appears as `network <name>` drift in `plan` and is recorded in the
ledger as pending review. With `manualChanges.mode: reject`, NetState restores
the declared network and deletes live-only resources/routers. A network created
outside the config file is not deleted automatically in reject mode; use
`netstate review --discard network/<name>` to remove it.

Deleting a network in NetBird also deletes its resources and routers. NetState
only deletes a manual network when review resolves it to `discard`.

## Validation rules

- The network name must be non-empty and unique among networks.
- Resource names must be unique within a network.
- `address` must be a valid host, CIDR subnet, or domain.
- Every resource needs at least one group.
- A router must set exactly one of `peer` or `peer_groups`.
- `metric` must be between `1` and `9999`.
- Two routers in one network may not share the same identity.
- All referenced groups and peers must be declared.

## CLI

```sh
netstate validate server.yaml
netstate plan server.yaml
netstate apply server.yaml
netstate review
netstate review --discard network/office
```

Enable the resource in `netstate.config.json`:

```json
{ "resources": ["group", "policy", "network"] }
```

For the Helm chart, add `"network"` to `toolConfig.resources`:

```yaml
toolConfig:
  resources: ["group", "policy", "network"]
```

## Not modeled yet

NetState manages the network, its address resources, and its routers. It does
not yet manage network policy attachments or the flat global routers list.
