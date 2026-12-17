#!/usr/bin/env bash
# Pins the flake's package to a published release (build-and-release: Release binary pinned for
# Nix): downloads that release's AppImage and writes its version, address and hash to
# packaging/nix/release.json. The release workflow runs it after publishing and commits the file
# to main; the hash cannot be known before the release exists.
#
#   packaging/nix/pin.sh 0.2.0
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

die() {
  echo "pin: $*" >&2
  exit 1
}

[[ $# -eq 1 && $1 =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: packaging/nix/pin.sh <x.y.z>"
version=$1
file=packaging/nix/release.json

pinned=$(jq -r .version "$file")
if [[ $(printf '%s\n%s\n' "$pinned" "$version" | sort -V | tail -n 1) != "$version" ]]; then
  die "$version is older than the pinned $pinned"
fi

# A fork's workflow pins its own releases.
url="https://github.com/${GITHUB_REPOSITORY:-Dakes/Restgeld}/releases/download/$version/restgeld-$version-x86_64.AppImage"
download=$(mktemp)
trap 'rm -f "$download"' EXIT
status=$(curl -sSL -o "$download" -w '%{http_code}' "$url") || die "could not reach $url"
[[ $status == 200 ]] || die "release $version has no Linux binary yet ($url answered $status)"

# fetchurl's hash: SHA-256 of the file itself, as SRI.
hash="sha256-$(openssl dgst -sha256 -binary "$download" | base64 -w 0)"
jq -n --arg version "$version" --arg url "$url" --arg hash "$hash" \
  '{version: $version, url: $url, hash: $hash}' >"$file"
echo "pinned $version: $hash"
