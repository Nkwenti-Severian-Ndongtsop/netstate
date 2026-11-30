# Nameserver groups

A NetBird **nameserver group** distributes DNS resolvers to the peers in a set
of groups. It is either:

- **Primary**: resolves all domains. It must have no `domains` and must not
  enable search domains.
- **Match-domain**: resolves only the listed `domains`. It must have
  `primary: false` and at least one domain.

NetState reconciles nameserver groups when `"nameserver_group"` is in the tool
config's `resources`.

## Complete example

```yaml
nameserver_groups:
  - name: prod-dns
    description: Production resolvers
    nameservers:
      - ip: 8.8.8.8
        port: 53
      - ip: 1.1.1.1
        port: 53
    enabled: true
    groups:
      - prod-servers
    primary: true

  - name: internal-dns
    description: Internal zones
    nameservers:
      - ip: 10.0.0.53
        port: 53
    enabled: true
    groups:
      - prod-servers
    primary: false
    domains:
      - internal.example.com
      - "*.corp.example.com"
    search_domains_enabled: true
```

## Fields

| Field | Type | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string | yes | — | Group name, 1-40 characters, unique among nameserver groups. |
| `description` | string | no | `""` | Human description. |
| `nameservers` | list | yes | — | One to three resolvers. |
| `enabled` | boolean | no | `true` | Whether the group is active. |
| `groups` | list of strings | yes | — | Declared group names whose peers use this nameserver group. |
| `primary` | boolean | no | `false` | Resolve all domains. Mutually exclusive with `domains`. |
| `domains` | list of strings | no | `[]` | Match domains for a non-primary group. Required when `primary` is false. |
| `search_domains_enabled` | boolean | no | `false` | Use match domains as search domains. Only valid with `domains`. |

### Nameserver

| Field | Type | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `ip` | string | yes | — | Resolver IP address. |
| `ns_type` | string | no | `udp` | Transport. NetBird currently supports `udp` only. |
| `port` | integer | no | `53` | Resolver port, 1-65535. |

## Rules

- `nameservers` must contain 1 to 3 unique entries.
- A **primary** group must have an empty `domains` list and
  `search_domains_enabled: false`.
- A **non-primary** group must declare at least one domain.
- Every entry in `groups` must name a group declared under `groups:`.
- `name` must be at most 40 characters (NetBird's API limit).
- Nameserver group names must be unique.

## Drift

Nameserver groups are matched by `name`. NetState compares the description,
nameservers, enabled state, distribution groups, primary flag, domains, and
search-domain flag. Any dashboard change appears as
`nameserver_group <name>` drift in `plan`.

- In `review` mode, drift is staged as pending until you keep or discard it.
- In `reject` mode, drift is restored to the declaration. A nameserver group
  created outside the config is **not** deleted automatically in reject mode;
  use `netstate review --discard nameserver_group/<name>` to remove it.

## CLI

```sh
netstate validate server.yaml
netstate plan server.yaml
netstate apply server.yaml
netstate review
```

Enable the resource:

```json
{ "resources": ["group", "policy", "nameserver_group"] }
```

For Helm:

```yaml
toolConfig:
  resources: ["group", "policy", "nameserver_group"]
```

## Not modeled yet

The account-level DNS settings endpoint
(`PUT /api/dns/settings`, `disabled_management_groups`) is not managed yet.
