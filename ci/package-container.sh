#!/bin/sh
# Builds the Debian package on Debian 13 in a container, as the release
# workflow does: downloads first, then builds without network, so a build
# script of a dependency can neither load more code nor send anything away.
# The sources are copied in; only the package comes out.
#
#   ci/package-container.sh <dir>    writes the .deb and SHA256SUMS to <dir>
#
# Needs docker, or the one in $ENGINE, as `ENGINE=podman`.
set -eu

out=${1:?usage: package-container.sh <dir>}
engine=${ENGINE:-docker}
mkdir -p "$out"
out=$(cd "$out" && pwd)
cd "$(dirname "$0")/.."

"$engine" build -t ri3-package -f ci/package.Dockerfile .
"$engine" run --rm --network none -v "$out:/out" ri3-package
