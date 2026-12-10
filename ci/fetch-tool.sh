#!/bin/sh
# Downloads a tool at the version in ci/tools.txt, compares it with the
# SHA-256 there, and unpacks it.
#
#   ci/fetch-tool.sh <name> <dir>   into <dir>/<name>-<version>, and prints that path
#
# One that is there already is not downloaded again.
set -eu

name=${1:?usage: fetch-tool.sh <name> <dir>}
dir=${2:?usage: fetch-tool.sh <name> <dir>}
tools=$(dirname "$0")/tools.txt

version=$(awk -v n="$name" '$1 == n { print $2 }' "$tools")
sha256=$(awk -v n="$name" '$1 == n { print $3 }' "$tools")
url=$(awk -v n="$name" '$1 == n { print $4 }' "$tools")
[ -n "$url" ] || { echo "fetch-tool.sh: no $name in $tools" >&2; exit 2; }

out=$dir/$name-$version
if [ ! -d "$out" ]; then
    mkdir -p "$dir"
    tmp=$(mktemp -d "$dir/fetch.XXXXXX")
    trap 'rm -rf "$tmp"' EXIT
    curl -sSfL --proto '=https' --proto-redir '=https' -o "$tmp/archive" "$url"
    echo "$sha256  $tmp/archive" | sha256sum --check --strict --quiet >&2
    mkdir "$tmp/out"
    tar -xzf "$tmp/archive" -C "$tmp/out" --no-same-owner
    # What is packed in one directory is unpacked without it.
    if [ "$(find "$tmp/out" -mindepth 1 -maxdepth 1 | wc -l)" = 1 ] && [ -d "$(echo "$tmp/out"/*)" ]; then
        mv "$tmp/out"/* "$out"
    else
        mv "$tmp/out" "$out"
    fi
fi
echo "$out"
