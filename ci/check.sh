#!/bin/sh
# Format check and clippy, as the CI pipeline runs them.
set -eu
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
