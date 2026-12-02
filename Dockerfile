# syntax=docker/dockerfile:1
#
# One image for the whole service: the backend (HTTP and gRPC) and the federated frontend, each on
# its own port. Kept small: Alpine, one static Rust binary, the Node executable alone, and only the
# files Next.js traced for its standalone server. Logs and generated files go to the /data volume.
#
# This file is the same in every service except the four values under "The service" below. To reuse
# it, copy it with docker/ and Dockerfile.dockerignore, and change those values.
#
# The build context is this repository, wherever it is checked out. From its root:
#
#   docker build --secret id=GIT_AUTH_TOKEN -t zerpto/<service> .
#
# That is the fast build (no LTO), for development and testing. For a release image, add
# `--build-arg PRODUCTION=true`: fully optimised (fat LTO, size), slower to compile.
#
# Shared code (zerpto-core, zerpto-proto, @zerpto/ui, @zerpto/sdk) comes from GitHub, downloaded by
# the package managers at the versions in service/Cargo.lock and federation/pnpm-lock.yaml. For
# private repositories, the GIT_AUTH_TOKEN secret is a token that can read them; it is never stored
# in the image. What is sent to the builder is limited by Dockerfile.dockerignore, beside this file.
#
# The build stages start from ghcr.io/zerpto/baseimg-builder (infra.container): the toolchains, the shared Cargo
# profile and target directory, and git set up for GIT_AUTH_TOKEN. Downloads and compiled
# dependencies live in the BuildKit cache mounts the base documents, under ids shared by every
# service, so what another service already fetched or compiled is reused here. The final stage
# starts from ghcr.io/zerpto/baseimg-runtime (also infra.container): the runtime packages, Node and the
# `node` user, so nothing is installed here.

# --- The service ---------------------------------------------------------------
# Its name: the Rust binary, and the directory this repository is placed in during the build.
ARG SERVICE=iam
# The image's default ports. Each can also be changed when the container starts, with the
# environment variables PORT, GRPC_PORT and FRONTEND_PORT. Outside Docker, the defaults are in
# service/config/production.yaml and federation/extension.json; keep them the same.
ARG HTTP_PORT=4001
ARG GRPC_PORT=5001
ARG FRONTEND_PORT=3001

# --- Build settings ------------------------------------------------------------
ARG BUILDER_IMAGE=ghcr.io/zerpto/baseimg-builder:0.1.1
ARG RUNTIME_IMAGE=ghcr.io/zerpto/baseimg-runtime:0.1.1
# true: the optimised release build; otherwise the fast one (see zerpto-cargo-build in the base).
ARG PRODUCTION=true

# --- Backend -------------------------------------------------------------------
# The binary is statically linked (musl).
FROM ${BUILDER_IMAGE} AS backend
ARG SERVICE
ARG PRODUCTION
# Optional commit id, compiled into the app's version and the Sentry release.
ARG BUILD_SHA

COPY service/ /src/${SERVICE}/service/
# The extension manifest, which a service may compile into its binary (include_str! of
# ../federation/manifest.yaml); the others ignore it.
COPY federation/manifest.yaml /src/${SERVICE}/federation/
WORKDIR /src/${SERVICE}/service

# The profile, CARGO_TARGET_DIR and sccache come from the base; zerpto-cargo-build reads PRODUCTION.
# The binary is copied out, because a cache mount is not part of the layer.
RUN --mount=type=secret,id=GIT_AUTH_TOKEN \
    --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=cargo-target,target=/cargo-target,sharing=locked \
    --mount=type=cache,id=sccache,target=/sccache,sharing=locked \
    zerpto-cargo-build --locked --bin "${SERVICE}" \
    && install -D -m 0755 "${CARGO_TARGET_DIR}/release/${SERVICE}" "/out/${SERVICE}"

# --- Frontend build ------------------------------------------------------------
FROM ${BUILDER_IMAGE} AS web-build
ARG SERVICE
ENV pnpm_config_verify_deps_before_run=false

# Manifests first, so source changes keep the dependency layers.
COPY federation/package.json \
     federation/pnpm-lock.yaml \
     federation/pnpm-workspace.yaml \
     /app/${SERVICE}/federation/

WORKDIR /app/${SERVICE}/federation
RUN --mount=type=secret,id=GIT_AUTH_TOKEN \
    --mount=type=cache,id=corepack,target=/opt/corepack \
    --mount=type=cache,id=pnpm-store,target=/pnpm/store \
    pnpm install --frozen-lockfile --store-dir /pnpm/store

COPY federation/ ./
# Rsbuild writes public/mf/, then `next build` writes .next/. NEXT_PRIVATE_STANDALONE is Next's
# switch for `output: "standalone"`, set here so next.config.ts stays the same for local work.
# Next.js lays out the standalone server under the directory names above (<service>/federation).
# The result is gathered in /out, laid out as the standalone server expects it. The Corepack mount
# provides the pnpm that the install step downloaded.
RUN --mount=type=cache,id=corepack,target=/opt/corepack \
    NEXT_PRIVATE_STANDALONE=true pnpm run build \
    && server=".next/standalone/${SERVICE}/federation" \
    && { test -f "${server}/server.js" || { echo "no standalone server in ${server}" >&2; exit 1; }; } \
    && mkdir -p /out \
    && cp -a .next/standalone/. /out/ \
    && out="/out/${SERVICE}/federation" \
    && cp -a public "${out}/" \
    && cp -a .next/static "${out}/.next/" \
    && cp extension.json manifest.yaml "${out}/" \
    && rm -rf "${out}/.next/cache" \
    && ln -s /data/cache "${out}/.next/cache" \
    && find /out -name '*.map' -delete

# --- Runtime -------------------------------------------------------------------
# Alpine with bash, tini, ca-certificates, Node and the `node` user owning /data, from the base.
FROM ${RUNTIME_IMAGE} AS runtime
ARG SERVICE
ARG HTTP_PORT
ARG GRPC_PORT
ARG FRONTEND_PORT

# SERVICE names the binary the entrypoint starts. PORT and GRPC_PORT are read by the backend's
# config, FRONTEND_PORT by the entrypoint; all three by the healthcheck.
ENV SERVICE=${SERVICE} \
    PORT=${HTTP_PORT} \
    GRPC_PORT=${GRPC_PORT} \
    FRONTEND_PORT=${FRONTEND_PORT} \
    NODE_ENV=production \
    NEXT_TELEMETRY_DISABLED=1 \
    LOCO_ENV=production \
    FEDERATION_DIR=/app/${SERVICE}/federation \
    LOG_DIR=/data/logs

# Backend: the binary, and config/ relative to its working directory.
COPY --from=backend /out/${SERVICE} /usr/local/bin/${SERVICE}
COPY service/config/production.yaml /app/service/config/

# Frontend: the standalone server with its traced dependencies.
COPY --from=web-build /out/ /app/

COPY --chmod=0755 docker/entrypoint.sh /usr/local/bin/entrypoint.sh
COPY docker/healthcheck.mjs /app/healthcheck.mjs

WORKDIR /app/service
USER node
# Logs and the Next.js cache: what the container writes at run time. Uploads go to R2.
VOLUME ["/data"]

# The default ports (documentation only: a port changed at run time is published with -p as usual).
EXPOSE ${HTTP_PORT} ${GRPC_PORT} ${FRONTEND_PORT}

# The start period covers migrations on boot.
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --retries=3 \
    CMD ["node", "/app/healthcheck.mjs"]

# `serve` runs both servers; any other command runs as given (see entrypoint.sh).
ENTRYPOINT ["/sbin/tini", "--", "/usr/local/bin/entrypoint.sh"]
CMD ["serve"]
