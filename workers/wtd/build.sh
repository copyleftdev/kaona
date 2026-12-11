#!/bin/sh
set -eu
# Build against the exact upstream tree, irrespective of checkout or local edits.
src=${1:?usage: build.sh WTD_GIT_REPOSITORY OUTPUT_FILE}
out=${2:?missing output file}
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git -C "$src" archive dc45dbe4220c9bf0cdadbb4e94093f9b99839375 src > "$tmp/source.tar"
tar -xf "$tmp/source.tar" -C "$tmp"
zig build-exe -O ReleaseSafe --dep wtd "-Mroot=$here/main.zig" "-Mwtd=$tmp/src/engine.zig" "-femit-bin=$out"
