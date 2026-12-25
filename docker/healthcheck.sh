#!/bin/sh
# Healthy when the backend's `/_health` and `/manifest.yaml` and the frontend's `/mf/mf-manifest.json`
# all answer. The ports are the image's environment (set by the Dockerfile, changeable at run time).
# The same in every service.
#
# A shell script on purpose: Docker runs this every 30 seconds in every container, and starting a
# Node process each time costs far more CPU than the three requests it makes.

set -eu

: "${PORT:?PORT is not set}"

frontend_port="${FRONTEND_PORT:-}"
if [ -z "${frontend_port}" ]; then
  # Same fallback as the entrypoint: `port` in extension.json.
  frontend_port=$(sed -n 's/.*"port"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' "${FEDERATION_DIR}/extension.json" | head -n 1)
fi
: "${frontend_port:?the frontend port is not known (FRONTEND_PORT, or port in extension.json)}"

for url in \
  "http://127.0.0.1:${PORT}/_health" \
  "http://127.0.0.1:${PORT}/manifest.yaml" \
  "http://127.0.0.1:${frontend_port}/mf/mf-manifest.json"; do
  # busybox wget: a non-2xx answer or no answer is a failure.
  wget -q -T 4 -O /dev/null "${url}" || {
    echo "${url}: not healthy" >&2
    exit 1
  }
done
