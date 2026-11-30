# Notifications

NetState can alert a chat channel when it finds a **new** manual change that
needs review. Discord is supported today, and the notification layer is ready
for more channels later.

## When a message is sent

A message is sent only when a `plan` or `apply` run newly stages a manual change
as `pending`. A change that is still pending on a later run does not notify
again, so a stuck ledger does not spam the channel.

```text
first run   -> drift detected -> staged pending -> one Discord message
next run    -> still pending  -> no message
reviewed    -> keep/discard   -> resolved
new drift   -> staged pending -> new message
```

## Configure

### Tool config

```json
{
  "manualChanges": { "mode": "review" },
  "notifications": {
    "discord": {
      "webhookUrl": "https://discord.com/api/webhooks/..."
    }
  }
}
```

### Environment variable

```sh
export NETSTATE_DISCORD_WEBHOOK="https://discord.com/api/webhooks/..."
```

`NETSTATE_DISCORD_WEBHOOK` takes precedence over the config file. This is the
recommended way to keep the URL out of git. Blank values are ignored, so an
empty environment variable falls back to the configured URL.

### Kubernetes

Store the URL in a Secret and reference it with `existingSecret`:

```sh
kubectl -n netstate create secret generic netstate-secrets \
  --from-literal=token="$NETBIRD_API_TOKEN" \
  --from-literal=discord-webhook="$NETSTATE_DISCORD_WEBHOOK"
```

The reconcile Job reads `discord-webhook` and exposes it as
`NETSTATE_DISCORD_WEBHOOK`. The key is optional. Omit it to disable
notifications.

## The message

NetState sends a concise Discord embed with the resource type and name, what
drifted, and how to resolve it.

```text
NetState: 3 manual change(s) need review

- group `All`: group 'All' created outside the config file
- group `adguard`: group 'adguard' created outside the config file
- policy `Default`: policy 'Default' created outside the config file

Review with `netstate review`, then accept with
`netstate review --keep <name>` or revert with `--discard <name>`.
```

## Logs

Every run states whether notifications are enabled and what happened.

First run with new changes:

```text
INFO notifications enabled via Discord; posting new pending manual changes count=3
INFO Discord webhook notification delivered
INFO notification sent on Discord for new pending manual changes count=3
```

Repeat run with no new changes:

```text
INFO notifications enabled via Discord; no new pending changes to report
```

No webhook configured:

```text
INFO notifications not configured (no Discord webhook)
```

## Behavior and safety

- **Best effort.** A failed webhook is logged as a warning and never fails the
  reconcile. The ledger already records the change.
- **Dedup by ledger.** Only transitions to `pending` notify. If you resolve a
  change and the same drift appears again, it notifies again.
- **Secrets stay secret.** The webhook URL is read from the environment or the
  config and is redacted from debug logs.
- **Separate from `--fail-on-pending`.** Alerting is the default. Failing the
  sync is an optional CI gate.

## Future channels

The notifier is small and isolated, so adding Slack means a new sender and a new
config entry. The reconciliation engine does not change. See the
[roadmap](../roadmap.md).
