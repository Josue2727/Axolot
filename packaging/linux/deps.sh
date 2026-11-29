#!/bin/sh
# Instala lo que hace falta para compilar y probar Axolot en esta distro (como root o con sudo):
#
#   sudo packaging/linux/deps.sh            # compilar y correr las pruebas
#   sudo packaging/linux/deps.sh --humo     # además, lo de humo.sh y probar-instalar.sh
#
# Lo usan el CI (.github/workflows/linux.yml) y las pruebas en máquinas virtuales, así que lo que
# pasa en CI se puede repetir en local. Distros: Debian, Ubuntu, Fedora y Arch (CachyOS).
# Rust no se instala aquí: usa rustup (https://rustup.rs) con el canal de rust-toolchain.toml.
set -eu

humo=
[ "${1:-}" = "--humo" ] && humo=1

. /etc/os-release
familia="${ID:-} ${ID_LIKE:-}"

case " $familia " in
  *" debian "* | *" ubuntu "*)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    paquetes="build-essential clang cmake pkg-config git curl ca-certificates nasm xz-utils
      libasound2-dev libfontconfig-dev libfreetype-dev libwayland-dev libx11-xcb-dev libxcb1-dev
      libxkbcommon-dev libxkbcommon-x11-dev libssl-dev libzstd-dev libvulkan-dev libudev-dev
      libva-dev libdrm-dev libopus0"
    [ -n "$humo" ] && paquetes="$paquetes xvfb xauth mesa-vulkan-drivers libgl1-mesa-dri
      libwayland-client0 libvulkan1 fonts-dejavu-core desktop-file-utils"
    # shellcheck disable=SC2086
    apt-get install -y -qq --no-install-recommends $paquetes
    # FFmpeg 7.1 y SDL3 solo donde la distro los trae (Debian 13); si no, ffmpeg.sh y gilrs.
    for opcional in libavcodec61 libavutil59 libswscale8 libsdl3-0; do
      apt-get install -y -qq --no-install-recommends "$opcional" 2>/dev/null ||
        echo "deps.sh: $opcional is not available here"
    done
    ;;
  *" fedora "*)
    paquetes="gcc gcc-c++ clang cmake make pkgconf-pkg-config git curl nasm xz tar which
      alsa-lib-devel fontconfig-devel freetype-devel wayland-devel libxcb-devel
      libxkbcommon-devel libxkbcommon-x11-devel openssl-devel libzstd-devel vulkan-loader-devel
      vulkan-headers systemd-devel libva-devel libdrm-devel opus SDL3"
    [ -n "$humo" ] && paquetes="$paquetes xorg-x11-server-Xvfb mesa-vulkan-drivers
      mesa-dri-drivers vulkan-loader libwayland-client dejavu-sans-fonts desktop-file-utils"
    # shellcheck disable=SC2086
    dnf install -y -q --setopt=install_weak_deps=False $paquetes
    ;;
  *" arch "* | *" cachyos "*)
    paquetes="base-devel clang cmake pkgconf git curl nasm alsa-lib fontconfig freetype2 wayland
      libxcb libxkbcommon libxkbcommon-x11 openssl zstd vulkan-headers vulkan-icd-loader
      systemd-libs libva libdrm opus sdl3"
    [ -n "$humo" ] && paquetes="$paquetes xorg-server-xvfb vulkan-swrast mesa ttf-dejavu
      desktop-file-utils"
    # shellcheck disable=SC2086
    pacman -Syu --noconfirm --needed $paquetes
    ;;
  *)
    echo "deps.sh: distro no reconocida ($familia)" >&2
    exit 1
    ;;
esac
