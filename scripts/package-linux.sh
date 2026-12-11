#!/usr/bin/env bash
# Builds dist/argento-<version>-linux-x64.tar.gz (BUILD_PLAN §12, Phase 10): the programs, the user guide,
# the PhotoCraft filter plug-in, icons, two .desktop files and install.sh (per-user install into ~/.local).
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([0-9.]*\)"/\1/p' Cargo.toml | head -n1)
name="argento-$version-linux-x64"

cargo build --release -p argento-app -p argento-launch -p argento-cli
cargo build --release -p argento-filter --target wasm32-unknown-unknown

out="target/package/$name"
rm -rf "$out"
mkdir -p "$out/docs" "$out/plugins" "$out/icons"
cp target/release/argento target/release/argento-launch target/release/argento-cli "$out/"
cp docs/user-guide.html "$out/docs/"
cp target/wasm32-unknown-unknown/release/argento_filter.wasm "$out/plugins/"
cp packaging/icons/argento-128.png packaging/icons/argento-256.png "$out/icons/"
cp packaging/linux/argento.desktop packaging/linux/argento-linked.desktop packaging/linux/install.sh "$out/"
cp LICENSE "$out/LICENSE.txt"
chmod +x "$out/install.sh" "$out/argento" "$out/argento-launch" "$out/argento-cli"

mkdir -p dist
tar -C target/package -czf "dist/$name.tar.gz" "$name"
echo "built dist/$name.tar.gz"