# Builds the iam image locally. Run `make help`. Needs Docker with BuildKit (buildx).
#
#   make build-dev     fast build (no LTO) with zerpto-proto from the local checkout; tag :dev
#   make build-prod    release build (fat LTO) with zerpto-proto from its GitHub tag; tag :<version>
#
# TEMPORARY, while the contracts are unstable: service/Cargo.toml has zerpto-proto as a local path,
# so the dev build gets it through the named build context `contract.proto`, and the prod build
# switches it to the git tag inside the build (see the Dockerfile header and scripts/proto-git.sh).
# zerpto-core, @zerpto/ui and @zerpto/sdk always come from GitHub.
#
# The GitHub token (build secret GIT_AUTH_TOKEN, never stored in the image) comes from the
# environment variable GIT_AUTH_TOKEN, or from the file named by GIT_AUTH_TOKEN_FILE. With neither,
# no secret is passed, which works only while every repository the build reads is public.

SERVICE ?= iam
IMAGE ?= zerpto/$(SERVICE)

# Where contract.proto is checked out (build-dev).
CONTRACT_PROTO_DIR ?= ../contract.proto

# The zerpto-proto tag build-prod uses: the one in the commented git line of service/Cargo.toml.
# The tag must exist on GitHub and contain the protos the service uses, or the build fails.
PROTO_TAG ?= $(shell sed -n 's/.*contract-proto", tag = "\(v[^"]*\)".*/\1/p' service/Cargo.toml | head -n 1)

# The tag of the production image: the repository version (scripts/version.py).
IMAGE_TAG ?= $(shell python3 scripts/version.py)

# Passed to docker build as is, for example DOCKER_BUILD_ARGS="--no-cache --progress=plain".
DOCKER_BUILD_ARGS ?=

COMMA := ,
SECRET := $(if $(GIT_AUTH_TOKEN_FILE),--secret id=GIT_AUTH_TOKEN$(COMMA)src=$(GIT_AUTH_TOKEN_FILE),$(if $(GIT_AUTH_TOKEN),--secret id=GIT_AUTH_TOKEN,))

.PHONY: help build build-dev build-prod

help:
	@echo "make build-dev    fast image $(IMAGE):dev; zerpto-proto from $(CONTRACT_PROTO_DIR)"
	@echo "make build-prod   release image $(IMAGE):$(IMAGE_TAG); zerpto-proto from the GitHub tag $(PROTO_TAG)"
	@echo "make build        same as build-dev"
	@echo ""
	@echo "Variables: CONTRACT_PROTO_DIR, PROTO_TAG, IMAGE_TAG, IMAGE, DOCKER_BUILD_ARGS,"
	@echo "GIT_AUTH_TOKEN (environment) or GIT_AUTH_TOKEN_FILE (path to a file holding the token)."

build: build-dev

build-dev:
	docker build \
		--build-context contract.proto=$(CONTRACT_PROTO_DIR) \
		--build-arg PRODUCTION=false \
		$(SECRET) \
		$(DOCKER_BUILD_ARGS) \
		-t $(IMAGE):dev .

build-prod:
	@test -n "$(PROTO_TAG)" || { echo "PROTO_TAG is empty: set it, for example make build-prod PROTO_TAG=v0.1.2"; exit 1; }
	@test -n "$(IMAGE_TAG)" || { echo "IMAGE_TAG is empty: set it, for example make build-prod IMAGE_TAG=0.1.0"; exit 1; }
	docker build \
		--build-arg PRODUCTION=true \
		--build-arg PROTO_SOURCE=git \
		--build-arg PROTO_TAG=$(PROTO_TAG) \
		$(SECRET) \
		$(DOCKER_BUILD_ARGS) \
		-t $(IMAGE):$(IMAGE_TAG) .
