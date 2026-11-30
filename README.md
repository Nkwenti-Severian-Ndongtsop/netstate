
[![CI](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/actions/workflows/ci.yml)


# NetState

Declarative, GitOps-style reconciliation for [NetBird](https://netbird.io).
NetState keeps your NetBird groups, peer membership, and access policies in sync
with YAML in git. Changes made in the dashboard become reviewable events instead
of silent surprises.

<br />

![](./docs/images/banner.png)

## What it does

- Declare `groups`, `peers`, `policies`, `posture_checks`, and `networks` as
  plain YAML.
- Run `netstate apply` to reconcile NetBird with that declaration.
- Detect dashboard changes, record them in a ledger, and stage them as `pending`
  for an explicit `keep` or `discard` decision.
- Produce machine-readable `--json` output and a `--fail-on-pending` exit code
  for CI.
- Run as a short-lived Kubernetes Job through the Helm chart, or as a one-off
  binary anywhere.

## Quick start

```sh
git clone https://github.com/Nkwenti-Severian-Ndongtsop/netstate.git
cd netstate
cargo build --release
export PATH="$PWD/target/release:$PATH"

export NETBIRD_API_TOKEN=<token>
netstate ping
netstate validate examples/valid.yaml
netstate plan examples/valid.yaml
netstate apply examples/valid.yaml
```

Or build the production image:

```sh
docker build -t netstate:local .
docker run --rm -e NETBIRD_API_TOKEN -v "$PWD:/config" netstate:local plan
```

The full walkthrough is in the
[getting started guide](docs/getting-started.md).

## Documentation

The documentation is built with MkDocs Material and lives in [`docs/`](docs/).
It covers installation, concepts, every resource field, the CLI, the Helm
chart, notifications, and troubleshooting.

| I want to... | Read |
| --- | --- |
| Install and run my first reconcile | [Getting started](docs/getting-started.md) |
| Understand declared state, drift, and the ledger | [Concepts](docs/concepts.md) |
| Write `server.yaml` and `netstate.config.json` | [Configuration](docs/configuration/index.md) |
| Look up every group, peer, policy, or posture check field | [Resource reference](docs/resources/index.md) |
| Find a command, flag, or exit code | [CLI reference](docs/cli-reference.md) |
| Deploy with Helm and ArgoCD | [Kubernetes and Helm](docs/deployment/kubernetes.md) |
| Get Discord alerts | [Notifications](docs/deployment/notifications.md) |
| Fix a problem | [Troubleshooting](docs/deployment/troubleshooting.md) |
| See the design | [Architecture](docs/architecture.md) |
| See what is next | [Roadmap](docs/roadmap.md) |
| See what changed | [Changelog](CHANGELOG.md) |

To preview the site locally:

```sh
pip install -r requirements-docs.txt
mkdocs serve
```

## Features

- **Groups.** Declared name, description, and peer membership, fully reconciled.
- **Peers.** Read-only. NetState reconciles group membership against the live
  peer list and never creates or deletes a peer.
- **Policies.** Declared firewall rules with drift detection. NetBird currently
  applies only the first rule of a policy
  ([netbirdio/netbird#3583](https://github.com/netbirdio/netbird/issues/3583)),
  so NetState validates exactly one rule per policy.
- **Posture checks.** Reusable device conditions (client version, OS version,
  location, network range, running process, or certificate) that policies can
  require for their source groups.
- **Networks.** Remote address resources (hosts, subnets, domains) and the
  routers that advertise them, including per-network drift and review.
- **DNS nameserver groups.** UDP resolvers with primary or match-domain routing,
  distributed to declared groups.
- **DNS settings.** The account-level disabled-management group list, as a
  declarative singleton.
- **Setup keys.** Enrollment tokens with auto-assigned groups. Secrets are
  never stored or logged.
- **Ledger.** `state.json` records origin, decision, and history for every
  resource. Inspect it with `netstate history`.
- **Notifications.** New pending manual changes can be posted to a Discord
  webhook. Repeat runs do not notify again.
- **GitOps.** The Helm chart runs reconciliation as an ArgoCD Sync-hook Job with
  a PVC for the ledger.
- **Supply chain.** Multi-arch `scratch` images (`amd64`/`arm64`), SBOM and
  provenance attestations, and keyless cosign signatures for the image and
  chart.

## Local CI check

Before pushing, run the same checks GitHub Actions runs:

```sh
./scripts/ci-check.sh
```

It mirrors the pipeline: fmt, clippy with `-D warnings`, unit tests, end-to-end
tests, and `cargo audit`. Use `--skip-audit` to skip the slow audit step.

## Security

The NetBird API token is read from `NETBIRD_API_TOKEN` (preferred) or the
`netbird.apiToken` field in the tool config. The Discord webhook is read from
`NETSTATE_DISCORD_WEBHOOK` (preferred) or the tool config. Never commit either
value. Use a secret manager or a Kubernetes Secret.

The container image runs as UID 10001, uses a read-only root filesystem in the
chart, drops all capabilities, and needs no Kubernetes RBAC.

## License

See the [license](LICENSE) file.
