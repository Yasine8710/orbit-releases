#!/bin/bash
# Builds the Linux release files from one release binary: .deb (Ubuntu, Debian, Mint), .rpm (Fedora, openSUSE), AppImage
# (any distro with WebKitGTK 4.1) and a .tar.gz, plus SHA256SUMS. Build the binary on Ubuntu 22.04 (glibc 2.35) so the
# files run on 22.04 and newer.
# usage: scripts/linux-package.sh <orbit binary> <out dir>     (needs dpkg-deb, rpmbuild, ImageMagick, curl)
set -euo pipefail
bin=$(realpath "$1"); out=$(realpath -m "$2")
repo=$(cd "$(dirname "$0")/.." && pwd)
version=$(tr -d '\r' < "$repo/src/crates/orbit-app/Cargo.toml" | sed -n 's/^version = "\(.*\)"/\1/p' | head -1)
name=orbit-rs
# The machine's arch, so run this where the binary was built: x86_64 or aarch64 (Raspberry Pi, #82).
arch=$(uname -m)
case $arch in
    x86_64) debarch=amd64; toolsum=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 ;;
    aarch64) debarch=arm64; toolsum=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158 ;;
    *) echo "unsupported arch $arch" >&2; exit 1 ;;
esac
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$out"

# The installed tree, shared by every format.
root=$work/root
install -Dm755 "$bin" "$root/usr/bin/$name"
install -Dm644 "$repo/data/linux/$name.desktop" "$root/usr/share/applications/$name.desktop"
install -Dm644 "$repo/data/linux/$name.metainfo.xml" "$root/usr/share/metainfo/$name.metainfo.xml"
install -Dm644 "$repo/LICENSE" "$root/usr/share/doc/$name/copyright"
for s in 16 24 32 48 64 128 256; do
    mkdir -p "$root/usr/share/icons/hicolor/${s}x$s/apps"
    convert "$repo/src/ui/assets/icon.png" -resize "${s}x$s" "$root/usr/share/icons/hicolor/${s}x$s/apps/$name.png"
done
kb=$(du -sk "$root/usr" | cut -f1)

# .deb
deb=$work/deb; cp -a "$root" "$deb"; mkdir -p "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<EOF
Package: $name
Version: $version
Architecture: $debarch
Maintainer: Orbit <https://github.com/Yasine8710/orbit/issues>
Installed-Size: $kb
Depends: libwebkit2gtk-4.1-0, libgtk-3-0, libayatana-appindicator3-1
Recommends: tesseract-ocr, speech-dispatcher, gnome-shell-extension-appindicator | plasma-workspace
Section: utils
Priority: optional
Homepage: https://github.com/Yasine8710/orbit
Description: AI at your cursor
 Select text in any app, press a shortcut and pick an action from a ring at
 your cursor: translate, explain, rewrite, summarize and more.
EOF
dpkg-deb --root-owner-group -Zxz --build "$deb" "$out/${name}_${version}_$debarch.deb" >/dev/null

# .rpm (the files are already built: the spec only lists them)
rpm=$work/rpm; mkdir -p "$rpm"/{BUILD,RPMS,SPECS}
cat > "$rpm/SPECS/$name.spec" <<EOF
Name: $name
Version: $version
Release: 1
Summary: AI at your cursor
License: MIT
URL: https://github.com/Yasine8710/orbit
Requires: webkit2gtk4.1, gtk3, libayatana-appindicator-gtk3
Recommends: tesseract, speech-dispatcher
AutoReqProv: no
%description
Select text in any app, press a shortcut and pick an action from a ring at your cursor.
%install
cp -a $root/. %{buildroot}/
%files
/usr/bin/$name
/usr/share/applications/$name.desktop
/usr/share/metainfo/$name.metainfo.xml
/usr/share/doc/$name
/usr/share/icons/hicolor/*/apps/$name.png
EOF
rpmbuild -bb --quiet --define "_topdir $rpm" --define "_build_id_links none" --target "$arch" "$rpm/SPECS/$name.spec" >/dev/null 2>&1
cp "$rpm/RPMS/$arch/"*.rpm "$out/$name-$version-1.$arch.rpm"

# AppImage: WebKitGTK and GTK come from the system, like the .deb. appimagetool is pinned by version and checksum.
tool=$work/appimagetool
curl -sSfL -o "$tool" https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage
echo "$toolsum  $tool" | sha256sum -c --quiet
chmod +x "$tool"
app=$work/Orbit.AppDir; cp -a "$root" "$app"
{ cat "$repo/data/linux/$name.desktop"; printf 'X-AppImage-Name=Orbit\nX-AppImage-Version=%s\nX-AppImage-Arch=%s\nX-AppImage-Homepage=https://github.com/Yasine8710/orbit\nX-AppImage-UpdateURL=https://github.com/Yasine8710/orbit\n' "$version" "$arch"; } > "$app/$name.desktop"
cp "$root/usr/share/icons/hicolor/256x256/apps/$name.png" "$app/$name.png"
printf '#!/bin/sh\nexec "$(dirname "$(readlink -f "$0")")/usr/bin/%s" "$@"\n' "$name" > "$app/AppRun"; chmod +x "$app/AppRun"
# Update information for AppImageUpdate and AppImage managers (#79). latest-all: the Linux beta is a pre-release,
# and plain `latest` skips pre-releases. appimagetool writes the .zsync next to the AppImage; upload both.
update="gh-releases-zsync|Yasine8710|orbit|latest-all|Orbit-*-$arch.AppImage.zsync"
(cd "$out" && ARCH=$arch "$tool" --appimage-extract-and-run --no-appstream -u "$update" "$app" "Orbit-$version-$arch.AppImage" >/dev/null 2>&1)
test -s "$out/Orbit-$version-$arch.AppImage.zsync"

# .tar.gz
tgz=$work/$name-$version-$arch; mkdir -p "$tgz"; cp -a "$root/usr" "$tgz/"
tar -C "$work" -czf "$out/$name-$version-$arch.tar.gz" "$name-$version-$arch"

cd "$out" && sha256sum ./*.deb ./*.rpm ./*.AppImage ./*.zsync ./*.tar.gz | sed 's| \./| |' > SHA256SUMS
ls -l "$out"
