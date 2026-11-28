#!/bin/sh
# Construye el Flatpak de Axolot desde la raíz del repo:
#
#   packaging/linux/flatpak.sh [--instalar] [--bundle axolot.flatpak]
#
# 1. Genera packaging/linux/cargo-sources.json a partir de Cargo.lock con
#    flatpak-cargo-generator (flatpak/flatpak-builder-tools, fijado por commit y sha256), para
#    que flatpak-builder compile sin red. El archivo no se guarda en git: sale de Cargo.lock.
# 2. Construye con flatpak-builder en build-flatpak/ y deja un repositorio en repo-flatpak/.
#
# Hace falta: flatpak, flatpak-builder, python3 con aiohttp y tomlkit, y el remoto flathub
# (de ahí salen el runtime y el SDK): `flatpak remote-add --user --if-not-exists flathub
# https://dl.flathub.org/repo/flathub.flatpakrepo`.
set -eu

GEN_COMMIT=41c20aa10819cdb2a4f3ca171758a96d1955c018
GEN_SHA256=0a2db6be87d75910facef28ab46d4d6460802e8419ab850d0caa6a364d26b380
ID=io.github.Josue2727.Axolot

instalar=
bundle=
while [ $# -gt 0 ]; do
  case "$1" in
    --instalar) instalar=1 ;;
    --bundle) bundle=${2:?falta el nombre del bundle}; shift ;;
    *) echo "flatpak.sh: opción desconocida: $1" >&2; exit 2 ;;
  esac
  shift
done

raiz=$(cd "$(dirname "$0")/../.." && pwd)
cd "$raiz"
cache=${XDG_CACHE_HOME:-$HOME/.cache}/axolot-flatpak
mkdir -p "$cache"
gen="$cache/flatpak-cargo-generator-$GEN_COMMIT.py"
if [ ! -f "$gen" ]; then
  curl -fL --retry 3 -o "$gen.parte" \
    "https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/$GEN_COMMIT/cargo/flatpak-cargo-generator.py"
  mv "$gen.parte" "$gen"
fi
echo "$GEN_SHA256  $gen" | sha256sum -c - >/dev/null || {
  echo "flatpak.sh: suma sha256 distinta en $gen" >&2
  exit 1
}
python3 "$gen" Cargo.lock -o packaging/linux/cargo-sources.json

flatpak-builder --user --force-clean --disable-rofiles-fuse \
  --install-deps-from=flathub --repo=repo-flatpak ${instalar:+--install} \
  build-flatpak "packaging/linux/$ID.yml"

if [ -n "$bundle" ]; then
  flatpak build-bundle repo-flatpak "$bundle" "$ID" \
    --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
  ls -l "$bundle"
fi
