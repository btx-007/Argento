#!/usr/bin/env bash
# Installs Argento for the current user: programs to ~/.local/lib/argento (linked from ~/.local/bin),
# menu entries to ~/.local/share/applications, the icon to the hicolor theme. "Open with" only: the
# .desktop file lists the image types but does not make Argento their default program.
# ./install.sh --uninstall removes all of it again (settings in ~/.config stay).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
lib="$HOME/.local/lib/argento"
bin="$HOME/.local/bin"
apps="$HOME/.local/share/applications"
icons="$HOME/.local/share/icons/hicolor"

if [ "${1:-}" = "--uninstall" ]; then
  rm -rf "$lib"
  rm -f "$bin/argento" "$bin/argento-launch" "$bin/argento-cli"
  rm -f "$apps/argento.desktop" "$apps/argento-linked.desktop"
  rm -f "$icons/128x128/apps/argento.png" "$icons/256x256/apps/argento.png"
  echo "Argento removed."
  exit 0
fi

mkdir -p "$lib" "$bin" "$apps" "$icons/128x128/apps" "$icons/256x256/apps"
cp -r "$here/argento" "$here/argento-launch" "$here/argento-cli" "$here/docs" "$here/plugins" "$here/LICENSE.txt" "$lib/"
for p in argento argento-launch argento-cli; do ln -sf "$lib/$p" "$bin/$p"; done
sed "s|^Exec=argento |Exec=$lib/argento |" "$here/argento.desktop" > "$apps/argento.desktop"
sed "s|^Exec=argento-launch|Exec=$lib/argento-launch|" "$here/argento-linked.desktop" > "$apps/argento-linked.desktop"
cp "$here/icons/argento-128.png" "$icons/128x128/apps/argento.png"
cp "$here/icons/argento-256.png" "$icons/256x256/apps/argento.png"
command -v update-desktop-database >/dev/null && update-desktop-database "$apps" || true
echo "Argento installed in $lib. The PhotoCraft filter plug-in is in $lib/plugins."