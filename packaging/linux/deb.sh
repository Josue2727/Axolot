#!/bin/sh
# Construye el paquete .deb de Axolot (Debian y Ubuntu) desde la raíz del repo:
#
#   packaging/linux/deb.sh [--ffmpeg]
#
# Usa cargo-deb (`cargo install cargo-deb --locked`); la configuración está en
# crates/chiaki-app/Cargo.toml ([package.metadata.deb]). El resultado queda en target/debian/.
#
# --ffmpeg: mete en el paquete un FFmpeg 7.1 mínimo en /usr/lib/axolot (packaging/linux/ffmpeg.sh).
# Hace falta donde la distro no trae FFmpeg 7.1 (Ubuntu 24.04 trae 6.1; las que ya van por
# FFmpeg 8). Sin la opción, el paquete depende de libavcodec61, libavutil59 y libswscale8
# (Debian 13).
set -eu

raiz=$(cd "$(dirname "$0")/../.." && pwd)
cd "$raiz"
variante=
if [ "${1:-}" = "--ffmpeg" ]; then
  rm -rf target/ffmpeg-deb
  sh packaging/linux/ffmpeg.sh "$raiz/target/ffmpeg-src" /usr "$raiz/target/ffmpeg-deb"
  # Solo las bibliotecas con versión (los enlaces .so sin versión son para compilar).
  rm -f target/ffmpeg-deb/usr/lib/axolot/*.so
  variante="--variant=ffmpeg"
fi
cargo build --release --locked -p chiaki-app --bin axolot
# shellcheck disable=SC2086
cargo deb -p chiaki-app --no-build $variante
ls -l target/debian/*.deb
