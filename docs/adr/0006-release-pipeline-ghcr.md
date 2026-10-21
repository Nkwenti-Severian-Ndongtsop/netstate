# ADR 0006 — Publish the image and Helm chart to GHCR on a tag

## Context

NetState ships two artifacts: a container image and a Helm chart. We need a
repeatable, low-friction way to publish both, without introducing a separate
package registry or a manual release checklist. The repository is hosted on
GitHub, and the chart already defaults to an image under `ghcr.io`.

Two failure modes matter:

1. **Mutable tags.** Reusing a tag (e.g. always `:0.1.0`) with
   `pullPolicy: IfNotPresent` serves stale images — this was observed on the
   k3s test cluster ([min-resources §7](../kubernetes-minimum-resources.md)).
2. **Divergent versions.** The image tag, chart version, and chart
   `appVersion` drifting apart makes `helm install` pull a non-existent image.

## Decision

Publish both artifacts from a single **tag-driven GitHub Actions workflow**
(`.github/workflows/release.yml`), using **GHCR**:

- Pushing a `vX.Y.Z` tag (or a manual dispatch with a version) builds the image
  from the repo `Dockerfile` and pushes **exactly one immutable tag**:
  `ghcr.io/<owner>/netstate:X.Y.Z`. No floating `latest`.
- The chart is packaged with `--version X.Y.Z --app-version X.Y.Z` and pushed
  as an **OCI artifact** to `oci://ghcr.io/<owner>/charts/netstate`.
- A **GitHub Release** is created with generated notes and the packaged chart
  attached.
- The workflow uses the built-in `GITHUB_TOKEN` (`packages: write`,
  `contents: write`); no personal access token is required.
- GHCR paths are lowercased once in a `version` job so every job agrees.

## Consequences

- `image.tag` defaults to the chart `appVersion`, which equals the release
  version — the image and chart cannot drift within a release.
- Immutable tags make `pullPolicy: IfNotPresent` safe.
- GHCR packages are **private by default**; they must be made public in the
  package settings for anonymous `docker pull` / `helm install`.
- The chart is distributed via OCI, not a Helm repository index. That avoids
  hosting `index.yaml`, at the cost of requiring Helm 3.8+.
- Only `linux/amd64` is built for now. The binary is static, so adding arm64 is
  a build-stage concern, not an architectural one.
- Signing/SBOM attestation is out of scope; a future ADR can add it.
