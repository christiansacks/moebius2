#!/usr/bin/env bash
# Build and package a release archive.
#
#   packaging/package.sh <platform> <version> [outdir]
#
# platform: linux-x86_64 | linux-aarch64 | windows-x86_64 | windows-x86 | macos-universal
# The archive lands in outdir (default ./dist) as moebius2-<version>-<platform>.<ext>.
set -euo pipefail

platform=${1:?platform}
version=${2:?version}
out=${3:-dist}
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$out"
out=$(cd "$out" && pwd)
name="moebius2-$version-$platform"
stage=$(mktemp -d)/"$name"
mkdir -p "$stage"
cd "$root"

build() { # build <target-flag...>; the editor lives in its own workspace
  (cd gui && cargo build --release "$@")
  cargo build --release -p moebius2-server -p moebius2-cli "$@"
}

docs() {
  cp LICENSE NOTICE README.md "$1/"
}

case "$platform" in
linux-*)
  build
  cp gui/target/release/moebius2 target/release/moebius2-server target/release/moebius2-cli "$stage/"
  cp packaging/linux/moebius2.desktop "$stage/"
  cp packaging/icons/icon_512.png "$stage/moebius2.png"
  cp packaging/linux/install.sh "$stage/"
  docs "$stage"
  tar -C "$(dirname "$stage")" -czf "$out/$name.tar.gz" "$name"
  echo "$out/$name.tar.gz"
  ;;
windows-*)
  if [ "$platform" = windows-x86 ]; then
    # 32-bit Windows; the binaries land in a per-target folder
    t=i686-pc-windows-msvc
    rustup target add "$t"
    build --target "$t"
    gui_dir=gui/target/$t/release
    bin_dir=target/$t/release
  else
    build
    gui_dir=gui/target/release
    bin_dir=target/release
  fi
  cp "$gui_dir/moebius2.exe" "$bin_dir/moebius2-server.exe" "$bin_dir/moebius2-cli.exe" "$stage/"
  docs "$stage"
  # smoke test: the packaged converter has to start (32-bit programs run on 64-bit Windows)
  "$stage/moebius2-cli.exe" --version
  (cd "$(dirname "$stage")" && 7z a -tzip -mx=9 "$out/$name.zip" "$name" > /dev/null)
  echo "$out/$name.zip"
  ;;
macos-*)
  for t in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$t"
    build --target "$t"
  done
  app="$stage/Moebius2.app/Contents"
  mkdir -p "$app/MacOS" "$app/Resources" "$stage/bin"
  lipo -create -output "$app/MacOS/moebius2" \
    gui/target/aarch64-apple-darwin/release/moebius2 gui/target/x86_64-apple-darwin/release/moebius2
  for b in moebius2-server moebius2-cli; do
    lipo -create -output "$stage/bin/$b" \
      "target/aarch64-apple-darwin/release/$b" "target/x86_64-apple-darwin/release/$b"
  done
  # the About panel shows "Version <short> (<build>)": full version, then the numeric part
  sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/${version%%-*}/" packaging/macos/Info.plist.in > "$app/Info.plist"
  cp packaging/icons/icon.icns packaging/icons/document_icon.icns "$app/Resources/"
  # unsigned downloads need at least an ad-hoc signature to start on Apple Silicon
  codesign --force --deep --sign - "$stage/Moebius2.app"
  codesign --force --sign - "$stage/bin/moebius2-server" "$stage/bin/moebius2-cli"
  docs "$stage"
  hdiutil create -volname "Moebius2 $version" -srcfolder "$stage" -ov -format UDZO "$out/$name.dmg" > /dev/null
  echo "$out/$name.dmg"
  ;;
*)
  echo "unknown platform: $platform" >&2
  exit 2
  ;;
esac
