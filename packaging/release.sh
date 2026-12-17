#!/usr/bin/env bash
# Makes a release (build-and-release: Release script): sets the version in Cargo.toml and
# Cargo.lock, dates the top CHANGELOG section, commits "Release x.y.z", tags x.y.z and pushes main
# and the tag; the tag starts .github/workflows/release.yml, which builds and publishes the
# AppImage and the Windows zip, then commits the Nix pin of the AppImage to main.
#
#   packaging/release.sh patch|minor|major   bump the latest x.y.z tag
#   packaging/release.sh 0.1.0               an explicit version (needed for the first release)
#
# Run it from a shell with cargo (e.g. `nix develop`).
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

die() {
  echo "release: $*" >&2
  exit 1
}

[[ $# -eq 1 ]] || die "usage: packaging/release.sh <patch|minor|major|x.y.z>"
[[ $(git branch --show-current) == main ]] || die "not on main"
[[ -z $(git status --porcelain) ]] || die "the working tree has changes; commit or stash them first"
git fetch --quiet origin
[[ -z $(git rev-list HEAD..origin/main 2>/dev/null) ]] || die "main is behind origin/main; pull first"

latest=$(git tag --list | grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -n 1 || true)
case $1 in
  patch | minor | major)
    [[ -n $latest ]] || die "no x.y.z tag yet; give the version, e.g. packaging/release.sh 0.1.0"
    IFS=. read -r major minor patch <<<"$latest"
    case $1 in
      patch) patch=$((patch + 1)) ;;
      minor) minor=$((minor + 1)) patch=0 ;;
      major) major=$((major + 1)) minor=0 patch=0 ;;
    esac
    version="$major.$minor.$patch"
    ;;
  *)
    [[ $1 =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "'$1' is neither patch, minor, major nor a plain x.y.z version"
    version=$1
    ;;
esac
if git rev-parse -q --verify "refs/tags/$version" >/dev/null; then
  die "tag $version exists already"
fi
if [[ -n $latest && $(printf '%s\n%s\n' "$latest" "$version" | sort -V | tail -n 1) != "$version" ]]; then
  die "$version is older than the latest tag $latest"
fi

# The top section of the CHANGELOG becomes this release: "## [Unreleased]" or "## [x.y.z] -
# unreleased" (case does not matter), and it must list something.
heading=$(grep -m 1 '^## ' CHANGELOG.md || true)
lower=$(tr '[:upper:]' '[:lower:]' <<<"$heading")
[[ $lower == "## [unreleased]" || $lower == "## [$version] - unreleased" ]] ||
  die "CHANGELOG.md must start its sections with '## [Unreleased]' (found: '$heading')"
entries=$(awk '/^## /{n++; next} n==1 && /^- /{c++} END{print c+0}' CHANGELOG.md)
[[ $entries -gt 0 ]] || die "the top CHANGELOG section lists no changes"

echo "latest tag: ${latest:-none}"
echo "new tag:    $version"

trap 'echo "release: failed; undo the edits with: git checkout -- Cargo.toml Cargo.lock CHANGELOG.md" >&2' ERR
sed -i "/^\[workspace.package\]/,/^\[/ s/^version = \".*\"/version = \"$version\"/" Cargo.toml
grep -q "^version = \"$version\"" Cargo.toml || die "could not set the version in Cargo.toml"
# Rewrites only the workspace crates' entries; dependencies stay as they are.
cargo update --workspace --offline --quiet
grep -A 1 '^name = "restgeld"$' Cargo.lock | grep -q "^version = \"$version\"" ||
  die "Cargo.lock does not have the new version"
awk -v release="## [$version] - $(date +%F)" '
  !done && /^## / { print "## [Unreleased]"; print ""; print release; done = 1; next }
  { print }
' CHANGELOG.md >CHANGELOG.md.new
mv CHANGELOG.md.new CHANGELOG.md
trap - ERR

git commit --quiet -m "Release $version" -- Cargo.toml Cargo.lock CHANGELOG.md
git tag -a "$version" -m "restgeld $version"
echo "committed \"Release $version\" and tagged $version"
echo "Ctrl+C now keeps both local; undo with: git tag -d $version && git reset --hard HEAD~1"

echo -n "pushing in "
for i in 5 4 3 2 1; do
  echo -n "$i"
  for _ in 1 2 3; do
    echo -n "."
    sleep 0.333
  done
done
echo " pushing now"
git push --atomic origin main "$version"
echo "The release workflow commits the Nix pin to main when it is done: git pull afterwards."
