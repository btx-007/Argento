#!/usr/bin/env bash
# Installs Silverazo for the current user: programs to ~/.local/lib/silverazo (linked from ~/.local/bin),
# menu entries to ~/.local/share/applications, the icon to the hicolor theme. "Open with" only: the
# .desktop file lists the image types but does not make Silverazo their default program.
# ./install.sh --uninstall removes all of it again (settings in ~/.config stay).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
lib="$HOME/.local/lib/silverazo"
bin="$HOME/.local/bin"
apps="$HOME/.local/share/applications"
icons="$HOME/.local/share/icons/hicolor"

if [ "${1:-}" = "--uninstall" ]; then
  rm -rf "$lib"
  rm -f "$bin/silverazo" "$bin/silverazo-launch" "$bin/silverazo-cli"
  rm -f "$apps/silverazo.desktop" "$apps/silverazo-linked.desktop"
  rm -f "$icons/128x128/apps/silverazo.png" "$icons/256x256/apps/silverazo.png"
  echo "Silverazo removed."
  exit 0
fi

mkdir -p "$lib" "$bin" "$apps" "$icons/128x128/apps" "$icons/256x256/apps"
cp -r "$here/silverazo" "$here/silverazo-launch" "$here/silverazo-cli" "$here/docs" "$here/plugins" "$here/LICENSE.txt" "$lib/"
for p in silverazo silverazo-launch silverazo-cli; do ln -sf "$lib/$p" "$bin/$p"; done
sed "s|^Exec=silverazo |Exec=$lib/silverazo |" "$here/silverazo.desktop" > "$apps/silverazo.desktop"
sed "s|^Exec=silverazo-launch|Exec=$lib/silverazo-launch|" "$here/silverazo-linked.desktop" > "$apps/silverazo-linked.desktop"
cp "$here/icons/silverazo-128.png" "$icons/128x128/apps/silverazo.png"
cp "$here/icons/silverazo-256.png" "$icons/256x256/apps/silverazo.png"
command -v update-desktop-database >/dev/null && update-desktop-database "$apps" || true
echo "Silverazo installed in $lib. The PhotoCraft filter plug-in is in $lib/plugins."