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

# The Vulkan loader, the GPU driver and libwayland-client come from the host (design D10): the
# driver needs the host's libwayland-client, and an older bundled one hides it (Mesa 26 then fails
# with "undefined symbol: wl_fixes_interface"). GPUI opens libwayland-client with dlopen.
lib() { find /usr/lib /lib -name "$1" -print -quit; }
export APPIMAGE_EXTRACT_AND_RUN=1
export OUTPUT="$root/restgeld-${version}-x86_64.AppImage"
"$work/linuxdeploy" \
  --appdir "$appdir" \
  --desktop-file packaging/restgeld.desktop \
  --icon-file packaging/restgeld.svg \
  --library "$(lib libxkbcommon.so.0)" \
  --library "$(lib libxkbcommon-x11.so.0)" \
  --output appimage

bundled_wayland=$(find "$appdir" -name 'libwayland-*.so*')
if [[ -n $bundled_wayland ]]; then
  echo "build-appimage: libwayland must come from the host, but was bundled: $bundled_wayland" >&2
  exit 1
fi
echo "built $OUTPUT"
