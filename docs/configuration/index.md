# Configuration overview

NetState reads two files:

| File | Purpose |
| --- | --- |
| `server.yaml` | The NetBird resources you want. This is your declared state. |
| `netstate.config.json` | How NetState behaves: which resources it manages, how it handles manual changes, where the ledger lives, and how it connects to NetBird. |

They serve different jobs. Keep the server config focused on NetBird resources
and keep secrets and runtime settings in the tool config or environment.

## How paths are resolved

```sh
netstate [--config FILE] [--state-file FILE] [PATH] <command>
```

| Argument | Default | Meaning |
| --- | --- | --- |
| `PATH` | `.` | A YAML file or a directory. A directory is merged from all `.yaml` and `.yml` files. |
| `--config` | `netstate.config.json` | The tool config file. |
| `--state-file` | `state.json` | The ledger file. Overrides `stateFile` in the tool config. |

The positional `PATH` is the first argument, before the command name. For
example:

```sh
netstate ./config plan
netstate --config ./netstate.config.json --state-file ./state.json ./config apply
```

## Directory merging

If `PATH` is a directory, NetState loads every `.yaml` and `.yml` file in it and
merges them into one set of resources. This is useful when different teams own
different files:

```
config/
  groups.yaml
  peers.yaml
  policies/
    allow-ssh.yaml
    block-staging.yaml
```

All files are validated together, so references across files work.

## Environment variables

| Variable | Purpose |
| --- | --- |
| `NETBIRD_API_TOKEN` | NetBird API token. Takes precedence over `netbird.apiToken`. |
| `NETSTATE_DISCORD_WEBHOOK` | Discord webhook URL. Takes precedence over `notifications.discord.webhookUrl`. |

Prefer environment variables or a secret manager for both values. Do not commit
them.

## Next steps

- [Tool config reference](tool-config.md): every setting in
  `netstate.config.json`.
- [Server config reference](server-config.md): the structure of `server.yaml`.
- [Resource reference](../resources/index.md): complete YAML for groups, peers,
  and policies.
