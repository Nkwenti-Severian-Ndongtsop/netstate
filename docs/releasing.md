# Releasing

Releases are **tag-driven** and published to **GitHub** (GHCR for the image and
the Helm chart, plus a GitHub Release). The workflow lives in
[`.github/workflows/release.yml`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/blob/main/.github/workflows/release.yml).

## Cut a release

```sh
git checkout main
git pull
git tag v0.1.0
git push origin v0.1.0
```

Pushing a `v*` tag runs the **Release** workflow, which:

1. builds the production image from the repo `Dockerfile` (musl → `scratch`)
   and pushes it as `ghcr.io/<owner>/netstate:<version>`;
2. lints, packages, and pushes the Helm chart to
   `oci://ghcr.io/<owner>/charts/netstate:<version>`;
3. creates a GitHub Release with generated notes and the packaged `.tgz`.

You can also run it manually: **Actions → Release → Run workflow**, enter a
version such as `0.1.0`.

!!! warning "Tags are immutable"
    The image and chart are published with the release version only — no
    floating `latest`. Never re-push an existing version; cut a new one. This is
    what makes `image.pullPolicy: IfNotPresent` safe in the chart.

## Install a published release

Image:

```sh
docker pull ghcr.io/nkwenti-severian-ndongtsop/netstate:0.1.0
```

Chart (OCI):

```sh
helm upgrade --install netstate \
  oci://ghcr.io/nkwenti-severian-ndongtsop/charts/netstate \
  --version 0.1.0 \
  --namespace netstate --create-namespace \
  --set existingSecret.name=netstate-secrets
```

The chart's `appVersion` is set to the release version, so `image.tag` defaults
to the matching image automatically.

## Make the packages public

GHCR packages are **private by default**, even when the repository is public.
After the first release, open each package under the owner's *Packages* tab
(`netstate` image and `charts/netstate`) → *Package settings* → *Change
visibility* → **Public**. Otherwise `docker pull` / `helm install` from outside
your account will fail with `unauthorized`.

## Prerequisites in GitHub

- Actions are enabled for the repository.
- The workflow's built-in `GITHUB_TOKEN` has `packages: write` (declared in the
  workflow) — no personal token is required.
- For GitHub Pages docs, enable *Settings → Pages → Source: GitHub Actions*
  (see [`.github/workflows/docs.yml`](https://github.com/Nkwenti-Severian-Ndongtsop/netstate/blob/main/.github/workflows/docs.yml)).

## Versioning

The chart version and `appVersion` are both set to the release version at
package time, so:

- image tag = `0.1.0`
- chart version = `0.1.0`
- chart `appVersion` = `0.1.0` (the default image tag)

Keep `Chart.yaml`'s checked-in version in sync with the next planned release;
the workflow overrides it from the tag when packaging.

## What's not automated yet

- Multi-arch images (currently `linux/amd64`). The Rust binary is static, so
  adding `linux/arm64` only needs a cross toolchain in the build stage.
- Publishing the chart to a Helm repository index (the OCI registry is used
  instead).
- Signing / SBOM attestation.
