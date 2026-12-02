#!/bin/sh
# Builds Axolot to publish a release and puts together its Linux files (from the repo root or
# from the unpacked source of a release):
#
#   packaging/linux/version.sh <output>
#
# Leaves in <output> what artefactos.sh makes: instalar.sh, axolot-<version>-fuente.tar.gz,
# axolot-<version>-linux-<arch>.tar.gz (Axolot built, with its FFmpeg 7.1) and SHA256SUMS.txt.
#
# The build carries no paths of the machine it was made on: source paths become /axolot,
# cargo's become /cargo and rustup's become /rustup, also in the C and assembly that some
# crates compile (ring, aws-lc).
#
# Where to build it: the binary needs the glibc of the distro it is built on, or newer. On
# Debian 13 it needs glibc 2.39 (runs on Debian 13, Ubuntu 24.04 and Linux Mint 22 onward,
# Fedora, Arch, CachyOS and openSUSE Tumbleweed); where glibc is older, instalar.sh builds
# from source. It needs what deps.sh installs, plus Rust (rustup).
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

# The minimal FFmpeg 7.1 always ships with the build, so it does not depend on the distro's.
rm -rf "$objetivo/ffmpeg-version"
sh "$aqui/ffmpeg.sh" "$objetivo/ffmpeg-src" /usr "$objetivo/ffmpeg-version" >/dev/null
# Only the versioned libraries (the unversioned .so links are for building).
rm -f "$objetivo/ffmpeg-version/usr/lib/axolot"/*.so

sh "$aqui/artefactos.sh" "$salida" --binario "$objetivo/release/axolot" \
  --ffmpeg "$objetivo/ffmpeg-version/usr/lib/axolot"

# Make sure no path of this machine is left inside the binary.
if command -v strings >/dev/null 2>&1; then
  n=$(strings "$objetivo/release/axolot" | grep -c -F -e "$HOME/" -e "$raiz/" || true)
  if [ "$n" -gt 0 ]; then
    echo "version.sh: warning: $n paths of this machine are still inside the executable" >&2
  fi
fi
