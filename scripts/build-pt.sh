#!/bin/sh
# Builds the Tor bridge programs from their upstream sources at pinned
# versions: lyrebird (obfs4, webtunnel) and snowflake-client. The
# programs go to target/pt/<target>/. tnom and tnom-gui look for them
# next to their executable, or in TNOM_PT_DIR.
#
#   scripts/build-pt.sh            the targets of this machine
#   scripts/build-pt.sh all        macOS arm64 and x86_64, Linux too
#
# Needs Go; the Go module proxy gives the sources and checks their sums.
set -eu

# lyrebird has no tag after its move to the current API: a commit
# of 2026-12-01. Snowflake: the release v2.15.4, whose client/torrc
# holds the bridge lines of crates/im-tor/snowflake.txt.
lyrebird_module=gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/lyrebird
lyrebird_version=v0.0.0-20261201155143-0332f937b740
snowflake_module=gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/snowflake/v2
snowflake_version=v2.15.4

root=$(cd "$(dirname "$0")/.." && pwd)

case "${1:-}" in
all)
    targets="darwin/arm64 darwin/amd64 linux/amd64 linux/arm64"
    ;;
"")
    targets="$(go env GOOS)/$(go env GOARCH)"
    ;;
*)
    echo "usage: $0 [all]" >&2
    exit 64
    ;;
esac

work=$(mktemp -d "${TMPDIR:-/tmp}/tnom-pt.XXXXXX")
trap 'rm -rf "$work"' EXIT
cd "$work"
go mod init tnom-pt >/dev/null 2>&1
go get "$lyrebird_module/cmd/lyrebird@$lyrebird_version" \
    "$snowflake_module/client@$snowflake_version" >/dev/null 2>&1

for target in $targets; do
    os=${target%/*}
    arch=${target#*/}
    case "$os/$arch" in
    darwin/arm64) name=aarch64-apple-darwin ;;
    darwin/amd64) name=x86_64-apple-darwin ;;
    linux/amd64) name=x86_64-unknown-linux-gnu ;;
    linux/arm64) name=aarch64-unknown-linux-gnu ;;
    *) name="$os-$arch" ;;
    esac
    out="$root/target/pt/$name"
    mkdir -p "$out"
    GOOS=$os GOARCH=$arch CGO_ENABLED=0 go build -trimpath \
        -o "$out/lyrebird" "$lyrebird_module/cmd/lyrebird"
    GOOS=$os GOARCH=$arch CGO_ENABLED=0 go build -trimpath \
        -o "$out/snowflake-client" "$snowflake_module/client"
    echo "build-pt: $out"
done
