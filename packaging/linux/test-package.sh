#!/bin/sh
# Installs a package made by packages.sh with this distro's own package manager, so its declared
# dependencies are what brings in the libraries; checks that the executable and its FFmpeg find
# everything they need; opens the app with humo.sh (Xvfb + software Vulkan); and removes it again.
# Run it as root in a fresh container or VM (the CI uses the official distro images):
#
#   packaging/linux/test-package.sh deb      <folder>   # Debian, Ubuntu
#   packaging/linux/test-package.sh rpm      <folder>   # Fedora, openSUSE
#   packaging/linux/test-package.sh arch     <folder>   # Arch
#   packaging/linux/test-package.sh appimage <folder>   # any of the above
set -eu

tipo=${1:?deb, rpm, arch or appimage}
carpeta=${2:?folder with the packages}
carpeta=$(cd "$carpeta" && pwd)
aqui=$(cd "$(dirname "$0")" && pwd)
arq=$(uname -m)

falla() {
  echo "test-package.sh: $*" >&2
  exit 1
}

# The only file that matches the pattern.
uno() {
  # shellcheck disable=SC2086
  set -- $1
  [ $# -eq 1 ] && [ -e "$1" ] || falla "expected one package, found: $*"
  echo "$1"
}

# What the package must bring: the libraries the executable and the bundled FFmpeg link against,
# and the ones Axolot opens with dlopen. The bundled FFmpeg libraries find each other because
# Axolot opens libavutil first, so ldd looks for them in their own folder too.
revisar() {
  for f in /usr/bin/axolot /usr/lib/axolot/*.so.*; do
    if LD_LIBRARY_PATH=/usr/lib/axolot ldd "$f" | grep -q "not found"; then
      LD_LIBRARY_PATH=/usr/lib/axolot ldd "$f" | grep "not found" >&2
      falla "$f: libraries missing after installing the package"
    fi
  done
  for l in libwayland-client.so.0 libvulkan.so.1 libfontconfig.so.1 libopus.so.0; do
    ldconfig -p | grep -q "$l" || falla "$l is not installed: the package should depend on it"
  done
  echo "test-package.sh: every library is there"
}

# shellcheck disable=SC1091
. /etc/os-release
familia="${ID:-} ${ID_LIKE:-}"

case $tipo in
  deb)
    case $arq in x86_64) debarq=amd64 ;; aarch64) debarq=arm64 ;; *) falla "unknown machine $arq" ;; esac
    p=$(uno "$carpeta/axolot_*_$debarq.deb")
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends "$p"
    revisar
    apt-get install -y -qq --no-install-recommends xvfb xauth mesa-vulkan-drivers libgl1-mesa-dri \
      fonts-dejavu-core
    sh "$aqui/humo.sh" /usr/bin/axolot
    apt-get remove -y -qq axolot
    ;;
  rpm)
    p=$(uno "$carpeta/axolot-*.$arq.rpm")
    case " $familia " in
      *" suse "* | *" opensuse "*)
        if rpm -q busybox-gawk >/dev/null 2>&1; then
          zypper --non-interactive install --force-resolution gawk
        fi
        zypper --non-interactive install --no-recommends --allow-unsigned-rpm "$p"
        revisar
        zypper --non-interactive install --no-recommends xorg-x11-server-Xvfb libvulkan_lvp Mesa-dri \
          dejavu-fonts
        sh "$aqui/humo.sh" /usr/bin/axolot
        zypper --non-interactive remove axolot
        ;;
      *)
        dnf install -y -q --setopt=install_weak_deps=False "$p"
        revisar
        dnf install -y -q --setopt=install_weak_deps=False xorg-x11-server-Xvfb mesa-vulkan-drivers \
          mesa-dri-drivers dejavu-sans-fonts
        sh "$aqui/humo.sh" /usr/bin/axolot
        dnf remove -y -q axolot
        ;;
    esac
    ;;
  arch)
    p=$(uno "$carpeta/axolot-bin-*-$arq.pkg.tar.zst")
    pacman -Syu --noconfirm
    pacman -U --noconfirm "$p"
    revisar
    pacman -S --noconfirm --needed xorg-server-xvfb vulkan-swrast mesa ttf-dejavu
    sh "$aqui/humo.sh" /usr/bin/axolot
    pacman -R --noconfirm axolot-bin
    ;;
  appimage)
    # The libraries a desktop already has: an AppImage brings only Axolot and its FFmpeg.
    p=$(uno "$carpeta/Axolot-*-$arq.AppImage")
    chmod 755 "$p"
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends libxcb1 libxkbcommon0 libxkbcommon-x11-0 \
      libasound2t64 libudev1 libfontconfig1 libwayland-client0 libvulkan1 libva2 libva-drm2 libdrm2 \
      libopus0 xvfb xauth mesa-vulkan-drivers libgl1-mesa-dri fonts-dejavu-core
    # No FUSE in a container: the AppImage unpacks itself to a temporary folder and runs from there.
    APPIMAGE_EXTRACT_AND_RUN=1 sh "$aqui/humo.sh" "$p"
    echo "test-package.sh: the AppImage opens"
    exit 0
    ;;
  *) falla "unknown type $tipo (deb, rpm, arch or appimage)" ;;
esac

[ ! -e /usr/bin/axolot ] || falla "removing the package left /usr/bin/axolot"
[ ! -e /usr/lib/axolot ] || falla "removing the package left /usr/lib/axolot"
echo "test-package.sh: $tipo installs, opens and goes away cleanly"
