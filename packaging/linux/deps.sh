#!/bin/sh
# Instala lo que hace falta para compilar y probar Axolot en esta distro (como root o con sudo):
#
#   sudo packaging/linux/deps.sh            # compilar y correr las pruebas
#   sudo packaging/linux/deps.sh --humo     # además, lo de humo.sh y probar-instalar.sh
#   packaging/linux/deps.sh --mostrar       # solo dice la orden que correría (sin root)
#
# Lo usan instalar.sh, el CI (.github/workflows/linux.yml) y las pruebas en máquinas virtuales,
# así que lo que pasa en CI se puede repetir en local. Distros: Debian, Ubuntu y Linux Mint;
# Fedora; Arch y CachyOS; openSUSE. En NixOS no hace falta: lo trae packaging/linux/nix.
# Rust no se instala aquí: usa rustup (https://rustup.rs) con el canal de rust-toolchain.toml.
set -eu

humo='' mostrar=''
for a in "$@"; do
  case $a in
    --humo) humo=1 ;;
    --mostrar) mostrar=1 ;;
    *)
      echo "deps.sh: unknown option $a" >&2
      exit 2
      ;;
  esac
done

if [ ! -f /etc/os-release ]; then
  echo "deps.sh: no /etc/os-release: distribution not recognized" >&2
  exit 1
fi
# shellcheck disable=SC1091
. /etc/os-release
familia="${ID:-} ${ID_LIKE:-}"
# Paquetes que no están en todas las versiones de la distro: se intentan uno por uno.
opcionales=

case " $familia " in
  *" debian "* | *" ubuntu "*)
    orden="apt-get install -y --no-install-recommends"
    paquetes="build-essential clang cmake pkg-config git curl ca-certificates nasm xz-utils
      libasound2-dev libfontconfig-dev libfreetype-dev libwayland-dev libx11-xcb-dev libxcb1-dev
      libxkbcommon-dev libxkbcommon-x11-dev libssl-dev libzstd-dev libvulkan-dev libudev-dev
      libva-dev libdrm-dev libopus0"
    [ -z "$humo" ] || paquetes="$paquetes xvfb xauth mesa-vulkan-drivers libgl1-mesa-dri
      libwayland-client0 libvulkan1 fonts-dejavu-core desktop-file-utils python3"
    # FFmpeg 7.1 y SDL3 solo donde la distro los trae (Debian 13); si no, ffmpeg.sh y gilrs.
    opcionales="libavcodec61 libavutil59 libswscale8 libsdl3-0"
    ;;
  *" fedora "*)
    orden="dnf install -y --setopt=install_weak_deps=False"
    paquetes="gcc gcc-c++ clang cmake make pkgconf-pkg-config git curl nasm xz tar which
      alsa-lib-devel fontconfig-devel freetype-devel wayland-devel libxcb-devel libX11-devel
      libxkbcommon-devel libxkbcommon-x11-devel openssl-devel libzstd-devel vulkan-loader-devel
      vulkan-headers systemd-devel libva-devel libdrm-devel opus SDL3"
    [ -z "$humo" ] || paquetes="$paquetes xorg-x11-server-Xvfb mesa-vulkan-drivers
      mesa-dri-drivers vulkan-loader libwayland-client dejavu-sans-fonts desktop-file-utils
      python3"
    ;;
  *" arch "* | *" cachyos "*)
    orden="pacman -Syu --noconfirm --needed"
    paquetes="base-devel clang cmake pkgconf git curl nasm alsa-lib fontconfig freetype2 wayland
      libxcb libx11 libxkbcommon libxkbcommon-x11 openssl zstd vulkan-headers vulkan-icd-loader
      systemd-libs libva libdrm opus sdl3"
    [ -z "$humo" ] || paquetes="$paquetes xorg-server-xvfb vulkan-swrast mesa ttf-dejavu
      desktop-file-utils python"
    ;;
  *" suse "* | *" opensuse "*)
    orden="zypper --non-interactive install --no-recommends"
    paquetes="gcc gcc-c++ clang cmake make pkgconf-pkg-config git curl nasm xz tar gzip which
      alsa-devel fontconfig-devel freetype2-devel wayland-devel libxcb-devel libX11-devel
      libxkbcommon-devel libxkbcommon-x11-devel libopenssl-devel libzstd-devel vulkan-devel
      systemd-devel libva-devel libdrm-devel libopus0"
    [ -z "$humo" ] || paquetes="$paquetes xorg-x11-server-Xvfb libvulkan_lvp Mesa-dri
      libwayland-client0 libvulkan1 dejavu-fonts desktop-file-utils python3"
    opcionales="libSDL3-0"
    ;;
  *)
    echo "deps.sh: distribution not recognized ($familia)" >&2
    exit 1
    ;;
esac

# En una línea, sin los saltos de la lista.
# shellcheck disable=SC2086,SC2116
paquetes=$(echo $paquetes)
if [ -n "$mostrar" ]; then
  echo "$orden $paquetes"
  exit 0
fi

case " $familia " in
  *" debian "* | *" ubuntu "*)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    orden="$orden -qq"
    ;;
  *" fedora "*) orden="$orden -q" ;;
  *" suse "* | *" opensuse "*)
    # Container images (also the toolbox/distrobox ones) ship busybox-gawk, which conflicts with
    # the gawk the build tools pull in: swap it explicitly, and only when it is there.
    if rpm -q busybox-gawk >/dev/null 2>&1; then
      zypper --non-interactive install --force-resolution gawk
    fi
    ;;
esac
# shellcheck disable=SC2086
$orden $paquetes
for opcional in $opcionales; do
  # shellcheck disable=SC2086
  $orden "$opcional" >/dev/null 2>&1 || echo "deps.sh: $opcional is not available here"
done
