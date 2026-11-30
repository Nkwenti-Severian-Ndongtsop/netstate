# DNS settings

`dns_settings` is an account-level singleton. It controls which declared groups
have NetBird DNS management disabled. Declare it at most once; the config loader
rejects a duplicate in a multi-file config directory.

```yaml
dns_settings:
  disabled_management_groups:
    - ops
```

## Fields

| Field | Type | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `disabled_management_groups` | list of strings | no | `[]` | Declared group names whose DNS management is disabled. |

Every entry must name a group declared under `groups:`.

## Semantics

DNS settings always exist server-side, so the first apply writes the declared
value even though no object is created. A declared value that differs from live
settings is classified as:

- **First declaration** when the ledger has never applied the singleton: apply
  writes it without a review decision.
- **Drift** after a successful apply: the change is staged as `pending` in
  review mode and restored in reject mode.

An empty declaration (`disabled_management_groups: []`) is valid and clears the
list.

## CLI

```sh
netstate validate server.yaml
netstate plan server.yaml
netstate apply server.yaml
netstate review
```

Enable the resource:

```json
{ "resources": ["group", "dns_settings"] }
```

For Helm:

```yaml
toolConfig:
  resources: ["group", "dns_settings"]
```
