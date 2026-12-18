#!/usr/bin/env bash
# Packs restgeld-<version>-x86_64.AppImage from a release build (design D10).
# Usage: packaging/build-appimage.sh <version>     (run from the repository root on ubuntu-22.04)
# Build first with `cargo build --release --locked -p restgeld`. This script never builds: a
# build here, without the FinTS number in the environment, would replace the release binary by
# one without bank sync, and the packaging tools below never see the number.
set -euo pipefail

version=${1:?usage: build-appimage.sh <version>}
root=$(pwd)
work=$(mktemp -d)
appdir="$work/AppDir"

target_dir=${CARGO_TARGET_DIR:-target}
binary="$target_dir/release/restgeld"
[[ -x $binary ]] || {
  echo "build-appimage: no $binary; build it first with cargo build --release --locked -p restgeld" >&2
  exit 1
}

# The packaging tools, pinned by SHA-256, since the runtime is the start code of every AppImage
# on users' machines. These are the `continuous` builds that 0.1.0 shipped with: the tagged
# releases lack later fixes, among them the runtime's private extraction directories. When
# upstream replaces them the check fails; review the change upstream, then update the hash.
fetch() {
  curl -fsSL -o "$work/$1" "$2"
  echo "$3  $work/$1" | sha256sum --check --quiet - || {
    echo "build-appimage: $2 is not the pinned file (SHA-256 $3)" >&2
    exit 1
  }
}
fetch linuxdeploy https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage \
  36afdc02a991409fc418c110ecc23b1d0e89b792b437551d64a165c585efb0a1
fetch runtime https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 \
  617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
chmod +x "$work/linuxdeploy"

mkdir -p "$appdir/usr/bin" "$appdir/usr/share/doc/restgeld"
install -m755 "$binary" "$appdir/usr/bin/restgeld"
install -m644 NOTICES.md LICENSE "$appdir/usr/share/doc/restgeld/"
install -m644 crates/restgeld/assets/fonts/OFL.txt "$appdir/usr/share/doc/restgeld/OFL-InstrumentSans.txt"
# Also at the AppImage root, so users opening the image find them at once.
install -m644 NOTICES.md "$appdir/NOTICES.md"

# The Vulkan loader, the GPU driver and libwayland-client come from the host (design D10): the
# driver needs the host's libwayland-client, and an older bundled one hides it (Mesa 26 then fails
# with "undefined symbol: wl_fixes_interface"). GPUI opens libwayland-client with dlopen.
lib() { find /usr/lib /lib -name "$1" -print -quit; }
export APPIMAGE_EXTRACT_AND_RUN=1
export OUTPUT="$root/restgeld-${version}-x86_64.AppImage"
export LDAI_RUNTIME_FILE="$work/runtime"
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
