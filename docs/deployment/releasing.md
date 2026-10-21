# Releasing

Releases are tag-driven and published to GitHub. The container image and the
Helm chart both go to GitHub Container Registry (GHCR), and a GitHub Release is
created with the packaged chart attached.

The workflow lives in
[`.github/workflows/release.yml`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/blob/main/.github/workflows/release.yml).

## Cut a release

```sh
git checkout main
git pull
git tag v0.1.2
git push origin v0.1.2
```

Pushing a `v*` tag runs the Release workflow, which:

1. Builds the production image from the repo `Dockerfile` and pushes
   `ghcr.io/<owner>/netstate:<version>`.
2. Lints, packages, and pushes the Helm chart to
   `oci://ghcr.io/<owner>/charts/netstate:<version>`.
3. Creates a GitHub Release with generated notes and the chart `.tgz` attached.

You can also run it manually from **Actions > Release > Run workflow** and enter
a version such as `0.1.2`.

## Install a release

Image:

```sh
docker pull ghcr.io/nkwenti-severian-ndongtsop/netstate:0.1.1
```

Chart:

```sh
helm upgrade --install netstate \
  oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate \
  --version 0.1.1 \
  --namespace netstate --create-namespace \
  --set existingSecret.name=netstate-secrets
```

The chart `appVersion` is set to the release version, so `image.tag` defaults to
the matching image automatically.

## Versioning rules

- The image tag and the chart version are both set from the Git tag.
- The chart `appVersion` is set to the same version, so the default image tag
  matches.
- Tags are immutable. Do not re-push an existing version. Cut a new one.
- `0.1.1` and later include the TLS advisory fixes. Prefer the newest release.

## Package visibility

The GHCR packages are public, so `docker pull` and `helm pull` work without
authentication:

```sh
docker pull ghcr.io/nkwenti-severian-ndongtsop/netstate:0.1.1
helm pull oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate --version 0.1.1
```

If you fork the project and create new packages, remember that GHCR packages are
private by default. Open each package under the owner's **Packages** tab and
change its visibility to **Public** if you want anonymous pulls.

## Prerequisites in GitHub

- Actions are enabled for the repository.
- The workflow uses the built-in `GITHUB_TOKEN`, which has `packages: write` and
  `contents: write` as declared in the workflow. No personal token is needed.
- For the documentation site, enable **Settings > Pages > Source: GitHub
  Actions**. Pages requires a public repository or a plan that supports Pages
  for private repositories. The Docs workflow builds on every change and deploys
  only when the repository variable `PAGES_ENABLED` is set to `true`.

## What is not automated yet

- Multi-architecture images. The build is `linux/amd64` today. The binary is
  static, so arm64 is a build-stage change, not an architectural one.
- A Helm repository index. The chart is distributed as an OCI artifact instead.
- Image signing and SBOM attestation.

## Related pages

- [Kubernetes and Helm](kubernetes.md)
- [Performance](performance.md)
