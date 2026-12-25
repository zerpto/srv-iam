# syntax=docker/dockerfile:1
#
# One image for the whole service: the backend (HTTP and gRPC) and the federated frontend, each on
# its own port. Kept small: Alpine, one static Rust binary, the Node executable alone, and only the
# files Next.js traced for its standalone server. Logs and generated files go to the /data volume.
#
# This file is the same in every service except the four values under "The service" below. To reuse
# it, copy it with docker/ and Dockerfile.dockerignore, and change those values.
#
# The build context is this repository, wherever it is checked out. Build with make, from its root
# (`make help` lists the targets):
#
#   make build-dev     fast build (no LTO) for development and testing: zerpto/iam:dev
#   make build-prod    release build (fat LTO, size): zerpto/iam:<repository version>
#
# TEMPORARY, while the contracts are unstable: service/Cargo.toml points zerpto-proto at the local
# path ../../contract.proto/crate, which is not in this repository. Two ways to get it, chosen by
# the build argument PROTO_SOURCE:
#
#   path (default)  a BuildKit named context, so the repository context stays as it is:
#                   --build-context contract.proto=../contract.proto (build-dev does this)
#   git             no context: scripts/proto-git.sh rewrites the dependency to the GitHub tag
#                   PROTO_TAG and refreshes service/Cargo.lock for that one package (build-prod
#                   does this). The tag must exist on GitHub and contain the protos the service
#                   uses, otherwise the build fails.
#
# The Makefile holds the exact flags. zerpto-core still comes from git. For the path source,
# service/Cargo.lock must be current (`cargo update -p zerpto-proto` in service/), or --locked
# fails. When zerpto-proto goes back to its git tag in Cargo.toml, drop PROTO_SOURCE,
# scripts/proto-git.sh, the `FROM scratch AS contract.proto` stage and the proto lines in the
# recipe and backend stages.
#
# Shared code (zerpto-core, @zerpto/ui, @zerpto/sdk, and zerpto-proto with PROTO_SOURCE=git) comes from GitHub, downloaded by
# the package managers at the versions in service/Cargo.lock and federation/pnpm-lock.yaml. For
# private repositories, the GIT_AUTH_TOKEN secret is a token that can read them; it is never stored
# in the image. What is sent to the builder is limited by Dockerfile.dockerignore, beside this file.
#
# The build stages start from ghcr.io/zerpto/baseimg-builder (infra.container): the toolchains, the shared Cargo
# profile, and git set up for GIT_AUTH_TOKEN. Downloads and sccache live in the BuildKit cache mounts
# the base documents, under ids shared by every service. The compiled dependencies are a layer of
# the backend stage (see "Backend"). The final stage
# starts from ghcr.io/zerpto/baseimg-runtime (also infra.container): the runtime packages, Node and the
# `node` user, so nothing is installed here.

# --- The service ---------------------------------------------------------------
# Its name: the Rust binary, and the directory this repository is placed in during the build.
ARG SERVICE=iam
# The image's default ports. Each can also be changed when the container starts, with the
# environment variables PORT, GRPC_PORT and FRONTEND_PORT. Outside Docker, the defaults are in
# service/config/*.yaml and federation/extension.json (each service differs, so several can run on
# one machine). In Docker every service uses the same three: HTTP 80, gRPC 50051, frontend 3030.
ARG HTTP_PORT=80
ARG GRPC_PORT=50051
ARG FRONTEND_PORT=3030

# --- Build settings ------------------------------------------------------------
ARG BUILDER_IMAGE=ghcr.io/zerpto/baseimg-builder:0.1.1
ARG RUNTIME_IMAGE=ghcr.io/zerpto/baseimg-runtime:0.1.1
# true: the optimised release build; otherwise the fast one (see zerpto-cargo-build in the base).
ARG PRODUCTION=true

# --- Contracts (temporary) -----------------------------------------------------
# An empty stand-in, so the file also builds without --build-context; the named context of the same
# name replaces it. Without the context the path dependency is missing and the backend stage fails.
FROM scratch AS contract.proto

# --- Backend -------------------------------------------------------------------
# The binary is statically linked (musl).
#
# The dependencies are compiled in a layer of their own, so a release, which only changes this
# crate's version and sources, compiles this crate and not the dependencies. The registry cache of
# the image build keeps that layer, so a new tag reuses it. Two build stages:
#   recipe   what decides the dependencies: the manifests and the lockfile, with this crate's own
#            version set to 0.0.0 (a version bump must not change the layer), and empty sources.
#   backend  compiles that recipe, then adds the real sources and compiles this crate.
FROM ${BUILDER_IMAGE} AS recipe
ARG SERVICE

# zerpto-proto as a path dependency: service/ is /src/${SERVICE}/service, so ../../contract.proto/crate
# is /src/contract.proto/crate. Only crate/ and proto/ are copied (the crate's build.rs reads
# ../proto), so nothing else of contract.proto, such as its target/, is sent to the builder.
# The bracketed names are wildcards on purpose: a wildcard that matches nothing copies nothing, so
# these lines also work with PROTO_SOURCE=git, where the context is the empty stand-in.
COPY --from=contract.proto crat[e]/ /src/contract.proto/crate/
COPY --from=contract.proto prot[o]/ /src/contract.proto/proto/

WORKDIR /src/${SERVICE}/service
COPY service/Cargo.toml service/Cargo.lock ./
COPY service/migration/Cargo.toml migration/

# The version of this crate and of its migration crate, in each manifest and in the lockfile (--locked
# needs them to agree), then empty sources for the targets the manifests name.
RUN <<'EOF'
set -eu
for manifest in Cargo.toml migration/Cargo.toml; do
    name="$(perl -ne 'if (/^name = "([^"]+)"/) { print $1; exit }' "$manifest")"
    perl -0pi -e 's/^version = "[^"]*"/version = "0.0.0"/m' "$manifest"
    NAME="$name" perl -0pi -e 's/(name = "\Q$ENV{NAME}\E"\nversion = )"[^"]*"/$1"0.0.0"/' Cargo.lock
done
mkdir -p src/bin migration/src
: > src/lib.rs
echo 'fn main() {}' > src/bin/main.rs
: > migration/src/lib.rs
EOF

# PROTO_SOURCE=git: zerpto-proto from the GitHub tag instead of the local path (see the header). The
# arguments are declared here, after the layers above, so changing them redoes only this step. The
# resulting manifest and lockfile are what the dependency layer below is built from.
COPY scripts/proto-git.sh /src/${SERVICE}/scripts/proto-git.sh
ARG PROTO_SOURCE=path
ARG PROTO_TAG=
RUN --mount=type=secret,id=GIT_AUTH_TOKEN \
    --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git,sharing=locked \
    if [ "${PROTO_SOURCE}" = git ]; then sh ../scripts/proto-git.sh "${PROTO_TAG}"; fi

FROM ${BUILDER_IMAGE} AS backend
ARG SERVICE
ARG PRODUCTION

# The target directory is part of the image layers here, not a cache mount: a mount is not kept in a
# layer, and the compiled dependencies must be. This replaces the base's /cargo-target.
ENV CARGO_TARGET_DIR=/build-target

COPY --from=recipe /src/ /src/
WORKDIR /src/${SERVICE}/service

# The profile and sccache come from the base; zerpto-cargo-build reads PRODUCTION. The same --bin
# is built as below, so the dependencies are compiled the way the real build needs them. The empty
# sources are removed afterwards, so they cannot stay beside the real ones.
RUN --mount=type=secret,id=GIT_AUTH_TOKEN \
    --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=sccache,target=/sccache,sharing=locked \
    zerpto-cargo-build --locked --bin "${SERVICE}" \
    && rm -rf src migration/src

# Optional commit id, compiled into the app's version and the Sentry release. Declared here, after
# the dependency layer, because a changed build argument changes the layers that follow it.
ARG BUILD_SHA

COPY service/ /src/${SERVICE}/service/
# The extension manifest, compiled into the binary (include_str! of ../../../manifest.yaml in
# service/src/http/manifest.rs), which serves it at /manifest.yaml.
COPY manifest.yaml /src/${SERVICE}/

# COPY service/ above brought back the manifest and lockfile of the repository, so PROTO_SOURCE=git
# applies again. The downloads are in the cache mounts, and the result is the same as in the recipe.
ARG PROTO_SOURCE=path
ARG PROTO_TAG=
RUN --mount=type=secret,id=GIT_AUTH_TOKEN \
    --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git,sharing=locked \
    if [ "${PROTO_SOURCE}" = git ]; then sh ../scripts/proto-git.sh "${PROTO_TAG}"; fi

# Cargo decides whether a path crate is current by file times. Touch the sources, so none can look
# older than the empty ones the dependency layer was built with. The binary is copied out, because
# the build directory is not part of the final image.
RUN --mount=type=secret,id=GIT_AUTH_TOKEN \
    --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=sccache,target=/sccache,sharing=locked \
    find src migration/src -type f -exec touch {} + \
    && zerpto-cargo-build --locked --bin "${SERVICE}" \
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
    && cp extension.json "${out}/" \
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
COPY --chmod=0755 docker/healthcheck.sh /app/healthcheck.sh

WORKDIR /app/service
USER node
# Logs and the Next.js cache: what the container writes at run time.
VOLUME ["/data"]

# The default ports (documentation only: a port changed at run time is published with -p as usual).
EXPOSE ${HTTP_PORT} ${GRPC_PORT} ${FRONTEND_PORT}

# The start period covers migrations on boot.
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --retries=3 \
    CMD ["/app/healthcheck.sh"]

# `serve` runs both servers; any other command runs as given (see entrypoint.sh).
ENTRYPOINT ["/sbin/tini", "--", "/usr/local/bin/entrypoint.sh"]
CMD ["serve"]
