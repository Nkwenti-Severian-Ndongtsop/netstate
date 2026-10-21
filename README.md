
[![CI](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/actions/workflows/ci.yml)


# NETSTATE

Declarative state reconciliation for [NetBird](https://netbird.io). netstate keeps
your NetBird organization in sync with YAML checked into git — and makes manual
dashboard changes visible as a reviewable ledger instead of silently overwriting
them.

<br />

![](./docs/images/banner.png)

## What it does

- Declare `groups`, `peers`, and `policies` as plain YAML.
- `netstate apply` reconciles your NetBird org to match that declaration.
- Changes made through the NetBird dashboard are **detected, recorded, and
  staged** for an explicit `keep` / `discard` decision — never silently clobbered.
- CI-safe output: machine-readable `--json` plan/apply documents and a
  `--fail-on-pending` exit code.

## Quick start

A full walkthrough lives in [docs/getting-started.md](docs/getting-started.md).

## Documentation

| Doc | Contents |
| --- | --- |
| [Getting started](docs/getting-started.md) | Install, first reconcile, the manual-change review loop |
| [Config reference](docs/config-reference.md) | `server.yaml` and `netstate.config.json` schema |
| [CLI reference](docs/cli-reference.md) | Every command, flag, exit code, and JSON shape |
| [Concepts](docs/concepts.md) | Declared vs live, the ledger, decisions, and drift detection |
| [Architecture](docs/architecture.md) | Design and module map |
| [Roadmap](docs/roadmap.md) | Version plan |
| [Documentation site](https://nkwenti-severian-ndongtsop.github.io/netstate/) | Rendered MkDocs site (coming soon) |
| [K8s minimum resources](docs/kubernetes-minimum-resources.md) | Cluster size, image, pod resources, PVC, benchmarks |
| [ADRs](docs/adr/README.md) | Architecture Decision Records |

## Features

- **Groups** — declared name + peer membership, fully reconciled.
- **Peers** — read-only; netstate reconciles *membership* of declared groups
  against the live peer list, never creates/deletes peers.
- **Policies** — declared firewall rules with drift detection. NetBird's API
  currently applies only the first rule of a policy
  ([netbirdio/netbird#3583](https://github.com/netbirdio/netbird/issues/3583)),
  so netstate validates **exactly one rule per policy**.
- **Ledger** — `state.json` records origin, decision, and full history per
  resource; inspect with `netstate history`.
- **CI-friendly** — `plan --json` / `apply --json` emit pure JSON on stdout,
  and `apply --fail-on-pending` exits `2` while any manual change is pending.

## Local CI check

Before pushing, run the same checks GitHub Actions runs — locally:

```sh
./scripts/ci-check.sh
```

It mirrors the CI pipeline exactly (fmt, clippy with `-D warnings`, unit
tests, e2e tests, and `cargo audit`). If it prints **ALL CHECKS PASSED**, CI
will be green. Use `--skip-audit` to skip the slow security-audit step.

## Security

The NetBird API token is read from the `NETBIRD_API_TOKEN` environment
variable (preferred) or the `netbird.apiToken` field of the tool config.
Never commit a token to git — keep it in a secret manager or CI secret.

## License

See the [license](LICENSE) file.