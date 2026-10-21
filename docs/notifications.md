# Notifications

NetState can alert a chat channel when it detects a **new** manual change that
needs review. **Discord** is supported today; the notification layer is
deliberately channel-ready so Slack can be added later
([ADR 0003](adr/0003-discord-webhook-notifications.md)).

## What triggers a message

A message is sent only when a `plan`/`apply` run **newly stages** a manual
change as `pending` — i.e. the ledger did not already record it as pending. A
change that is still awaiting review on a later run does **not** notify again,
so a stuck ledger never spams the channel.

```
first run  → drift detected → staged pending → one Discord message
next run   → still pending  → no message ("no new pending changes to report")
reviewed   → keep/discard   → resolved
new drift  → staged pending → new message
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

### Environment variable (preferred)

```sh
export NETSTATE_DISCORD_WEBHOOK="https://discord.com/api/webhooks/..."
```

`NETSTATE_DISCORD_WEBHOOK` takes precedence over the config file and is the
recommended way to keep the URL out of git. Blank values are ignored, so an
empty environment variable falls back to the configured URL.

### Kubernetes

In the Helm chart, store the URL in the Secret and reference it with
`existingSecret`:

```sh
kubectl -n netstate create secret generic netstate-secrets \
  --from-literal=token="$NETBIRD_API_TOKEN" \
  --from-literal=discord-webhook="$NETSTATE_DISCORD_WEBHOOK"
```

The reconcile Job reads `discord-webhook` and exposes it as
`NETSTATE_DISCORD_WEBHOOK`. The key is optional — omit it to disable
notifications.

## The message

A concise Discord embed lists the resource kind and name, what drifted, and how
to resolve it:

```
NetState: 3 manual change(s) need review

• group `All` — group 'All' created outside the config file
• group `adguard` — group 'adguard' created outside the config file
• policy `Default` — policy 'Default' created outside the config file

Review with `netstate review`, then accept with
`netstate review --keep <name>` or revert with `--discard <name>`.
```

## Logs

Every run states whether notifications are enabled and what happened:

```
INFO notifications enabled via Discord; posting new pending manual changes count=3
INFO Discord webhook notification delivered
INFO notification sent on Discord for new pending manual changes count=3
```

On a repeat run:

```
INFO notifications enabled via Discord; no new pending changes to report
```

## Behaviour and safety

- **Best-effort.** A failed webhook is logged (`warn`) and never fails the
  reconcile — the ledger already records the change.
- **Dedup by ledger.** Only transitions to `pending` notify. Resolving and
  re-detecting the same drift notifies again, as it should.
- **Secrets stay secret.** The webhook URL is read from the env var/config and
  is redacted from debug logs.
- **`--fail-on-pending` is separate.** It stays an optional CI gate; the
  default is to alert, not to fail the sync.

## Future channels

The notifier is built around a small internal interface, so adding Slack means
a new sender plus config resolution — not a change to the reconciliation
engine. Track it in the [roadmap](roadmap.md).
