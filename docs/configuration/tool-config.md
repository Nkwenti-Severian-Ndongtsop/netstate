# Tool config reference

The tool config is a JSON file, usually called `netstate.config.json`. It
controls how NetState runs. If the file is missing, NetState uses safe defaults
and still works.

```sh
netstate --config ./netstate.config.json ./server.yaml plan
```

## Minimal example

```json
{
  "resources": ["group", "posture_check", "policy"],
  "manualChanges": { "mode": "review" },
  "stateFile": "state.json"
}
```

## Full example

```json
{
  "resources": ["group", "posture_check", "policy"],
  "manualChanges": { "mode": "review" },
  "stateFile": "state.json",
  "netbird": {
    "managementUrl": "https://api.netbird.io",
    "apiToken": "do-not-commit-this"
  },
  "notifications": {
    "discord": {
      "webhookUrl": "https://discord.com/api/webhooks/..."
    }
  }
}
```

## Settings

### `resources`

<span class="ns-pill ns-pill--optional">optional</span>

**Type:** array of strings  
**Default:** `[]`  
**Values:** `"group"`, `"posture_check"`, `"policy"`, `"network"`, `"nameserver_group"`, `"dns_settings"`, `"setup_key"`

The resource kinds NetState manages.

```json
{ "resources": ["group", "posture_check", "policy"] }
```

An empty list means NetState manages nothing. This is the default, so you must
opt in.

Peers are always read-only. NetState reads them to reconcile group membership,
but it never creates or deletes them. You may include `"peer"` without an error,
but it has no effect.

The recommended value is `["group", "posture_check", "policy"]` when you manage
posture checks, or `["group", "policy"]` otherwise. Add `"network"` to manage
NetBird networks, their address resources, and their routers. A policy that
declares `source_posture_checks` requires `"posture_check"` in this list;
network and policy references must resolve to declared groups/peers. Add
`"nameserver_group"` to manage DNS nameserver groups, and `"dns_settings"` for
the account-level DNS singleton. NetState refuses to reconcile a declaration
whose dependencies are out of scope rather than silently dropping references.

### `manualChanges.mode`

<span class="ns-pill ns-pill--optional">optional</span>

**Type:** string  
**Default:** `"review"`  
**Values:** `"review"`, `"reject"`

How `apply` treats changes made outside the config file.

| Mode | Behavior |
| --- | --- |
| `review` | Stage manual changes as `pending` and leave the live resource alone until a human runs `review --keep` or `review --discard`. |
| `reject` | Revert manual changes automatically. Modified or deleted declared resources are restored. Manual-new groups are deleted. Manual-new policies are never deleted automatically. |

`review` is the safe default and the recommended mode for teams.

```json
{ "manualChanges": { "mode": "review" } }
```

### `stateFile`

<span class="ns-pill ns-pill--optional">optional</span>

**Type:** string  
**Default:** `"state.json"`

The path to the review ledger. The `--state-file` flag overrides this value.

```json
{ "stateFile": "/state/state.json" }
```

In Kubernetes, mount a persistent volume and point this at it. The ledger is a
few KB per resource, but it must survive restarts.

### `netbird.managementUrl`

<span class="ns-pill ns-pill--optional">optional</span>

**Type:** string  
**Default:** `"https://api.netbird.io"`

The NetBird management API base URL. Set this only for a self-hosted NetBird
installation.

```json
{ "netbird": { "managementUrl": "https://netbird.example.com" } }
```

### `netbird.apiToken`

<span class="ns-pill ns-pill--optional">optional</span>

**Type:** string  
**Default:** none

The NetBird API token. The `NETBIRD_API_TOKEN` environment variable takes
precedence.

```json
{ "netbird": { "apiToken": "nbp_..." } }
```

Prefer the environment variable or a secret manager. Do not commit a real token.

### `notifications.discord.webhookUrl`

<span class="ns-pill ns-pill--optional">optional</span>

**Type:** string  
**Default:** none

The Discord webhook URL for new pending manual changes. The
`NETSTATE_DISCORD_WEBHOOK` environment variable takes precedence.

```json
{
  "notifications": {
    "discord": { "webhookUrl": "https://discord.com/api/webhooks/..." }
  }
}
```

A webhook URL is a secret. Prefer the environment variable. See
[Notifications](../deployment/notifications.md) for the message format, dedup
behavior, and Kubernetes setup.

## Environment variables

| Variable | Overrides | Purpose |
| --- | --- | --- |
| `NETBIRD_API_TOKEN` | `netbird.apiToken` | NetBird API token. |
| `NETSTATE_DISCORD_WEBHOOK` | `notifications.discord.webhookUrl` | Discord webhook URL. |

Blank values are ignored, so an empty environment variable falls back to the
config file.

## Security

- Never commit `netbird.apiToken` or a Discord webhook URL.
- Use `NETBIRD_API_TOKEN` in CI and Kubernetes Secrets.
- The token is redacted from debug logs.
- The webhook URL is redacted from debug logs.

## Validation

NetState validates `manualChanges.mode` when it loads the file. An unknown mode
is an error:

```
invalid field in config: netstate.config.json
  field: manualChanges.mode
  reason: expected "review" or "reject", got "auto"
```

Other JSON errors are reported with the file path and a parser message.
