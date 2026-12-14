#!/usr/bin/env bash
# Builds dist/Silverazo-<version>-macos.zip: an unsigned Silverazo.app (BUILD_PLAN §12, Phase 10).
# Runs on macOS (GitHub CI). Needs cargo-bundle (`cargo install cargo-bundle`).
#
# cargo-bundle makes Silverazo.app from the silverazo binary and the [package.metadata.bundle] section of
# crates/silverazo-app/Cargo.toml. The other programs go next to it in Contents/MacOS: silverazo-launch finds
# silverazo next to itself, and Help > User Guide looks for docs/user-guide.html next to the program.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([0-9.]*\)"/\1/p' Cargo.toml | head -n1)

cargo build --release -p silverazo-launch -p silverazo-cli
cargo build --release -p silverazo-filter --target wasm32-unknown-unknown
(cd crates/silverazo-app && cargo bundle --release)

app=target/release/bundle/osx/Silverazo.app
cp target/release/silverazo-launch target/release/silverazo-cli "$app/Contents/MacOS/"
mkdir -p "$app/Contents/MacOS/docs" "$app/Contents/Resources/plugins"
cp docs/user-guide.html "$app/Contents/MacOS/docs/"
cp target/wasm32-unknown-unknown/release/silverazo_filter.wasm "$app/Contents/Resources/plugins/"
cp LICENSE "$app/Contents/Resources/LICENSE.txt"

mkdir -p dist
(cd target/release/bundle/osx && ditto -c -k --keepParent Silverazo.app "../../../../dist/Silverazo-$version-macos.zip")
echo "built dist/Silverazo-$version-macos.zip"