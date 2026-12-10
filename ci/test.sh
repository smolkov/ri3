#!/bin/sh
# The tests, as the CI pipeline runs them: the crates', then the ci/
# scripts'.
set -eu
cd "$(dirname "$0")/.."
cargo test --locked --workspace
ci/test-install.sh
