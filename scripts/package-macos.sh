#!/usr/bin/env bash
# Builds dist/Argento-<version>-macos.zip: an unsigned Argento.app (BUILD_PLAN §12, Phase 10).
# Runs on macOS (GitHub CI). Needs cargo-bundle (`cargo install cargo-bundle`).
#
# cargo-bundle makes Argento.app from the argento binary and the [package.metadata.bundle] section of
# crates/argento-app/Cargo.toml. The other programs go next to it in Contents/MacOS: argento-launch finds
# argento next to itself, and Help > User Guide looks for docs/user-guide.html next to the program.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([0-9.]*\)"/\1/p' Cargo.toml | head -n1)

cargo build --release -p argento-launch -p argento-cli
cargo build --release -p argento-filter --target wasm32-unknown-unknown
(cd crates/argento-app && cargo bundle --release)

app=target/release/bundle/osx/Argento.app
cp target/release/argento-launch target/release/argento-cli "$app/Contents/MacOS/"
mkdir -p "$app/Contents/MacOS/docs" "$app/Contents/Resources/plugins"
cp docs/user-guide.html "$app/Contents/MacOS/docs/"
cp target/wasm32-unknown-unknown/release/argento_filter.wasm "$app/Contents/Resources/plugins/"
cp LICENSE "$app/Contents/Resources/LICENSE.txt"

mkdir -p dist
(cd target/release/bundle/osx && ditto -c -k --keepParent Argento.app "../../../../dist/Argento-$version-macos.zip")
echo "built dist/Argento-$version-macos.zip"