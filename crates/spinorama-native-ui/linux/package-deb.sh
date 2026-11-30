#!/bin/sh
set -eu

binary=$1
if [ ! -x "$binary" ]; then
    echo "Build the Linux release binary first." >&2
    exit 1
fi
if ! libraries=$(LC_ALL=C ldd -r "$binary" 2>&1) ||
    printf '%s\n' "$libraries" | grep -Eq 'not found|undefined symbol'; then
    printf '%s\n' "$libraries" >&2
    echo "Build the release binary on the distribution where the package will run." >&2
    exit 1
fi

repo=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
output="$repo/build/native/linux"
version=$(python3 - "$repo/Cargo.toml" <<'PY'
import sys
import tomllib

with open(sys.argv[1], "rb") as manifest:
    print(tomllib.load(manifest)["workspace"]["package"]["version"].replace("-", "~", 1))
PY
)
arch=$(dpkg --print-architecture)
mkdir -p "$output"
staging=$(mktemp -d "$output/.spinorama-XXXXXXXX")
trap 'rm -rf "$staging"' EXIT

package="$staging/debian/spinorama"
mkdir -p "$package/DEBIAN" "$package/usr/bin" "$package/usr/share/applications" \
    "$package/usr/share/icons/hicolor/16x16/apps" "$package/usr/share/doc/spinorama"
install -m 755 "$binary" "$package/usr/bin/spinorama"
install -m 644 "$repo/crates/spinorama-native-ui/linux/org.spinorama.app.desktop" \
    "$package/usr/share/applications/org.spinorama.app.desktop"
install -m 644 "$repo/datas/icons/favicon-16x16.png" \
    "$package/usr/share/icons/hicolor/16x16/apps/spinorama.png"
install -m 644 "$repo/LICENSE" "$package/usr/share/doc/spinorama/copyright"

cat > "$staging/debian/control" <<'EOF'
Source: spinorama
Maintainer: Pierre Aubert <pierre@spinorama.org>
Section: sound
Priority: optional

Package: spinorama
Architecture: any
Description: Spinorama loudspeaker and headphone measurements
EOF

cat > "$package/DEBIAN/control" <<EOF
Package: spinorama
Version: $version
Architecture: $arch
Maintainer: Pierre Aubert <pierre@spinorama.org>
Section: sound
Priority: optional
Recommends: mesa-vulkan-drivers
Homepage: https://www.spinorama.org/
Description: Explore loudspeaker and headphone measurements
 Browse catalogs, compare measurements, inspect plots, and find EQ presets.
EOF
shlibs=$(cd "$staging" && dpkg-shlibdeps -O -e debian/spinorama/usr/bin/spinorama)
case "$shlibs" in
    shlibs:Depends=*) dependencies=${shlibs#shlibs:Depends=} ;;
    *) echo "Could not resolve the Linux release binary's shared libraries." >&2; exit 1 ;;
esac
printf 'Depends: %s, libvulkan1\n' "$dependencies" >> "$package/DEBIAN/control"

filename="spinorama_${version}_${arch}.deb"
dpkg-deb --root-owner-group --build "$package" "$staging/$filename"
mv -f "$staging/$filename" "$output/$filename"
echo "$output/$filename"
