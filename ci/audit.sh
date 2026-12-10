#!/bin/sh
# Checks the dependencies (cargo-deny, deny.toml) and the workflows
# (zizmor), as the CI pipeline does. See spec/security.md.
#
# zizmor asks GitHub about the actions when $GH_TOKEN is set; without it,
# the checks that need that are left out.
set -eu
cd "$(dirname "$0")/.."

deny=$(ci/fetch-tool.sh cargo-deny target/ci-tools)
zizmor=$(ci/fetch-tool.sh zizmor target/ci-tools)

"$deny/cargo-deny" --locked check --hide-inclusion-graph
if [ -z "${GH_TOKEN:-}" ]; then
    echo "audit.sh: no GH_TOKEN, so zizmor runs without its online checks" >&2
    "$zizmor/zizmor" --offline --strict-collection .github
else
    "$zizmor/zizmor" --strict-collection .github
fi
