# Supply chain

Every release publishes:

- **Multi-architecture images** for `linux/amd64` and `linux/arm64`.
- **SBOM and provenance attestations** attached to the OCI image manifest by
  BuildKit.
- **Keyless cosign signatures** for both the image and the Helm chart, issued
  through GitHub Actions OIDC (Fulcio/Rekor). No long-lived signing key is
  stored.

## Verify the image signature

```sh
IMAGE=ghcr.io/nkwenti-severian-ndongtsop/netstate:0.7.0

cosign verify "$IMAGE" \
  --certificate-identity-regexp \
    'https://github.com/Nkwenti-Severian-Ndongtsop/netstate/.github/workflows/release.yml@refs/(tags/v.*|heads/main)' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

The identity must match the workflow that produced the release. A valid output
confirms the image was built by this repository's `release.yml`.

!!! note "Manual recovery runs"
    Tag-driven releases use the `refs/tags/v*` identity. `0.7.0` was rebuilt
    through `workflow_dispatch` to fix chart signing, so its identity is
    `refs/heads/main`; the regexp above accepts both.

## Platforms and attestations

```sh
docker buildx imagetools inspect "$IMAGE"
```

The output lists the `linux/amd64` and `linux/arm64` manifests and the attached
SBOM/provenance attestations. Pull a specific architecture with:

```sh
docker pull --platform linux/arm64 "$IMAGE"
```

## Verify the chart signature

```sh
CHART=ghcr.io/nkwenti-severian-ndongtsop/charts/netstate:0.7.0

cosign verify "$CHART" \
  --certificate-identity-regexp \
    'https://github.com/Nkwenti-Severian-Ndongtsop/netstate/.github/workflows/release.yml@refs/(tags/v.*|heads/main)' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

## Notes

- Keyless verification needs network access to Fulcio/Rekor.
- The workflow requests `id-token: write` only; no signing secret is configured.
- The Helm chart is distributed as an OCI artifact, not a classic chart
  repository index.
