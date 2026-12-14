#!/usr/bin/env bash
# Builds dist/silverazo-<version>-linux-x64.tar.gz (BUILD_PLAN §12, Phase 10): the programs, the user guide,
# the PhotoCraft filter plug-in, icons, two .desktop files and install.sh (per-user install into ~/.local).
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([0-9.]*\)"/\1/p' Cargo.toml | head -n1)
name="silverazo-$version-linux-x64"

cargo build --release -p silverazo-app -p silverazo-launch -p silverazo-cli
cargo build --release -p silverazo-filter --target wasm32-unknown-unknown

out="target/package/$name"
rm -rf "$out"
mkdir -p "$out/docs" "$out/plugins" "$out/icons"
cp target/release/silverazo target/release/silverazo-launch target/release/silverazo-cli "$out/"
cp docs/user-guide.html "$out/docs/"
cp target/wasm32-unknown-unknown/release/silverazo_filter.wasm "$out/plugins/"
cp packaging/icons/silverazo-128.png packaging/icons/silverazo-256.png "$out/icons/"
cp packaging/linux/silverazo.desktop packaging/linux/silverazo-linked.desktop packaging/linux/install.sh "$out/"
cp LICENSE "$out/LICENSE.txt"
chmod +x "$out/install.sh" "$out/silverazo" "$out/silverazo-launch" "$out/silverazo-cli"

mkdir -p dist
tar -C target/package -czf "dist/$name.tar.gz" "$name"
echo "built dist/$name.tar.gz"