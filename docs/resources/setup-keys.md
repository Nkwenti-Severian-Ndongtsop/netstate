# Setup keys

A NetBird **setup key** is an enrollment token. Peers registered with the key
are automatically assigned to the key's `auto_groups`.

NetState manages the key's lifecycle: creation, revocation, and auto-assigned
groups. The plaintext secret is **never stored in the ledger and never logged**.

## Example

```yaml
setup_keys:
  - name: ci-runners
    type: reusable
    expires_in: 2592000
    auto_groups:
      - prod-servers
    usage_limit: 10
    ephemeral: true
    allow_extra_dns_labels: false
    revoked: false
```

## Fields

| Field | Type | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string | yes | — | Unique setup key name. |
| `type` | string | yes | — | `one-off` or `reusable`. |
| `expires_in` | integer | yes | — | Lifetime in seconds, 86400–31536000 (1 day to 1 year). |
| `auto_groups` | list of strings | no | `[]` | Declared group names auto-assigned to enrolled peers. |
| `usage_limit` | integer | no | `0` | Maximum uses; `0` means unlimited. |
| `ephemeral` | boolean | no | `false` | Mark enrolled peers as ephemeral. |
| `allow_extra_dns_labels` | boolean | no | `false` | Allow extra DNS labels on enrolled peers. |
| `revoked` | boolean | no | `false` | Revoke the key. |

Every `auto_groups` entry must name a group declared under `groups:`.

## Create-only fields

The following fields are applied **only when the key is created**. NetBird does
not update them in place, and NetState does not recreate a key automatically:

- `type`
- `expires_in`
- `usage_limit`
- `ephemeral`
- `allow_extra_dns_labels`

Changing one of these in YAML does not rotate or recreate the key. Delete and
re-create it deliberately if you need different immutable settings.

Only `revoked` and `auto_groups` are reconciled on an existing key.

## Secret handling

- The plaintext key is returned by NetBird **only at creation**.
- NetState never writes it to `state.json`, logs, JSON output, or the Helm Job.
- To print a newly created key once to stderr, run interactively with:

  ```sh
  NETSTATE_SHOW_SETUP_KEYS=1 netstate apply server.yaml
  ```

  Do **not** set this in a Kubernetes Job or CI, where stderr is captured in
  logs.
- Without that variable, retrieve the key from the NetBird dashboard.

## Drift and deletion

- A changed `revoked` or `auto_groups` is drift. In `review` mode it is staged
  as pending; in `reject` mode it is restored.
- A setup key created outside the config appears as `setup_key <name>` manual
  drift.
- Reject mode does **not** delete manual setup keys.
- `netstate review --discard setup_key/<name>` deletes the key. This is
  destructive: enrolled peers keep their current configuration, but the token
  stops working.

## CLI

```sh
netstate validate server.yaml
netstate plan server.yaml
netstate apply server.yaml
netstate review
```

Enable the resource:

```json
{ "resources": ["group", "setup_key"] }
```

For Helm:

```yaml
toolConfig:
  resources: ["group", "setup_key"]
```

Do not put `NETSTATE_SHOW_SETUP_KEYS` in the chart's Job environment.
