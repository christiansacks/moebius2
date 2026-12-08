#!/bin/sh
# Install Moebius2 for the current user (default ~/.local) or somewhere else: ./install.sh /usr/local
set -e
prefix=${1:-$HOME/.local}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$prefix/bin" "$prefix/share/applications" "$prefix/share/icons/hicolor/512x512/apps"
install -m 755 "$here/moebius2" "$here/moebius2-server" "$here/moebius2-cli" "$prefix/bin/"
install -m 644 "$here/moebius2.desktop" "$prefix/share/applications/"
install -m 644 "$here/moebius2.png" "$prefix/share/icons/hicolor/512x512/apps/moebius2.png"
echo "Installed to $prefix (make sure $prefix/bin is on your PATH)"
