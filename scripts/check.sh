#!/usr/bin/env sh
# Format, lint and test the whole workspace (AGENTS.md rule 2).
set -e
cd "$(dirname "$0")/.."
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p azo-core -p silverazo-core --no-default-features --target wasm32-unknown-unknown
