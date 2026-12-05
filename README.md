# Zerpto IAM

| Folder | What |
| --- | --- |
| [`service/`](service) | The Rust service (Loco): users, tenants, roles, permissions, extensions, JWT. See its [README](service/README.md) |
| [`federation/`](federation) | The IAM settings screens, loaded by `web.app`. See its [README](federation/README.md) |

One git repository covers both. The CI workflows in `.github/` run inside `service/`.

## Docker

One image holds the backend and the frontend. Build it from the root of this repository; nothing
outside it is needed on disk:

```sh
docker build --secret id=GIT_AUTH_TOKEN -t srv-iam:dev .                                   # fast
docker build --secret id=GIT_AUTH_TOKEN --build-arg PRODUCTION=true -t srv-iam:<version> .  # release
```

It starts from two shared base images (see `infra.container` in the monorepo):
`ghcr.io/zerpto/baseimg-builder:0.1.0` for the build stages and `ghcr.io/zerpto/baseimg-runtime:0.1.0` for the final
image. If the packages are private, run `docker login ghcr.io` first. Downloads and compiled Rust dependencies are kept in
BuildKit caches shared with the other services on the same builder.

| Build argument | Default | |
| --- | --- | --- |
| `PRODUCTION` | `false` | `true`: fully optimised binary (fat LTO, size), slower to compile. Leave it off for development and testing |
| `BUILDER_IMAGE`, `RUNTIME_IMAGE` | the `ghcr.io/zerpto/baseimg-*` images above | The base images, for example local `:dev` builds of `infra.container` |
| `BUILD_SHA` | | Commit id, compiled into the app's version and the Sentry release |
| `HTTP_PORT`, `GRPC_PORT`, `FRONTEND_PORT` | `4001`, `5001`, `3001` | The image's default ports |

The ports can also be changed without a rebuild, when the container starts: set `PORT`, `GRPC_PORT` or `FRONTEND_PORT`.
The [Dockerfile](Dockerfile) and [docker/](docker) are the same in every service except the values under "The service"
at the top of the Dockerfile (`SERVICE` and the three ports).

The shared code is downloaded from GitHub during the build, at the commits in the lockfiles:

| Repository | Version set in |
| --- | --- |
| `zerpto/srv-core`, `zerpto/contract-proto` | [`service/Cargo.toml`](service/Cargo.toml) |
| `zerpto/web-ui`, `zerpto/web-sdk` | [`federation/package.json`](federation/package.json) |

The service pins exact tags. The frontend takes a patch range, and moves to a newer patch only when
you run `pnpm update @zerpto/sdk @zerpto/ui` in `federation/`. After changing a version, commit it
with its lockfile (`Cargo.lock` or `pnpm-lock.yaml`); the build refuses a lockfile that does not
match.

For private repositories, `GIT_AUTH_TOKEN` is an environment variable holding a GitHub token that
can read all four. It is passed as a build secret and is not stored in the image.

### Setting the version

The repository has one version, in `manifest.yaml`, `federation/package.json`, `service/Cargo.toml`,
`service/migration/Cargo.toml` and `service/Cargo.lock`. `python3 scripts/version.py set 0.2.0` writes all of them and
`python3 scripts/version.py check` fails if they differ.

On GitHub, run the workflow [Set Version](.github/workflows/version.yaml) with the new version: it opens a pull
request on `main` from `release/v<version>`. Merging it makes [Tag Version](.github/workflows/tag.yaml) push the tag
`v<version>`. It also creates a draft GitHub release (generated notes; a version such as `0.2.0-rc.1` is marked as a pre-release). Publishing the draft starts [release-build.yaml](.github/workflows/release-build.yaml), which builds and publishes the image. The repository setting "Allow GitHub
Actions to create and approve pull requests" must be on, and CI does not start on that pull request by itself (close
and reopen it).

### Released images

Merging the Set Version pull request (above) and publishing the draft release it leaves, builds the optimised image (`PRODUCTION=true`) for amd64 and arm64 and publishes it to the GitHub
registry as `ghcr.io/<owner>/iam`, tagged with the version, its `major.minor` and `latest` (a
pre-release gets only the version; see
[release-build.yaml](.github/workflows/release-build.yaml)). The release's tag must be a version,
such as `v0.1.0`. Publish it on GitHub, or with:

```sh
gh release create v0.1.0 --target main --generate-notes
```

The repository needs the secret `REPO_READ_TOKEN`: a GitHub token that can read the four
repositories above. It also needs read access to the
packages `baseimg-builder` and `baseimg-runtime` (published by `infra.container`), and can pin their version with
the repository variable `BASE_IMAGE_TAG` (default `0.1.1`). The image layers are cached in the registry
(`ghcr.io/<owner>/iam-buildcache` (one tag per architecture)), so no run has to warm a cache first.

### Run

Postgres, Redis and NATS run outside the container:

```sh
docker run --env-file <env-file> \
  -p 4001:4001 -p 5001:5001 -p 3001:3001 -v iam-data:/data srv-iam
```

| Port | What | Setting |
| --- | --- | --- |
| `4001` | Backend HTTP | `PORT` |
| `5001` | Backend gRPC | `GRPC_PORT` |
| `3001` | Frontend | `FRONTEND_PORT` |

The env file must set:

| Variables | Used for |
| --- | --- |
| `DATABASE_URL`, `REDIS_URL`, `NATS_URL`, `RELAY_REDIS_URL` | Database, queue and cache, events, the relay service's queue |
| `JWT_SECRET` | Token signing; identical in every service |
| `HOST`, `API_URL`, `WEB_APP_URL` | Public addresses and the CORS origin |
| `REFERENCE_DATA_GRPC_URL` | Reference-data service |
| `IAM_MANIFEST_URL`, `REFERENCE_DATA_MANIFEST_URL`, `RELAY_MANIFEST_URL` | Where each core extension serves its manifest |
| `R2_BUCKET`, `R2_ENDPOINT`, `R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY` | Uploaded files |

Also set `EXTENSION_URL` to the frontend's public address (the manifest's `remote`). `IAM_MANIFEST_URL` is the backend's address
plus `/manifest.yaml`.

Any command other than `serve` runs as given, for example `iam scheduler`.
