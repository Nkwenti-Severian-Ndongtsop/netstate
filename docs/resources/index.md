# Resource reference

NetState manages eight NetBird resources. This section is the complete
YAML reference for each one.

| Resource | Managed | Declared under | Purpose |
| --- | --- | --- | --- |
| Group | Yes | `groups:` | A named collection of peers. |
| Peer | No, read-only | `peers:` | A device enrolled in NetBird. |
| Policy | Yes | `policies:` | A firewall rule set that references groups and posture checks. |
| Posture check | Yes | `posture_checks:` | Device conditions a policy can require for its source groups. |
| Network | Yes | `networks:` | Remote address resources and the routers that advertise them. |
| Nameserver group | Yes | `nameserver_groups:` | DNS resolvers distributed to selected groups. |
| DNS settings | Yes | `dns_settings:` | Account-level DNS management switch (singleton). |
| Setup key | Yes | `setup_keys:` | Enrollment token with auto-assigned groups. |

## Dependency order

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

- A group can only reference peers that are declared under `peers:`.
- A policy can only reference groups that are declared under `groups:`.
- A policy can only reference posture checks that are declared under
  `posture_checks:`.
- A network resource can only reference groups that are declared under
  `groups:`. A network router can reference a declared peer or declared peer
  groups.
- A nameserver group's distribution groups must be declared under `groups:`.
- DNS settings' disabled-management groups must be declared under `groups:`.
- Setup keys' auto-assigned groups must be declared under `groups:`.
- NetState validates the whole graph before it calls the NetBird API.

## How to read these pages

Every resource page has the same shape:

1. A complete example with all fields.
2. A field table with type, required or optional, default, and meaning.
3. Detailed notes for each field.
4. Validation rules.
5. Drift behavior, meaning what happens when someone changes it in the
   dashboard.
6. Common mistakes and CLI examples.

<span class="ns-pill ns-pill--required">required</span> means the field must be
present. <span class="ns-pill ns-pill--optional">optional</span> means you can
omit it and NetState will use the default.

## Names

Every resource has a `name`:

- It must be non-empty.
- Any non-empty string is accepted, including spaces, symbols, unicode, and
  slashes. This matches NetBird's own rule.
- Names must be unique within their resource type.
- Names are how NetState matches declared resources to live ones, so changing a
  name is the same as deleting one resource and creating another.

## A complete file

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
        action: accept
        protocol: tcp
        ports: ["22"]
        sources: [admins]
        destinations: [prod-servers]

posture_checks:
  - name: corporate-devices
    description: Corporate devices only
    checks:
      nb_version_check:
        min_version: "0.28.0"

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
  disabled_management_groups:
    - admins

setup_keys:
  - name: ci-runners
    type: reusable
    expires_in: 2592000
    auto_groups: [prod-servers]
    usage_limit: 10
    ephemeral: true
```

## Pages

- [Groups](groups.md): fields, membership, and examples.
- [Peers](peers.md): read-only peers and duplicate-name handling.
- [Policies](policies.md): policies, rules, protocols, ports, and examples.
- [Posture checks](posture-checks.md): device conditions and policy references.
- [Networks](networks.md): address resources, routers, and nested drift behavior.
- [Nameserver groups](nameserver-groups.md): DNS resolvers and distribution groups.
- [DNS settings](dns-settings.md): account-level DNS management switches.
- [Setup keys](setup-keys.md): enrollment tokens, lifecycle, and secret handling.
