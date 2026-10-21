# Getting started

This guide walks through installing netstate, declaring your first resources,
and running the manual-change review loop that protects your live NetBird
organization.

## 1. Build

```sh
git clone <repo>
cd netstate
cargo build --release
export PATH="$PWD/target/release:$PATH"
```

The result is a single `netstate` binary (Linux/macOS/Windows), no runtime
dependencies.

!!! tip "Prefer containers?"
    The repo's `Dockerfile` produces a **7.93 MB** `scratch` image containing
    only the static binary. Build it and mount your config at `/config` (the
    image's working directory):

    ```sh
    docker build -t netstate:local .
    docker run --rm \
      -e NETBIRD_API_TOKEN \
      -v "$PWD:/config" \
      netstate:local plan
    ```

    See [Kubernetes & Helm](kubernetes.md) for running it in a cluster.

## 2. Create an API token

In the NetBird dashboard (*Account → Personal access tokens*), create a token.
Treat it like a password: keep it out of git, pass it via the environment.

```sh
export NETBIRD_API_TOKEN=<token>
```

The token can also live in `netbird.apiToken` in the tool config, but the
environment variable always takes precedence. See [Config reference →
Tool config](config-reference.md#tool-configuration).

## 3. Write a tool config

Create `netstate.config.json` in your working directory:

```json
{
  "manualChanges": { "mode": "review" },
  "resources": ["group", "peer", "policy"],
  "stateFile": "state.json"
}
```

If the file is missing, defaults are used: mode `review`, no managed resources,
ledger at `state.json`. The file can point any command at it with `--config`.

## 4. Declare state

Write `server.yaml` — the declarative source of truth:

```yaml
groups:
  - name: admins
    description: Administrators
    peers: []

  - name: prod-servers
    description: Production fleet
    peers: []

peers: []
policies: []
```

`peers:` must contain every peer name referenced by `groups[].peers`. netstate
never creates or deletes peers — a peer is installed through the NetBird agent —
but it reconciles each declared group's membership against the live peer list,
so a `groups[].peers` entry the dashboard removed is drift, not freedom.

> Instead of a single file you can point netstate at a **directory**: every
> `.yaml` / `.yml` file is loaded and merged, which is convenient for splitting
> state by team or environment.

## 5. Validate without touching the API

```sh
netstate validate
```

This checks field-level rules, duplicate names, and the whole reference graph
(policies → groups, groups → peers) before any byte reaches NetBird.

## 6. Preview with `plan`

`plan` compares declared state against the live org, writes nothing, and shows
you what `apply` would do:

```sh
netstate plan
```

```
plan:
  = group admins          in sync
  = group prod-servers    in sync
```

`plan` also *stages* any manual changes it discovers as `pending` in the ledger,
so they show up for review (see step 8).

## 7. Apply declared state

```sh
netstate apply
```

```
= group admins          already in sync
= group prod-servers    already in sync
apply summary: 0 added, 2 in sync, 0 deleted, 0 kept, 0 pending review
```

Declared-but-missing groups are created; peer lists are reconciled. Nothing in
your config is ever deleted without an explicit review decision (step 8).

## 8. The manual-change review loop

Now force a manual change: from the NetBird dashboard, edit the `admins` group
(remove a peer, change its membership). Run `plan`:

```
  ! group admins          PENDING — created outside the config file
```

Plan recorded the drift as a pending manual change instead of overwriting it.
Decide what to do:

```sh
netstate review                      # list everything awaiting a decision
netstate review --keep admins        # adopt the manual change
netstate review --discard admins     # revert to the declared state
```

`keep` says: *"I made this from the dashboard and I want it to stay."* From then
on netstate treats the live state as the source of truth and stops flagging it.

`discard` says: *"This drift was a mistake — put it back."* The next `apply`
restores the declared state.

You can resolve everything at once with `--keep-all` / `--discard-all`, use
kind-qualified keys (`group/admins`, `policy/allow-ssh`) to disambiguate, and
re-decide at any time.

## 9. Inspect history

```sh
netstate history
```

lists every ledger entry with its timestamps and events (`apply`,
`manual_detected`, `keep`, `discard`). `netstate history --manual-kept` is the
CI-useful question: *"which manual resources have been adopted so far?"*

## 10. Rules that protect you

- **Manual-new groups** are deleted by `apply` in `reject` mode, but only
  after you confirm. Manual-new **policies are never auto-deleted** — a
  firewall rule vanishing because a config forgot it is too dangerous. Policies
  are removed only by an explicit `review --discard`.
- **Policies declare exactly one rule.** NetBird's API only applies the first
  rule of a policy
  ([netbirdio/netbird#3583](https://github.com/netbirdio/netbird/issues/3583));
  netstate rejects multi-rule policies up front so you can't be surprised.
- Re-running `apply` is a no-op when everything is in sync — the tool is safe
  for cron and CI.

## 11. When something isn't working

Start with `netstate ping` — it isolates network/credential problems from
config problems in one command.

For deeper diagnosis, raise the log level with `RUST_LOG`:

```sh
RUST_LOG=debug netstate plan      # why is my group showing as drift?
RUST_LOG=trace netstate apply     # see the exact API request/response payloads
```

Levels: `error` → `warn` (default) → `info` → `debug` → `trace`.

## Next

- Full schema: [Config reference](config-reference.md)
- Every command and flag: [CLI reference](cli-reference.md)
- The engine model in depth: [Concepts](concepts.md)