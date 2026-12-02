#!/bin/sh
# Compila Axolot para publicar una versión y arma sus archivos de Linux (desde la raíz del repo o
# desde el código desempaquetado de una versión):
#
#   packaging/linux/version.sh <salida>
#
# Deja en <salida> lo que hace artefactos.sh: instalar.sh, axolot-<versión>-fuente.tar.gz,
# axolot-<versión>-linux-<arq>.tar.gz (Axolot compilado, con su FFmpeg 7.1) y SHA256SUMS.txt.
#
# El compilado no lleva rutas de la máquina donde se hizo: las del código quedan como /axolot,
# las de cargo como /cargo y las de rustup como /rustup, también en el C y el ensamblador que
# compilan algunos crates (ring, aws-lc).
#
# Dónde compilarlo: el ejecutable pide la glibc de la distro donde se compila, o más nueva. En
# Debian 13 pide glibc 2.39 (corre en Debian 13, Ubuntu 24.04 y Linux Mint 22 en adelante,
# Fedora, Arch, CachyOS y openSUSE Tumbleweed); donde la glibc es más vieja, instalar.sh compila
# desde el código. Hace falta lo de deps.sh y Rust (rustup).
set -eu

salida=${1:?carpeta de salida}
aqui=$(cd "$(dirname "$0")" && pwd)
raiz=$(cd "$aqui/../.." && pwd)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
objetivo=${CARGO_TARGET_DIR:-$raiz/target}

RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$rustup_home=/rustup --remap-path-prefix=$raiz=/axolot"
mapas="-ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$objetivo=/target -ffile-prefix-map=$raiz=/axolot"
CFLAGS="${CFLAGS:-} $mapas"
CXXFLAGS="${CXXFLAGS:-} $mapas"
export RUSTFLAGS CFLAGS CXXFLAGS

cd "$raiz"
cargo build --release --locked -p chiaki-app --bin axolot

# El FFmpeg 7.1 mínimo va siempre con el compilado: así no depende del de la distro.
rm -rf "$objetivo/ffmpeg-version"
sh "$aqui/ffmpeg.sh" "$objetivo/ffmpeg-src" /usr "$objetivo/ffmpeg-version" >/dev/null
# Solo las bibliotecas con versión (los enlaces .so sin versión son para compilar).
rm -f "$objetivo/ffmpeg-version/usr/lib/axolot"/*.so

sh "$aqui/artefactos.sh" "$salida" --binario "$objetivo/release/axolot" \
  --ffmpeg "$objetivo/ffmpeg-version/usr/lib/axolot"

# Que no quede ninguna ruta de esta máquina dentro del ejecutable.
if command -v strings >/dev/null 2>&1; then
  n=$(strings "$objetivo/release/axolot" | grep -c -F -e "$HOME/" -e "$raiz/" || true)
  if [ "$n" -gt 0 ]; then
    echo "version.sh: warning: $n paths of this machine are still inside the executable" >&2
  fi
fi
