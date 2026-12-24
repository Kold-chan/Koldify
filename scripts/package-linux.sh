#!/bin/bash
# Builds Linux release assets (deb, rpm, Arch package, AppImage, tar.gz and a
# raw binary for the in-app updater). Works on Ubuntu/Debian runners.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${VERSION:-$(grep '^version = "' "$ROOT/Cargo.toml" | head -1 | cut -d'"' -f2)}"
GLIBC_MIN="${GLIBC_MIN:-2.39}"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN="${1:-$TARGET/release/Rustify}"
CLI="${2:-$TARGET/release/rustify-cli}"
OUT="${OUT:-$ROOT/dist/linux}"

test -f "$BIN" || { echo "missing binary: $BIN"; exit 1; }
test -f "$CLI" || { echo "missing CLI: $CLI"; exit 1; }
mkdir -p "$OUT"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
COMMON="$WORK/common"
mkdir -p "$COMMON/usr/bin" "$COMMON/usr/share/applications" \
         "$COMMON/usr/share/icons/hicolor/512x512/apps" \
         "$COMMON/usr/share/metainfo" \
         "$COMMON/usr/share/doc/rustify"

install -m 755 "$BIN" "$COMMON/usr/bin/Rustify"
install -m 755 "$CLI" "$COMMON/usr/bin/rustify-cli"
strip --strip-unneeded "$COMMON/usr/bin/Rustify" "$COMMON/usr/bin/rustify-cli" 2>/dev/null || true
install -m 755 "$COMMON/usr/bin/Rustify" "$OUT/Rustify-${VERSION}-linux-x86_64"
install -m 644 "$ROOT/assets/rustify_logo.png" "$COMMON/usr/share/icons/hicolor/512x512/apps/io.github.davidonchik.Rustify.png"
install -m 644 "$ROOT/packaging/linux/io.github.davidonchik.Rustify.desktop" "$COMMON/usr/share/applications/io.github.davidonchik.Rustify.desktop"
install -m 644 "$ROOT/packaging/linux/io.github.davidonchik.Rustify.metainfo.xml" "$COMMON/usr/share/metainfo/io.github.davidonchik.Rustify.metainfo.xml"
install -m 644 "$ROOT/README.md" "$COMMON/usr/share/doc/rustify/README.md"
install -m 644 "$ROOT/LINUX.md" "$COMMON/usr/share/doc/rustify/LINUX.md"
install -m 644 "$ROOT/LICENSE" "$COMMON/usr/share/doc/rustify/LICENSE"
if [ -f "$ROOT/crates/rustify-core/src/playplay/data/NOTICE.md" ]; then
    install -m 644 "$ROOT/crates/rustify-core/src/playplay/data/NOTICE.md" "$COMMON/usr/share/doc/rustify/PLAYPLAY_NOTICE.md"
fi

cat > "$COMMON/usr/share/doc/rustify/copyright" <<EOF
Rustify ${VERSION}
Copyright (c) 2026 Rustify contributors

MIT License (full text in /usr/share/doc/rustify/LICENSE)

Third-party notices:
The compiled binary embeds PlayPlay clean-room resources derived from
SpotiRip-Lossless (https://github.com/mcbabel/SpotiRip-Lossless), licensed
CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/).
See PLAYPLAY_NOTICE.md.
EOF

# Debian / Ubuntu
cp -a "$COMMON" "$WORK/deb"
mkdir -p "$WORK/deb/DEBIAN"
SIZE=$(du -sk "$COMMON" | cut -f1)
cat > "$WORK/deb/DEBIAN/control" <<EOF
Package: rustify
Version: ${VERSION}
Section: sound
Priority: optional
Architecture: amd64
Maintainer: Rustify <rustify@localhost>
Installed-Size: ${SIZE}
Depends: libc6 (>= ${GLIBC_MIN}), libasound2t64, libssl3t64, libgcc-s1, libzstd1, zlib1g, libxkbcommon0, libx11-6, libwayland-client0, libvulkan1
Recommends: xdg-utils, zenity | kdialog, mesa-vulkan-drivers
Description: Independent Spotify client with Liquid Glass UI
 Rustify is a native Spotify client built in Rust with its own playback engine.
 It supports browsing, search, library, playlists, queue/autoplay, lyrics,
 equalizer with effects, local files and Discord Rich Presence.
EOF
dpkg-deb --build --root-owner-group "$WORK/deb" "$OUT/rustify_${VERSION}_amd64.deb" >/dev/null

# RPM
mkdir -p "$WORK/rpm-src/rustify-${VERSION}" "$WORK/rpmbuild/SPECS" "$WORK/rpmbuild/SOURCES"
cp -a "$COMMON/." "$WORK/rpm-src/rustify-${VERSION}/"
tar -C "$WORK/rpm-src" -czf "$WORK/rpmbuild/SOURCES/rustify-${VERSION}.tar.gz" "rustify-${VERSION}"
cat > "$WORK/rpmbuild/SPECS/rustify.spec" <<EOF
%global debug_package %{nil}
Name: rustify
Version: ${VERSION}
Release: 1
Summary: Independent Spotify client with Liquid Glass UI
License: MIT AND CC-BY-NC-SA-4.0
BuildArch: x86_64
Source0: %{name}-%{version}.tar.gz
Requires: glibc >= ${GLIBC_MIN}, alsa-lib, openssl-libs, libgcc, zstd, zlib, libxkbcommon, libX11, wayland-client, vulkan-loader
%description
Rustify is a native Spotify client built in Rust with its own playback engine.
It supports browsing, search, library, playlists, queue/autoplay, lyrics,
equalizer with effects, local files and Discord Rich Presence.
%prep
%setup -q
%build
%install
mkdir -p %{buildroot}/usr/bin %{buildroot}/usr/share/applications %{buildroot}/usr/share/metainfo %{buildroot}/usr/share/icons/hicolor/512x512/apps %{buildroot}/usr/share/doc/rustify
install -m 0755 usr/bin/Rustify %{buildroot}/usr/bin/Rustify
install -m 0755 usr/bin/rustify-cli %{buildroot}/usr/bin/rustify-cli
install -m 0644 usr/share/applications/io.github.davidonchik.Rustify.desktop %{buildroot}/usr/share/applications/io.github.davidonchik.Rustify.desktop
install -m 0644 usr/share/metainfo/io.github.davidonchik.Rustify.metainfo.xml %{buildroot}/usr/share/metainfo/io.github.davidonchik.Rustify.metainfo.xml
install -m 0644 usr/share/icons/hicolor/512x512/apps/io.github.davidonchik.Rustify.png %{buildroot}/usr/share/icons/hicolor/512x512/apps/io.github.davidonchik.Rustify.png
cp -a usr/share/doc/rustify/. %{buildroot}/usr/share/doc/rustify/
%files
/usr/bin/Rustify
/usr/bin/rustify-cli
/usr/share/applications/io.github.davidonchik.Rustify.desktop
/usr/share/metainfo/io.github.davidonchik.Rustify.metainfo.xml
/usr/share/icons/hicolor/512x512/apps/io.github.davidonchik.Rustify.png
/usr/share/doc/rustify
%changelog
* Sun Dec 20 2026 Rustify <rustify@localhost> - ${VERSION}-1
- Rustify ${VERSION}
EOF
rpmbuild --define "_topdir $WORK/rpmbuild" -bb "$WORK/rpmbuild/SPECS/rustify.spec" > "$WORK/rpmbuild.log" 2>&1 || { tail -60 "$WORK/rpmbuild.log"; exit 1; }
cp "$(find "$WORK/rpmbuild/RPMS" -name '*.rpm' | head -1)" "$OUT/rustify-${VERSION}-1.x86_64.rpm"

# Portable tar.gz
mkdir -p "$WORK/tar/rustify-${VERSION}-linux-x86_64"
cp "$COMMON/usr/bin/Rustify" "$COMMON/usr/bin/rustify-cli" "$ROOT/assets/rustify_logo.png" \
   "$COMMON/usr/share/metainfo/io.github.davidonchik.Rustify.metainfo.xml" \
   "$ROOT/README.md" "$ROOT/LINUX.md" "$ROOT/LICENSE" "$COMMON/usr/share/doc/rustify/copyright" \
   "$WORK/tar/rustify-${VERSION}-linux-x86_64/"
if [ -f "$COMMON/usr/share/doc/rustify/PLAYPLAY_NOTICE.md" ]; then
    cp "$COMMON/usr/share/doc/rustify/PLAYPLAY_NOTICE.md" "$WORK/tar/rustify-${VERSION}-linux-x86_64/"
fi
cat > "$WORK/tar/rustify-${VERSION}-linux-x86_64/install.sh" <<'EOF'
#!/bin/sh
set -eu
DIR="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
BIN="$PREFIX/bin"
DATA="${XDG_DATA_HOME:-$PREFIX/share}"
mkdir -p "$BIN" "$DATA/applications" "$DATA/metainfo" "$DATA/icons/hicolor/512x512/apps"
install -m 755 "$DIR/Rustify" "$BIN/Rustify"
install -m 755 "$DIR/rustify-cli" "$BIN/rustify-cli"
install -m 644 "$DIR/rustify_logo.png" "$DATA/icons/hicolor/512x512/apps/io.github.davidonchik.Rustify.png"
install -m 644 "$DIR/io.github.davidonchik.Rustify.metainfo.xml" "$DATA/metainfo/io.github.davidonchik.Rustify.metainfo.xml"
cat > "$DATA/applications/io.github.davidonchik.Rustify.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Rustify
GenericName=Music Player
Comment=Independent Spotify client
Exec="$BIN/Rustify"
Icon=io.github.davidonchik.Rustify
Terminal=false
Categories=AudioVideo;Audio;Player;
Keywords=music;spotify;player;streaming;
StartupNotify=true
StartupWMClass=rustify
DESKTOP
chmod 644 "$DATA/applications/io.github.davidonchik.Rustify.desktop"
echo "Installed: $BIN/Rustify"
EOF
chmod 755 "$WORK/tar/rustify-${VERSION}-linux-x86_64/Rustify" "$WORK/tar/rustify-${VERSION}-linux-x86_64/rustify-cli" "$WORK/tar/rustify-${VERSION}-linux-x86_64/install.sh"
tar -C "$WORK/tar" -czf "$OUT/rustify-${VERSION}-linux-x86_64.tar.gz" "rustify-${VERSION}-linux-x86_64"

# AppImage
APPDIR="$WORK/AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/512x512/apps" "$APPDIR/usr/share/metainfo" "$APPDIR/usr/share/doc/rustify"
cp -a "$COMMON/." "$APPDIR/"
cp "$COMMON/usr/share/applications/io.github.davidonchik.Rustify.desktop" "$APPDIR/io.github.davidonchik.Rustify.desktop"
cp "$ROOT/assets/rustify_logo.png" "$APPDIR/io.github.davidonchik.Rustify.png"
cp "$ROOT/assets/rustify_logo.png" "$APPDIR/.DirIcon"
printf '#!/bin/sh\nset -e\nHERE="$(dirname "$(readlink -f "$0")")"\nexec "$HERE/usr/bin/Rustify" "$@"\n' > "$APPDIR/AppRun"
chmod 755 "$APPDIR/AppRun"
TOOLS="${TOOLS:-$ROOT/dist/.cache-tools}"
mkdir -p "$TOOLS"
APPIMAGETOOL="${APPIMAGETOOL:-$TOOLS/appimagetool-x86_64.AppImage}"
if [ ! -x "$APPIMAGETOOL" ]; then
    curl -L --fail --retry 3 -m 180 -o "$APPIMAGETOOL" \
        "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
    chmod +x "$APPIMAGETOOL"
fi
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$APPIMAGETOOL" --no-appstream "$APPDIR" "$OUT/Rustify-${VERSION}-x86_64.AppImage" > "$WORK/appimagetool.log" 2>&1 || { cat "$WORK/appimagetool.log"; exit 1; }

# Arch Linux
AROOT="$WORK/arch"
mkdir -p "$AROOT/usr/bin" "$AROOT/usr/share/applications" "$AROOT/usr/share/metainfo" "$AROOT/usr/share/icons/hicolor/512x512/apps" "$AROOT/usr/share/doc/rustify"
cp "$COMMON/usr/bin/Rustify" "$COMMON/usr/bin/rustify-cli" "$AROOT/usr/bin/"
cp "$COMMON/usr/share/applications/io.github.davidonchik.Rustify.desktop" "$AROOT/usr/share/applications/"
cp "$COMMON/usr/share/metainfo/io.github.davidonchik.Rustify.metainfo.xml" "$AROOT/usr/share/metainfo/"
cp "$COMMON/usr/share/icons/hicolor/512x512/apps/io.github.davidonchik.Rustify.png" "$AROOT/usr/share/icons/hicolor/512x512/apps/"
cp -a "$COMMON/usr/share/doc/rustify/." "$AROOT/usr/share/doc/rustify/"
BUILDDATE=$(date +%s)
SIZE=$(du -sb "$AROOT" | cut -f1)
cat > "$AROOT/.PKGINFO" <<EOF
# Generated by package script
pkgname = rustify
pkgbase = rustify
pkgver = ${VERSION}-1
pkgdesc = Independent Spotify client with Liquid Glass UI
builddate = ${BUILDDATE}
packager = Rustify <rustify@localhost>
size = ${SIZE}
arch = x86_64
license = MIT
license = CC-BY-NC-SA-4.0
depend = glibc>=${GLIBC_MIN}
depend = alsa-lib
depend = openssl
depend = gcc-libs
depend = zstd
depend = zlib
depend = libxkbcommon
depend = libx11
depend = wayland
depend = vulkan-icd-loader
optdepend = xdg-utils: open links in browser
optdepend = zenity: folder picker
optdepend = kdialog: folder picker
optdepend = mesa: software Vulkan fallback
EOF
cat > "$AROOT/.BUILDINFO" <<EOF
format = 2
pkgname = rustify
pkgbase = rustify
pkgver = ${VERSION}-1
pkgarch = x86_64
packager = Rustify <rustify@localhost>
builddate = ${BUILDDATE}
builddir = /build
EOF
(cd "$AROOT" && LC_ALL=C.UTF-8 bsdtar --format=mtree --options='!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link' --uid 0 --gid 0 -czf "$WORK/mtree" .)
mv "$WORK/mtree" "$AROOT/.MTREE"
tar --zstd --numeric-owner --owner=0 --group=0 -cf "$OUT/rustify-${VERSION}-1-x86_64.pkg.tar.zst" -C "$AROOT" .PKGINFO .BUILDINFO .MTREE usr

(
  cd "$OUT"
  sha256sum "rustify_${VERSION}_amd64.deb" \
            "rustify-${VERSION}-1.x86_64.rpm" \
            "rustify-${VERSION}-1-x86_64.pkg.tar.zst" \
            "rustify-${VERSION}-linux-x86_64.tar.gz" \
            "Rustify-${VERSION}-x86_64.AppImage" \
            "Rustify-${VERSION}-linux-x86_64" > SHA256SUMS.txt
)
ls -lh "$OUT" | tail -12
