# Releasing

Releases are tag-driven and published to GitHub. The container image and the
Helm chart both go to GitHub Container Registry (GHCR), and a GitHub Release is
created with a professional changelog and the packaged chart attached.

The workflow lives in
[`.github/workflows/release.yml`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/blob/main/.github/workflows/release.yml).

## Cut a release

1. Bump the version in **both** manifests. They must match the tag exactly:
   - `Cargo.toml` (`version`)
   - `charts/netstate/Chart.yaml` (`version` and `appVersion`)
2. Let `cargo` refresh `Cargo.lock`, then commit and push.
3. Tag and push:

```sh
git checkout main
git pull
git tag v0.7.0
git push origin v0.7.0
```

Pushing a `v*` tag runs the Release workflow, which:

1. **Verifies the version.** The tag must match `Cargo.toml`, `Cargo.lock`,
   `Chart.yaml` `version`, and `Chart.yaml` `appVersion`. A mismatch fails the
   release before anything is published.
2. Builds the production image from the repo `Dockerfile` and pushes
   `ghcr.io/<owner>/netstate:<version>`.
3. Lints, packages, and pushes the Helm chart to
   `oci://ghcr.io/<owner>/charts/netstate:<version>`.
4. Generates the release notes from the git history with
   [git-cliff](https://git-cliff.org) and publishes a GitHub Release with the
   chart `.tgz` and the full `CHANGELOG.md` attached.
5. Updates `CHANGELOG.md` on `main` so the repository always carries the latest
   generated changelog.

You can also run it manually from **Actions > Release > Run workflow** and enter
a version such as `0.7.0`.

## Changelog

The changelog is generated automatically; never edit `CHANGELOG.md` by hand.
[`cliff.toml`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/blob/main/cliff.toml)
is the source of truth for grouping.

- The release body contains the section for the released version.
- `CHANGELOG.md` contains the full history, grouped by version.
- Commit messages are the input. Both Conventional Commits (`feat:`, `fix:`,
  `docs:`) and the repo's sentence-style messages (`Add ...`, `Fix ...`,
  `Update ...`) are grouped into Added, Changed, Fixed, Removed, Security,
  Documentation, CI, Testing, Release, Maintenance, and Other.
- Every commit is listed with a link to its GitHub diff, so nothing is hidden.

Regenerate locally:

```sh
git cliff --tag v0.7.0 --output CHANGELOG.md          # full history
git cliff --latest --strip all                        # this release's notes
```

## Install a release

Image:

```sh
docker pull ghcr.io/nkwenti-severian-ndongtsop/netstate:0.7.0
```

Chart:

```sh
kubectl create namespace netstate --dry-run=client -o yaml | kubectl apply -f -

kubectl -n netstate create secret generic netstate-secrets \
  --from-literal=token="$NETBIRD_API_TOKEN"

helm upgrade --install netstate \
  oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate \
  --version 0.7.0 \
  --namespace netstate \
  --set existingSecret.name=netstate-secrets
```

Add `--from-literal=discord-webhook="$NETSTATE_DISCORD_WEBHOOK"` to the Secret
for Discord alerts. See [Kubernetes and Helm](kubernetes.md#credentials) for
Secret-manager options.

The chart `appVersion` is set to the release version, so `image.tag` defaults to
the matching image automatically.

## Versioning rules

- The image tag, chart version, chart `appVersion`, `Cargo.toml`, and
  `Cargo.lock` are all set to the Git tag. The release workflow enforces this.
- Tags are immutable. Do not re-push an existing version. Cut a new one.
- `0.1.1` and later include the TLS advisory fixes. Prefer the newest release.
- `0.7.0` is the current release.

## Supply chain

The release pipeline builds `linux/amd64` and `linux/arm64` images, attaches
SBOM and provenance attestations, and signs both the image and the chart with
keyless cosign. See [Supply chain](supply-chain.md) for verification commands.

## Package visibility

The GHCR packages are public, so `docker pull` and `helm pull` work without
authentication:

```sh
docker pull ghcr.io/nkwenti-severian-ndongtsop/netstate:0.7.0
helm pull oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate --version 0.7.0
```

If you fork the project and create new packages, remember that GHCR packages are
private by default. Open each package under the owner's **Packages** tab and
change its visibility to **Public** if you want anonymous pulls.

## Prerequisites in GitHub

- Actions are enabled for the repository.
- The workflow uses the built-in `GITHUB_TOKEN`, which has `packages: write` and
  `contents: write`, plus `id-token: write` for keyless cosign signing. No
  personal token or signing secret is needed.
- For the documentation site, enable **Settings > Pages > Source: GitHub
  Actions**. Pages requires a public repository or a plan that supports Pages
  for private repositories. The Docs workflow builds on every change and deploys
  only when the repository variable `PAGES_ENABLED` is set to `true`.

## What is not automated yet

- A Helm repository index. The chart is distributed as an OCI artifact and is
  signed with cosign.

## Related pages

- [Kubernetes and Helm](kubernetes.md)
- [Performance](performance.md)
