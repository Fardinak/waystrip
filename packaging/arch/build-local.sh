#!/bin/bash
# Packages this checkout, uncommitted changes and new files included, instead of
# the release PKGBUILD names. Arguments go to makepkg, such as -fs.
set -euo pipefail

here="$(dirname "$(realpath "$0")")"
build="$here/build"
version="$(sed -n 's/^pkgver=//p' "$here/PKGBUILD")"
source="waystrip-$version.tar.gz"

rm -rf "$build"
mkdir "$build"
cp "$here/waystrip.install" "$build/"

# What the release's source would be, from the working tree. makepkg uses a
# source it finds beside the PKGBUILD instead of downloading it.
cd "$here/../.."
git ls-files -z --cached --others --exclude-standard |
  while IFS= read -rd '' file; do
    # Not the files deleted since the last commit.
    if [ -e "$file" ] || [ -L "$file" ]; then printf '%s\0' "$file"; fi
  done |
  tar -cz --null --files-from=- --transform="s,^,waystrip-$version/,S" -f "$build/$source"
sum="$(sha256sum "$build/$source")"
sed "s/^sha256sums=.*/sha256sums=('${sum%% *}')/" "$here/PKGBUILD" > "$build/PKGBUILD"

cd "$build"
SRCDEST="$build" BUILDDIR="$build" PKGDEST="${PKGDEST:-$here}" makepkg "$@"
