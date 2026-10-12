# syntax=docker/dockerfile:1
#
# netstate — declarative state reconciliation for NetBird.
#
# Multi-stage build producing the smallest possible production image.
#
# The binary is built against musl (Alpine) with rustls TLS, so it is fully
# static: no glibc, no OpenSSL, and no system CA bundle (rustls embeds its own
# root certificates). The runtime stage is therefore `scratch` — it contains
# ONLY the binary and nothing else. Config and state are mounted in at runtime.

# ---- Build stage ----------------------------------------------------------
# Alpine uses musl, so `cargo build --release` yields a static binary.
FROM rust:1.94-alpine AS builder

# Build-time banner metadata (mirrors the CLI's NETSTATE_VERSION/CREATOR).
ARG NETSTATE_VERSION=0.1.0
ARG NETSTATE_CREATOR="Nkwenti Severian N."

RUN apk add --no-cache musl-dev

WORKDIR /app

# Copy manifests first so dependency layers are cached across rebuilds.
COPY Cargo.toml Cargo.lock ./
COPY src ./src

# BuildKit cache mounts keep the cargo registry and target dir across builds,
# so rebuilds are fast. `--locked` pins the committed Cargo.lock for
# reproducible builds. The binary is copied to /netstate (outside the cache
# mount) so it is part of this stage's exported filesystem.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    NETSTATE_VERSION=$NETSTATE_VERSION NETSTATE_CREATOR="$NETSTATE_CREATOR" \
    cargo build --release --locked \
    && cp /app/target/release/netstate /netstate

# ---- Runtime stage: scratch ----------------------------------------------
# The static binary needs no shared libraries, no shell, no CA bundle, and no
# user database. `scratch` keeps the image to just the binary.
FROM scratch

COPY --from=builder /netstate /netstate

# Run as an unprivileged user (numeric UID/GID — no /etc/passwd needed on
# scratch). Config/state are expected to be mounted at /config.
USER 10001:10001
WORKDIR /config

ENTRYPOINT ["/netstate"]
CMD ["--help"]
