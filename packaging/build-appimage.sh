#!/usr/bin/env bash
# Builds restgeld-<version>-x86_64.AppImage from a release build (design D10).
# Usage: packaging/build-appimage.sh <version>     (run from the repository root on ubuntu-22.04)
set -euo pipefail

version=${1:?usage: build-appimage.sh <version>}
root=$(pwd)
work=$(mktemp -d)
appdir="$work/AppDir"

target_dir=${CARGO_TARGET_DIR:-target}

cargo build --release -p restgeld

mkdir -p "$appdir/usr/bin" "$appdir/usr/share/doc/restgeld"
install -m755 "$target_dir/release/restgeld" "$appdir/usr/bin/restgeld"
install -m644 NOTICES.md LICENSE "$appdir/usr/share/doc/restgeld/"
install -m644 crates/restgeld/assets/fonts/OFL.txt "$appdir/usr/share/doc/restgeld/OFL-InstrumentSans.txt"
# Also at the AppImage root, so users opening the image find them at once.
install -m644 NOTICES.md "$appdir/NOTICES.md"

curl -fsSL -o "$work/linuxdeploy" \
  https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage
chmod +x "$work/linuxdeploy"

# GPUI loads xkbcommon and wayland-client with dlopen, so ldd-based bundling misses them.
# The Vulkan loader and GPU driver deliberately come from the host.
lib() { find /usr/lib /lib -name "$1" -print -quit; }
export APPIMAGE_EXTRACT_AND_RUN=1
export OUTPUT="$root/restgeld-${version}-x86_64.AppImage"
"$work/linuxdeploy" \
  --appdir "$appdir" \
  --desktop-file packaging/restgeld.desktop \
  --icon-file packaging/restgeld.svg \
  --library "$(lib libxkbcommon.so.0)" \
  --library "$(lib libxkbcommon-x11.so.0)" \
  --library "$(lib libwayland-client.so.0)" \
  --library "$(lib libwayland-cursor.so.0)" \
  --output appimage

echo "built $OUTPUT"
