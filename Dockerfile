# syntax=docker/dockerfile:1
#
# Build the base images first, once: infra.container/README.md in the monorepo.
#
# One image for the whole service: the backend (HTTP and gRPC) and the federated frontend, each on
# its own port. Kept small: Alpine, one static Rust binary, the Node executable alone, and only the
# files Next.js traced for its standalone server. Logs and generated files go to the /data volume.
#
# The build context is this repository, wherever it is checked out. From its root:
#
#   docker build --secret id=GIT_AUTH_TOKEN -t srv-iam .
#
# Shared code comes from GitHub, downloaded by the package managers: zerpto-core and zerpto-proto at
# the tags in service/Cargo.toml, @zerpto/ui and @zerpto/sdk within the ranges in
# federation/package.json (the commits are in Cargo.lock and pnpm-lock.yaml). For private repositories, the GIT_AUTH_TOKEN
# secret is a token that can read them; it is never stored in the image. What is sent to the builder
# is limited by Dockerfile.dockerignore, beside this file. In the build stages this repository is
# placed in a directory `iam`.

ARG BIN=iam
# Toolchains, system packages and prepared dependencies (infra.container in the monorepo).
ARG RUST_BASE=ghcr.io/zerpto/base-rust:1
ARG WEB_BASE=ghcr.io/zerpto/base-web:1
ARG RUNTIME_BASE=ghcr.io/zerpto/base-runtime:1

# --- Backend -----------------------------------------------------------------
# Built on Alpine, the binary is statically linked (musl).
FROM ${RUST_BASE} AS backend
ARG BIN
# Optional commit id, compiled into the app's version and the Sentry release.
ARG BUILD_SHA

COPY service/ /src/iam/service/
# Compiled into the binary (src/extensions/core_manifests.rs).
COPY federation/manifest.yaml /src/iam/federation/
WORKDIR /src/iam/service

# The dependencies are already compiled in the base image, so only this service's crates and the
# link are left. A dependency newer than the base is fetched and compiled here; the token is for
# that. Sources are touched so none can look older than the compiled output.
RUN --mount=type=secret,id=GIT_AUTH_TOKEN \
    find /src/iam -name '*.rs' -exec touch {} + \
    && cargo build --release --locked --bin "${BIN}" \
    && install -D -m 0755 "${CARGO_TARGET_DIR}/release/${BIN}" /out/iam

# --- Frontend build ----------------------------------------------------------
FROM ${WEB_BASE} AS web-build

# Manifests first, so source changes keep the dependency layers.
COPY federation/package.json \
     federation/pnpm-lock.yaml \
     federation/pnpm-workspace.yaml \
     /app/iam/federation/

# Packages come from the base image's store; ones newer than the base are downloaded, with the
# token. @zerpto/sdk is built during the install, by its `prepare` script, where it is used
# (allowed in pnpm-workspace.yaml).
WORKDIR /app/iam/federation
RUN --mount=type=secret,id=GIT_AUTH_TOKEN \
    pnpm install --frozen-lockfile --prefer-offline --store-dir /pnpm/store

COPY federation/ ./
# Rsbuild writes public/mf/, then `next build` writes .next/. NEXT_PRIVATE_STANDALONE is Next's
# switch for `output: "standalone"`, set here so next.config.ts stays the same for local work.
# The result is gathered in /out, laid out as the standalone server expects it.
RUN NEXT_PRIVATE_STANDALONE=true pnpm run build \
    && server=".next/standalone/iam/federation" \
    && { test -f "${server}/server.js" || { echo "no standalone server in ${server}" >&2; exit 1; }; } \
    && mkdir -p /out \
    && cp -a .next/standalone/. /out/ \
    && out="/out/iam/federation" \
    && cp -a public "${out}/" \
    && cp -a .next/static "${out}/.next/" \
    && cp extension.json manifest.yaml "${out}/" \
    && rm -rf "${out}/.next/cache" \
    && ln -s /data/cache "${out}/.next/cache" \
    && find /out -name '*.map' -delete

# --- Runtime -----------------------------------------------------------------
FROM ${RUNTIME_BASE} AS runtime
# Documentation only (EXPOSE). The port the frontend listens on is `port` in extension.json, or the
# FRONTEND_PORT environment variable at run time.
ARG FRONTEND_PORT=3001

ENV FEDERATION_DIR=/app/iam/federation

# Backend: the binary, and config/ relative to its working directory.
COPY --from=backend /out/iam /usr/local/bin/iam
COPY service/config/production.yaml /app/service/config/

# Frontend: the standalone server with its traced dependencies.
COPY --from=web-build /out/ /app/

COPY --chmod=0755 docker/entrypoint.sh /usr/local/bin/entrypoint.sh
COPY docker/healthcheck.mjs /app/healthcheck.mjs

WORKDIR /app/service
USER node
# Logs and the Next.js cache: what the container writes at run time. Uploads go to R2.
VOLUME ["/data"]

# Backend HTTP (PORT), backend gRPC (GRPC_PORT), frontend (FRONTEND_PORT).
EXPOSE 4001 5001 ${FRONTEND_PORT}

# The start period covers migrations on boot.
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --retries=3 \
    CMD ["node", "/app/healthcheck.mjs"]

# `serve` runs both servers; any other command runs as given (see entrypoint.sh).
ENTRYPOINT ["/sbin/tini", "--", "/usr/local/bin/entrypoint.sh"]
CMD ["serve"]
