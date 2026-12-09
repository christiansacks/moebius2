#!/bin/sh
# Install Moebius2 for the current user (default ~/.local) or somewhere else: ./install.sh /usr/local
# Re-running it upgrades an existing install and rewrites the app-menu entry.
set -e
prefix=${1:-$HOME/.local}
here=$(cd "$(dirname "$0")" && pwd)

# Where the app menu looks for entries: the prefix itself when it is a standard
# location, otherwise the user's own directory (so /opt/foo still gets a menu entry).
case "$prefix" in
  "$HOME/.local"|/usr|/usr/local) data="$prefix/share" ;;
  *) data=${XDG_DATA_HOME:-$HOME/.local/share} ;;
esac
icon="$prefix/share/icons/hicolor/512x512/apps/moebius2.png"

mkdir -p "$prefix/bin" "$data/applications" "$(dirname "$icon")"
install -m 755 "$here/moebius2" "$here/moebius2-server" "$here/moebius2-cli" "$prefix/bin/"
install -m 644 "$here/moebius2.png" "$icon"

# Full paths, so the menu entry works even where $prefix/bin is not on the desktop's PATH.
sed -e "s|^Exec=.*|Exec=$prefix/bin/moebius2 %f|" -e "s|^Icon=.*|Icon=$icon|" \
  "$here/moebius2.desktop" > "$data/applications/moebius2.desktop"
chmod 644 "$data/applications/moebius2.desktop"

# Refresh the menu caches where the tools exist; harmless if they don't.
update-desktop-database "$data/applications" >/dev/null 2>&1 || true
gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" >/dev/null 2>&1 || true

echo "Installed to $prefix; menu entry: $data/applications/moebius2.desktop"
case ":$PATH:" in
  *":$prefix/bin:"*) ;;
  *) echo "Note: $prefix/bin is not on your PATH (the menu entry still works)." ;;
esac
