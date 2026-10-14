# ADR 0003 — Alert on new pending manual changes via a Discord webhook

- **Status:** Accepted
- **Date:** 2026-10-13

## Context

When NetState detects a manual change made outside the config file (dashboard /
direct API), it stages a `pending` decision in the ledger instead of silently
overwriting it. Someone must notice and decide to **keep** or **discard** it.

The question: *how are pending manual changes surfaced in production?*

The first idea was to make `--fail-on-pending` the default so the ArgoCD sync
turns red until a human reviews. That is a blunt instrument: it blocks every
future sync of the app, turns the whole app "red" for one rogue dashboard edit,
and is easy to ignore if the pipeline is already noisy.

## Decision

When NetState **newly stages** a manual change as `pending` (in review mode),
it posts a concise message to a **Discord webhook**. This is the default
alerting mechanism. `--fail-on-pending` remains available as an opt-in CI gate
but is **not** the default.

Key behaviors:

- **Discord only** for now (a webhook URL). The channel is designed so other
  channels (Slack, email) can be added later.
- The webhook URL comes from `notifications.discord.webhookUrl` in
  `netstate.config.json`, or the `NETSTATE_DISCORD_WEBHOOK` **env var**
  (preferred — the URL is a bearer secret and must never be committed).
- **Notify only on *new* pending changes** — never on every run. A drift that
  was already staged and is still unresolved produces no duplicate alert.
- The message lists the resource kind/name, what changed, and how to review
  (`netstate review --keep <name>` / `--discard <name>`).
- Notifications are **best-effort**: a webhook failure is logged and never
  fails the reconciliation itself.

## Consequences

- **Positive**
  - Manual changes are surfaced as they appear, without blocking future syncs.
  - The "notify once" dedup lives in the ledger's `manual_detected` history
    event — a natural fit with the existing stage logic.
  - Secret handling is clean: env var or config file, never a code change.
- **Negative / trade-offs**
  - A webhook outage means alerts are silently degraded (logged only) — the
    trade-off for not failing reconciliation. Teams that want a hard gate still
    have `--fail-on-pending`.
  - The user must provide a Discord webhook URL to enable alerts.

## Alternatives considered

- **`--fail-on-pending` as default** — rejected; see context.
- **Email / Slack** — deferred; the notification abstraction supports more
  channels, but Discord was the requested channel.
