#!/bin/sh
# Format check and clippy, as the CI pipeline runs them.
set -eu
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
