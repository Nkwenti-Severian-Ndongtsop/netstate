# Changelog

All notable changes to NetState are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

This file is generated automatically by [`git-cliff`](https://git-cliff.org) from
the git history. Do not edit it by hand: commit messages are the source of truth.

## [Unreleased]

### Fixed

- Authenticate cosign for chart signing and sign by digest _(release)_ ([`17522fc`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/17522fcf391d999d472c8a9d9b14004d9b539626))

## [0.7.0] - 2026-11-30

### Added

- Multi-arch signed images and posture scope hardening _(release)_ ([`2308857`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/23088579ba82806361d3bec82faf03b8c7992898))

## [0.6.0] - 2026-11-27

### Added

- Reconcile NetBird setup keys without storing secrets _(setup-keys)_ ([`689530e`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/689530e18d6bce4563bec747c21eaf1c4f229753))

## [0.5.0] - 2026-11-27

### Added

- Reconcile account-level DNS settings _(dns-settings)_ ([`f5d2d49`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/f5d2d4922a0afbb492dfaf6a30fc41a09ff343aa))

## [0.4.0] - 2026-11-27

### Added

- Add DNS nameserver group reconciliation _(nameserver-groups)_ ([`7eb07ea`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/7eb07ea3e5f533f1d614ac76119bd465a9c01fab))

## [0.3.0] - 2026-11-27

### Added

- Add NetBird network reconciliation _(networks)_ ([`99f3a03`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/99f3a03d8242618d5ede6d6b29d7cbd5e8a8eea0))

## [0.2.0] - 2026-11-26

### Added

- Add posture checks and modularize the reconciliation engine ([`481781b`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/481781bbfe999abde6e97cbe2b7b90afe406b317))

### Documentation

- Rewrite and restructure documentation for production use ([`eb5f0e5`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/eb5f0e56f875505c9507a217adc18cec882b2b41))
- Simplify the documentation footer and fix link colors ([`c0f3461`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/c0f34617bfdfd3981a98f0d865cba6ffebf136f2))

### Fixed

- Patch url, rustix, and tokio security advisories _(deps)_ ([`e859f12`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/e859f12998b5392c1874d4bb3fdb268f7747c501))

### Release

- Prepare v0.2.0 with automated changelog and release guards _(release)_ ([`34b3e76`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/34b3e768242ccbde7e4827de6cdf1da6dde8d413))

### Removed

- Remove the private-registry image export workflow ([`5eef450`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/5eef450802916a2313b60737a83b298f894a3038))

## [0.1.1] - 2026-10-21

### Changed

- Build docs without requiring Pages; add image export utility ([`a282cde`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/a282cde29b133eba46283be9910f6ceb84131095))

### Release

- Release 0.1.1: fix TLS advisories and docs build ([`11ec96f`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/11ec96f64073da44f81bdc258430c4440d957219))

## [0.1.0] - 2026-10-21

### Added

- Implement code changes to enhance functionality and improve performance ([`f2b3e6c`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/f2b3e6c14b30ab8447de113f0dbc55a08eb64d31))
- Add initial Cargo.toml configuration with dependencies ([`7e21f52`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/7e21f52cd129714049a1f68f95108885bc33327d))
- Add example YAML files for group configurations ([`ad06940`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/ad06940bd4cdbb832ddd5fc938237b9e3f6dce6c))
- Add .config.json to .gitignore to prevent tracking of configuration files ([`a0d164b`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/a0d164b8415668acb22fd343bdd9d4ea185b08c8))
- Implement NetBird API client and error handling, add configuration structures, and set up CLI commands ([`5031883`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/5031883d11b496d6971edcbe9efef81b780ea951))
- Add dead code allowances and update banner color in various modules ([`b8fb430`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/b8fb43003c1e25551c232752ad1adbea53c93d70))
- Add v0.2 diff engine and reviewable state ledger ([`e8cfff4`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/e8cfff4f805db36c744d322b8a2be140c8715bd2))
- Add v0.3 peer-membership reconciliation and modularize engine/cli modules ([`1dea26e`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/1dea26e04d1a9767bfba95176cc19510c5fd935f))
- Add v0.4 policy reconciliation with kind-agnostic engine ([`f0408c0`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/f0408c0f7621ea0252b6196661e487badcc14426))
- Humanize Discord notifications, log notification state, and benchmark the chart on-cluster ([`f1420bc`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/f1420bc21b608ebdf4415bc40c5a68c3f0c9d663))

### CI

- Update CI workflow to run all tests instead of only library tests ([`574db43`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/574db43ed510c5c8d90ede589ef25ce42dbd8b02))
- Update CI workflow to use actions/checkout@v5 and enhance validation output ([`1f24263`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/1f24263a33349362a96c6c3f627db84919cd6fbd))
- Add v0.5 hardening: history, CI output, and parallel apply writes ([`02a0db5`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/02a0db5e0fc7d8386946bc2e30021964701bf02c))
- Add NetBird parity, API error hardening, ping command, debug logging, and local CI check ([`95a1d67`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/95a1d6767b27698697d112a1e42d4661fd632272))
- Add GHCR release pipeline for the image and Helm chart ([`4c605da`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/4c605dab92a761a1139015e1811b39d10e5aba35))

### Changed

- Update .gitignore to include /target directory ([`39ed188`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/39ed18873424a441104bc766fc740a806a949918))
- Enhance startup banner styling with new colors and bold formatting ([`8025278`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/8025278d51fd9ab494eac04976da15b1973ffe3a))
- Update help output validation to check for partial match ([`9fe9e20`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/9fe9e20f7dc0bb5ac9cc847d42578818ff090b48))
- Refactor banner display to use build-time configurable version and creator ([`29f336c`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/29f336c9bb2a896f295a9f34139954d72311c3b7))
- Helm chart config ([`932fc0c`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/932fc0c2d0caa04a505c9a8f138997628c7ca410))
- Run the reconcile Job without --json so logs show the banner ([`265b686`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/265b686f000b7d3d600556264ecbf5bf467a8e67))

### Documentation

- Add architecture documentation for NetState project ([`40ce054`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/40ce054b149e3f2d370c49a80acaf600534d4227))
- Add release roadmap documentation for NetState project ([`44c2759`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/44c2759263bafab9f8173ef80ffeac5667ef2780))
- Add vision and problem statement documentation for NetState project ([`c537cc9`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/c537cc963cc4121ee6f33dbc67bf54c717c1289d))
- Add rustls-based static Docker image and ArgoCD deployment design ([`ceddca2`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/ceddca24ad6e07e18585b5fd964f0860ee1fc160))
- Add Kubernetes minimum-resources doc and cluster-test readiness notes ([`9039f03`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/9039f031ff642786e90961089abb1aa9d6970d2e))
- Add MkDocs documentation site and record Docker image verification ([`fe21d61`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/fe21d61eb207981f268c851b625e5f2d2a3cd796))

### Other

- Initial commit ([`ffd2193`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/ffd219348cbebf28d6e29dd84ba7b65db80108f6))

### Removed

- Remove error logging from validation failure and main error handling ([`442abb1`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/442abb1f9ab7e3b0ba5b6eae9018c2f232e5a6cd))

### Security

- Update rustls to version 0.23.45 and update checksum ([`d5279e8`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/d5279e85207517c1fea1e45f180212a7eebf2103))

### Testing

- Add CI workflow, implement error handling, and enhance resource validation tests ([`4041438`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/4041438673d093a4a84a431c613bd2c7ab08d458))
- Add create-recovery and rerun-safety tests for v0.5 ([`1c5bc52`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/1c5bc526f55f5f72b6d9a9991a6b41b6da5f258a))
- Add comprehensive tests for engine functionality and resource validation ([`7f5fc91`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/commit/7f5fc91565cca81bd371aea5cf6d6be45e16f3d8))

---
_Published automatically by the NetState release pipeline._

