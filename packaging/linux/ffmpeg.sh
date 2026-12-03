#!/bin/sh
# Construye el FFmpeg 7.1 mínimo que carga Axolot en Linux (libavutil.so.59, libavcodec.so.61 y
# libswscale.so.8) y lo instala en <prefijo>/lib/axolot.
#
#   packaging/linux/ffmpeg.sh <carpeta de trabajo> <prefijo> [DESTDIR]
#
# Hace falta porque el cargador está atado a esos majors y muchas distros ya traen FFmpeg 8
# (Arch, Fedora, el runtime de Flatpak) o uno más viejo (Ubuntu 24.04). Debian 13 trae 7.1 y no
# lo necesita. Solo decodifica: H.264 y HEVC del stream (más MJPEG para capturadoras), por
# software, VA-API, NVDEC y Vulkan Video.
#
# Dependencias para construir: compilador de C, make, nasm, pkg-config, curl, tar, xz y las
# cabeceras de libva, libdrm y Vulkan. NVDEC necesita además las cabeceras nv-codec-headers
# (MIT), que este script baja; en tiempo de ejecución usa libnvcuvid del driver de NVIDIA.
set -eu

FFMPEG_VER=7.1.5
FFMPEG_SHA256=de668509caf9e35e3cd162473441fdb29538c6d96ed080292b3cf9e6fc5d558f
NVHDR_VER=12.1.14.0
NVHDR_SHA256=62b30ab37e4e9be0d0c5b37b8fee4b094e38e570984d56e1135a6b6c2c164c9f
# Khronos Vulkan headers (Apache-2.0 or MIT), only for building where the system ones are old.
VKHDR_VER=1.4.341.0
VKHDR_SHA256=d73bc5036b6556b741f6985ff600ca720308c5f2850e4a43ceb498bd3de069e7

trabajo=${1:?carpeta de trabajo}
prefijo=${2:?prefijo, por ejemplo /usr}
destdir=${3:-}
mkdir -p "$trabajo"
trabajo=$(cd "$trabajo" && pwd)
# A relative DESTDIR is relative to where the script was called from, not to the FFmpeg source
# folder this script changes into before `make install`.
if [ -n "$destdir" ]; then
  mkdir -p "$destdir"
  destdir=$(cd "$destdir" && pwd)
fi

bajar() { # url archivo sha256
  if [ ! -f "$2" ]; then curl -fL --retry 3 -o "$2.parte" "$1" && mv "$2.parte" "$2"; fi
  echo "$3  $2" | sha256sum -c - >/dev/null || { echo "ffmpeg.sh: suma sha256 distinta en $2" >&2; exit 1; }
}

cd "$trabajo"
bajar "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VER.tar.xz" "ffmpeg-$FFMPEG_VER.tar.xz" "$FFMPEG_SHA256"
bajar "https://github.com/FFmpeg/nv-codec-headers/releases/download/n$NVHDR_VER/nv-codec-headers-$NVHDR_VER.tar.gz" \
  "nv-codec-headers-$NVHDR_VER.tar.gz" "$NVHDR_SHA256"
rm -rf "ffmpeg-$FFMPEG_VER" "nv-codec-headers-$NVHDR_VER" nvhdr
tar -xf "ffmpeg-$FFMPEG_VER.tar.xz"
tar -xf "nv-codec-headers-$NVHDR_VER.tar.gz"
# Las cabeceras de NVIDIA solo hacen falta para compilar: van a una carpeta de trabajo.
make -C "nv-codec-headers-$NVHDR_VER" PREFIX="$trabajo/nvhdr" install >/dev/null
# Vulkan Video needs Vulkan headers 1.3.277 or newer (Ubuntu 24.04 has 1.3.275, Ubuntu 22.04
# 1.3.204): where the system ones are older, the build uses the Khronos ones. Nothing is linked
# against them: FFmpeg opens libvulkan itself at run time.
vulkan_cflags=
if ! pkg-config --atleast-version=1.3.277 vulkan 2>/dev/null; then
  bajar "https://github.com/KhronosGroup/Vulkan-Headers/archive/refs/tags/vulkan-sdk-$VKHDR_VER.tar.gz" \
    "vulkan-headers-$VKHDR_VER.tar.gz" "$VKHDR_SHA256"
  rm -rf "Vulkan-Headers-vulkan-sdk-$VKHDR_VER"
  tar -xf "vulkan-headers-$VKHDR_VER.tar.gz"
  vulkan_cflags="-I$trabajo/Vulkan-Headers-vulkan-sdk-$VKHDR_VER/include"
  echo "ffmpeg.sh: system Vulkan headers older than 1.3.277: using Vulkan-Headers $VKHDR_VER" >&2
fi

cd "ffmpeg-$FFMPEG_VER"
PKG_CONFIG_PATH="$trabajo/nvhdr/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}" \
./configure \
  --prefix="$prefijo" --libdir="$prefijo/lib/axolot" --shlibdir="$prefijo/lib/axolot" \
  --enable-shared --disable-static --disable-programs --disable-doc --disable-debug \
  --disable-everything --disable-autodetect \
  --disable-avformat --disable-avdevice --disable-avfilter --disable-swresample --disable-postproc \
  --enable-decoder=h264,hevc,mjpeg --enable-parser=h264,hevc,mjpeg \
  --extra-cflags="$vulkan_cflags" \
  --enable-vaapi --enable-libdrm --enable-vulkan --enable-ffnvcodec --enable-nvdec \
  --enable-hwaccel="h264_vaapi,hevc_vaapi,mjpeg_vaapi,h264_nvdec,hevc_nvdec,h264_vulkan,hevc_vulkan"
make -j"$(nproc)"
make DESTDIR="$destdir" install
# Su licencia (LGPL 2.1 o posterior: se compila sin --enable-gpl) va con las bibliotecas.
cp COPYING.LGPLv2.1 "$destdir$prefijo/lib/axolot/ffmpeg-license"
# Solo las bibliotecas: ni cabeceras ni pkg-config.
rm -rf "$destdir$prefijo/include" "$destdir$prefijo/lib/axolot/pkgconfig" "$destdir$prefijo/share/ffmpeg"
ls -l "$destdir$prefijo/lib/axolot"
