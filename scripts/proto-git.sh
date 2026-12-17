#!/bin/sh
# TEMPORARY, while service/Cargo.toml has zerpto-proto as a local path (contracts unstable).
# Used by the Dockerfile when PROTO_SOURCE=git (`make build-prod`): switches zerpto-proto to the
# GitHub tag, in the manifest and in the lockfile, without bumping any other package.
#
#   scripts/proto-git.sh <tag>      run in service/; needs network and, for private repos, the
#                                   GIT_AUTH_TOKEN build secret
#
# The manifest line is rewritten, then `cargo update --workspace` adapts the lockfile to it: that
# re-resolves only the workspace crates, so every other package stays at its locked version (a
# `-p zerpto-proto` would be ambiguous, as zerpto-core also depends on a git copy of the crate).
# A check then fails the build when anything but zerpto-proto changed in Cargo.lock.
set -eu

tag="${1:-}"
[ -n "$tag" ] || { echo "proto-git.sh: the tag is missing (PROTO_TAG)" >&2; exit 1; }

TAG="$tag" perl -0pi -e 's{^zerpto-proto = \{ path = "[^"]*", (features = \[[^\]]*\]) \}$}{zerpto-proto = { git = "https://github.com/zerpto/contract-proto", tag = "$ENV{TAG}", $1 }}m or die "proto-git.sh: no path line for zerpto-proto in Cargo.toml\n"' Cargo.toml

cp Cargo.lock /tmp/Cargo.lock.before
cargo update --workspace

# Every stanza but zerpto-proto's, without the lines that name it, must be as before.
normalized() {
    perl -0777 -ne 'print join("\n\n", sort map { s/^ "zerpto-proto[^\n]*\n//mgr } grep { !/^name = "zerpto-proto"$/m } split /\n\n/)' "$1"
}
if [ "$(normalized /tmp/Cargo.lock.before)" != "$(normalized Cargo.lock)" ]; then
    echo "proto-git.sh: Cargo.lock changed beyond zerpto-proto; is the tag $tag right and does it match the lock?" >&2
    exit 1
fi
