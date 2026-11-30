# Server config reference

The server config is the YAML file that describes your desired NetBird state.
The default name is `server.yaml`, but any `.yaml` or `.yml` file works. You can
also point NetState at a directory and it will merge every YAML file inside.

```sh
netstate ./server.yaml plan
netstate ./config plan
```

## Structure

The file has eight optional top-level keys:

```yaml
groups: []
peers: []
policies: []
posture_checks: []
networks: []
nameserver_groups: []
dns_settings: {}
setup_keys: []
```

| Key | Type | Required | Default | Purpose |
| --- | --- | --- | --- | --- |
| `groups` | list | no | `[]` | Groups and their peer membership. |
| `peers` | list | no | `[]` | Peer names referenced by groups and network routers. |
| `policies` | list | no | `[]` | Access policies that reference groups and posture checks. |
| `posture_checks` | list | no | `[]` | Device conditions that policies can require. |
| `networks` | list | no | `[]` | Remote address resources and the routers that advertise them. |
| `nameserver_groups` | list | no | `[]` | DNS resolvers distributed to selected groups. |
| `dns_settings` | object | no | absent | Account-level DNS settings singleton. |
| `setup_keys` | list | no | `[]` | Enrollment tokens and their auto-assigned groups. |

All eight keys may be omitted. An empty file is valid, but it manages nothing.

## Resource order and dependencies

The dependency graph is simple:

```mermaid
flowchart LR
    P["peers"] --> G["groups"]
    G --> R["policies"]
    C["posture checks"] --> R
    P --> N["networks"]
    G --> N
    G --> D["nameserver groups"]
    G --> S["DNS settings"]
    G --> K["setup keys"]
```

- Peers must be declared before groups can reference them.
- Groups must be declared before policies can reference them.
- Posture checks must be declared before policies can reference them.
- Network resources may only reference declared groups; network routers may
  reference a declared peer or declared peer groups.
- Nameserver groups may only distribute to declared groups.
- DNS settings may only disable management for declared groups.
- Setup keys may only auto-assign declared groups.
- NetState validates the whole graph before it makes any API call.
- On apply, posture checks and groups are reconciled before setup keys, DNS
  settings, nameserver groups, networks, and policies.

## Names

Every resource has a `name`:

- It must be non-empty.
- NetBird accepts any non-empty string, including spaces, symbols, unicode, and
  slashes. NetState follows the same rule.
- Names must be unique within their resource type: no two groups with the same name, no
  two peers with the same name, and no two policies with the same name. Network
  resource names must be unique within their network; routers are matched by
  peer or peer-group identity, so duplicates are rejected. Nameserver group
  names are unique among nameserver groups.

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
    source_posture_checks:
      - corporate-devices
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

posture_checks:
  - name: corporate-devices
    description: Recent client and approved OS
    checks:
      nb_version_check:
        min_version: "0.28.0"
      os_version_check:
        linux:
          min_kernel_version: "5.10"

networks:
  - name: office
    description: Office LAN
    resources:
      - name: office-subnet
        address: 192.168.10.0/24
        groups: [prod-servers]
    routers:
      - peer: web-01
        metric: 100

nameserver_groups:
  - name: prod-dns
    description: Production resolvers
    nameservers:
      - ip: 8.8.8.8
        port: 53
    groups: [prod-servers]
    primary: true

dns_settings:
  disabled_management_groups: [admins]

setup_keys:
  - name: ci-runners
    type: reusable
    expires_in: 2592000
    auto_groups: [prod-servers]
    usage_limit: 10
    ephemeral: true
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

1. Field-level rules for every group, peer, policy, and posture check.
2. Duplicate names within each resource type.
3. Duplicate entries inside lists, such as group members or rule sources.
4. The reference graph: group members must be declared peers, policy sources
   and destinations must be declared groups, and policy posture checks must be
   declared posture checks.
5. The exactly-one-rule-per-policy constraint.
6. The posture check requirements: at least one check, valid CIDR ranges, and
   valid country codes.

Errors name the resource and explain the problem, so you can fix the YAML
without calling the API.

## Next steps

- [Groups](../resources/groups.md)
- [Peers](../resources/peers.md)
- [Policies](../resources/policies.md)
- [Posture checks](../resources/posture-checks.md)
