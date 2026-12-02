#!/bin/sh
# Turns the prebuilt Linux tarball of a release (axolot-<version>-linux-<arch>.tar.gz, made by
# version.sh) into the native package of each distro family:
#
#   packaging/linux/packages.sh deb      <tarball> <output>   # Debian, Ubuntu, Mint (dpkg-deb)
#   packaging/linux/packages.sh rpm      <tarball> <output>   # Fedora, openSUSE (rpmbuild)
#   packaging/linux/packages.sh arch     <tarball> <output>   # Arch, CachyOS, Manjaro (makepkg)
#   packaging/linux/packages.sh appimage <tarball> <output>   # any distro (appimagetool)
#
# Each one runs on its own family (the CI uses the official containers): deb needs dpkg-dev, rpm
# needs rpm-build, arch needs makepkg and a user that is not root, appimage needs file and downloads
# appimagetool and the AppImage runtime (fixed versions, checked with SHA-256).
#
# Every package has the same files as instalar.sh puts in /usr/local: the executable in
# /usr/bin, its minimal FFmpeg 7.1 in /usr/lib/axolot (Axolot looks there, ../lib/axolot, when the
# distro has no FFmpeg it can use), the menu entry, the icon, the metainfo, the sysctl.d file
# (a 4 MB network buffer) and the udev rule for PlayStation controllers through hidraw.
set -eu

formato=${1:?format: deb, rpm, arch or appimage}
paquete=${2:?the axolot-<version>-linux-<arch>.tar.gz tarball}
salida=${3:?output folder}

ID=io.github.Josue2727.Axolot
RESUMEN='Play your PS5, PS4, Xbox or any other console on your PC'
URL=https://github.com/Josue2727/Axolot
MANTENEDOR='Josue2727 <94129464+Josue2727@users.noreply.github.com>'

# appimagetool 1.9.1 and the type2 runtime 20251108 (both MIT).
# Their SHA-256 for each machine are in paquete_appimage.
APPIMAGETOOL_URL=https://github.com/AppImage/appimagetool/releases/download/1.9.1
RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/20251108

falla() {
  echo "packages.sh: $*" >&2
  exit 1
}

[ -f "$paquete" ] || falla "no such tarball: $paquete"
paquete=$(cd "$(dirname "$paquete")" && pwd)/$(basename "$paquete")
mkdir -p "$salida"
salida=$(cd "$salida" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

tar -xzf "$paquete" -C "$tmp"
src=$(find "$tmp" -mindepth 1 -maxdepth 1 -type d -name 'axolot-*-linux-*' | head -n 1)
[ -n "$src" ] && [ -x "$src/axolot" ] || falla "$paquete has no axolot-<version>-linux-<arch>/axolot"
version=$(tr -d ' \n' <"$src/VERSION")
arq=${src##*-linux-}
case $arq in
  x86_64 | aarch64) ;;
  *) falla "unknown architecture in the tarball name: $arq" ;;
esac

# The tree under / that every package installs (in $1).
arbol() {
  r=$1
  install -Dm755 "$src/axolot" "$r/usr/bin/axolot"
  mkdir -p "$r/usr/lib/axolot"
  cp -P "$src"/lib/* "$r/usr/lib/axolot/"
  install -Dm644 "$src/$ID.desktop" "$r/usr/share/applications/$ID.desktop"
  install -Dm644 "$src/$ID.metainfo.xml" "$r/usr/share/metainfo/$ID.metainfo.xml"
  install -Dm644 "$src/$ID.png" "$r/usr/share/icons/hicolor/512x512/apps/$ID.png"
  install -Dm644 "$src/60-axolot.conf" "$r/usr/lib/sysctl.d/60-axolot.conf"
  install -Dm644 "$src/70-axolot.rules" "$r/usr/lib/udev/rules.d/70-axolot.rules"
}

# After installing: apply the network buffer and the controller rule without a reboot.
POST_INSTALACION='sysctl -q -p /usr/lib/sysctl.d/60-axolot.conf >/dev/null 2>&1 || true
udevadm control --reload-rules >/dev/null 2>&1 || true
udevadm trigger --subsystem-match=hidraw >/dev/null 2>&1 || true'

paquete_deb() {
  case $arq in x86_64) debarq=amd64 ;; aarch64) debarq=arm64 ;; esac
  r=$tmp/deb
  arbol "$r"
  install -Dm644 "$src/LICENSE" "$r/usr/share/doc/axolot/copyright"
  cp -r "$src/licenses" "$r/usr/share/doc/axolot/licenses"

  # What the executable links against (libc, libgcc...), as dpkg-shlibdeps sees it; the rest is
  # loaded with dlopen and goes by hand.
  mkdir -p "$tmp/shl/debian"
  printf 'Source: axolot\n\nPackage: axolot\nArchitecture: any\n' >"$tmp/shl/debian/control"
  enlazado=$(cd "$tmp/shl" && dpkg-shlibdeps -O -e"$r/usr/bin/axolot" 2>/dev/null |
    sed -n 's/^shlibs:Depends=//p')
  [ -n "$enlazado" ] || falla "dpkg-shlibdeps found nothing"
  # Loaded with dlopen: Wayland, Vulkan, fontconfig and Opus; the bundled FFmpeg links libva and
  # libdrm.
  depende="$enlazado, libwayland-client0, libvulkan1, libfontconfig1, libopus0, libva2, libva-drm2, libdrm2"

  mkdir -p "$r/DEBIAN"
  cat >"$r/DEBIAN/control" <<EOF
Package: axolot
Version: $(echo "$version" | tr '-' '~')
Architecture: $debarq
Maintainer: $MANTENEDOR
Installed-Size: $(du -sk "$r/usr" | cut -f1)
Depends: $depende
Recommends: libsdl3-0, mesa-vulkan-drivers, fonts-noto-core, fonts-noto-cjk, xdg-desktop-portal
Suggests: obs-studio, v4l2loopback-dkms
Section: games
Priority: optional
Homepage: $URL
Description: $RESUMEN
 Remote Play for PS5 and PS4 (at home or over the internet), Xbox Remote Play on
 your home network (beta), and any other console through a USB HDMI capture card,
 with clips, recording and streaming through OBS Studio.
EOF
  # shellcheck disable=SC2016
  printf '#!/bin/sh\nset -e\nif [ "$1" = configure ]; then\n%s\nfi\n' "$POST_INSTALACION" >"$r/DEBIAN/postinst"
  chmod 755 "$r/DEBIAN/postinst"
  dpkg-deb --root-owner-group -Zxz --build "$r" "$salida/axolot_${version}_$debarq.deb" >/dev/null
  echo "$salida/axolot_${version}_$debarq.deb"
}

paquete_rpm() {
  top=$tmp/rpmbuild
  mkdir -p "$top/SPECS" "$top/RPMS"
  # Requires by soname, so one package serves Fedora and openSUSE (their package names differ).
  # The bundled FFmpeg neither provides nor requires anything outside the package.
  cat >"$top/SPECS/axolot.spec" <<EOF
%global debug_package %{nil}
%global _build_id_links none
%global __strip /bin/true
%global __provides_exclude_from ^/usr/lib/axolot/.*\$
%global __requires_exclude ^lib(avcodec|avutil|swscale)\\\\.so.*\$

Name: axolot
Version: $(echo "$version" | tr '-' '~')
Release: 1
Summary: $RESUMEN
License: AGPL-3.0-only
URL: $URL
Requires: libwayland-client.so.0()(64bit)
Requires: libvulkan.so.1()(64bit)
Requires: libfontconfig.so.1()(64bit)
Requires: libopus.so.0()(64bit)
Requires: libva.so.2()(64bit)
Requires: libva-drm.so.2()(64bit)
Recommends: libSDL3.so.0()(64bit)

%description
Remote Play for PS5 and PS4 (at home or over the internet), Xbox Remote Play on your home
network (beta), and any other console through a USB HDMI capture card, with clips, recording
and streaming through OBS Studio.

%install
sh -c '. "%{_axolot_funcs}"; arbol %{buildroot}'
install -Dm644 "%{_axolot_src}/LICENSE" %{buildroot}%{_licensedir}/axolot/LICENSE
cp -r "%{_axolot_src}/licenses" %{buildroot}%{_licensedir}/axolot/licenses

%post
$POST_INSTALACION

%files
%license %{_licensedir}/axolot
/usr/bin/axolot
/usr/lib/axolot
/usr/share/applications/$ID.desktop
/usr/share/metainfo/$ID.metainfo.xml
/usr/share/icons/hicolor/512x512/apps/$ID.png
/usr/lib/sysctl.d/60-axolot.conf
/usr/lib/udev/rules.d/70-axolot.rules
EOF
  # %install calls arbol() from this same file, with the unpacked tarball.
  {
    echo "src='$src'"
    echo "ID='$ID'"
    sed -n '/^arbol() {$/,/^}$/p' "$0"
  } >"$tmp/funciones.sh"
  rpmbuild -bb --quiet --define "_topdir $top" --define "_axolot_src $src" \
    --define "_axolot_funcs $tmp/funciones.sh" "$top/SPECS/axolot.spec"
  for f in "$top"/RPMS/*/*.rpm; do
    cp "$f" "$salida/"
    echo "$salida/$(basename "$f")"
  done
}

paquete_arch() {
  [ "$(id -u)" -ne 0 ] || falla "makepkg does not run as root: use another user"
  d=$tmp/arch
  mkdir -p "$d"
  cp "$paquete" "$d/"
  # The sed copies arbol()'s body: the dollar signs in its quotes are for sed, not this shell.
  # shellcheck disable=SC2016
  cat >"$d/PKGBUILD" <<EOF
pkgname=axolot-bin
pkgver=$(echo "$version" | tr '-' '_')
pkgrel=1
pkgdesc='$RESUMEN'
arch=('$arq')
url='$URL'
license=('AGPL-3.0-only')
provides=('axolot')
conflicts=('axolot')
depends=('glibc' 'gcc-libs' 'opus' 'libva' 'libdrm' 'vulkan-icd-loader' 'libxkbcommon'
         'libxkbcommon-x11' 'wayland' 'libxcb' 'fontconfig' 'freetype2' 'alsa-lib' 'systemd-libs')
optdepends=('sdl3: more game controllers'
            'noto-fonts-cjk: Japanese, Chinese and Korean text'
            'noto-fonts: Hindi, Tamil, Bengali, Thai, Amharic, Hebrew and other scripts'
            'xdg-desktop-portal: open the browser for the PSN sign-in'
            'obs-studio: recording and clips')
options=('!strip' '!debug')
source=('$(basename "$paquete")')
sha256sums=('SKIP')

package() {
  ID='$ID'
  r=\$pkgdir
  src="\$srcdir/$(basename "$src")"
$(sed -n '/^arbol() {$/,/^}$/{/^arbol() {$/d;/^}$/d;/r=\$1/d;p;}' "$0")
  install -Dm644 "\$src/LICENSE" "\$pkgdir/usr/share/licenses/axolot-bin/LICENSE"
  cp -r "\$src/licenses" "\$pkgdir/usr/share/licenses/axolot-bin/licenses"
}
EOF
  (cd "$d" && PKGDEST="$salida" makepkg -f --nodeps --noconfirm >/dev/null)
  ls "$salida"/axolot-bin-*.pkg.tar.*
}

paquete_appimage() {
  case $(uname -m) in
    x86_64 | aarch64) ;;
    *) falla "appimagetool runs on x86_64 or aarch64" ;;
  esac
  [ "$(uname -m)" = "$arq" ] || falla "build the $arq AppImage on an $arq machine"
  command -v file >/dev/null || falla "appimagetool needs the file command: install file"
  case $arq in
    x86_64)
      sha_tool=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
      sha_runtime=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
      ;;
    aarch64)
      sha_tool=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
      sha_runtime=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
      ;;
  esac
  curl -fsSLo "$tmp/appimagetool" "$APPIMAGETOOL_URL/appimagetool-$arq.AppImage"
  curl -fsSLo "$tmp/runtime" "$RUNTIME_URL/runtime-$arq"
  echo "$sha_tool  $tmp/appimagetool" | sha256sum -c --quiet - || falla "appimagetool: bad SHA-256"
  echo "$sha_runtime  $tmp/runtime" | sha256sum -c --quiet - || falla "AppImage runtime: bad SHA-256"
  chmod 755 "$tmp/appimagetool"

  a=$tmp/Axolot.AppDir
  arbol "$a"
  install -Dm644 "$src/LICENSE" "$a/usr/share/licenses/axolot/LICENSE"
  cp -r "$src/licenses" "$a/usr/share/licenses/axolot/licenses"
  # In an AppImage the sysctl.d file and the udev rule do nothing: instalar.sh --todos or the
  # distro package set them up. They stay inside for reference.
  cp "$src/$ID.desktop" "$a/$ID.desktop"
  cp "$src/$ID.png" "$a/$ID.png"
  ln -s usr/bin/axolot "$a/AppRun"
  # No FUSE inside containers: appimagetool unpacks itself and runs.
  ARCH=$arq APPIMAGE_EXTRACT_AND_RUN=1 "$tmp/appimagetool" --no-appstream \
    --runtime-file "$tmp/runtime" "$a" "$salida/Axolot-$version-$arq.AppImage"
  echo "$salida/Axolot-$version-$arq.AppImage"
}

case $formato in
  deb) paquete_deb ;;
  rpm) paquete_rpm ;;
  arch) paquete_arch ;;
  appimage) paquete_appimage ;;
  *) falla "unknown format $formato (deb, rpm, arch or appimage)" ;;
esac
