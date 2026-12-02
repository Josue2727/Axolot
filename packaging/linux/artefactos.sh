#!/bin/sh
# Puts together what a release publishes for Linux, in the form instalar.sh expects when it
# runs from a link (`curl -fsSL <URL>/instalar.sh | sh`):
#
#   packaging/linux/artefactos.sh <output> [--binario PATH [--ffmpeg DIR]]
#
# Leaves in <output>:
#   instalar.sh                              the installer (the same one in this folder)
#   axolot-<version>-fuente.tar.gz           the source, to build it where it is installed
#   axolot-<version>-linux-<arch>.tar.gz     with --binario: Axolot already built, with its FFmpeg,
#                                            the menu entry, the icon and its instalar.sh
#   SHA256SUMS.txt                           the checksums of everything above
#
# The source comes from the current commit (`git archive HEAD`: the same bytes on any machine,
# with LF line endings even when built on Windows). With uncommitted changes it comes from the
# working tree (for tests), and without git (a loose copy) from the whole folder minus target/.
# If <output> already has artifacts of the same version made on another machine (the build,
# which is made on Linux), they are kept and go into SHA256SUMS.txt.
set -eu

salida=${1:?carpeta de salida}
shift
binario='' ffmpeg=''
while [ $# -gt 0 ]; do
  case $1 in
    --binario | --ffmpeg)
      [ $# -ge 2 ] || { echo "artefactos.sh: $1 needs a value" >&2; exit 2; }
      if [ "$1" = --binario ]; then binario=$2; else ffmpeg=$2; fi
      shift
      ;;
    *)
      echo "artefactos.sh: unknown option $1" >&2
      exit 2
      ;;
  esac
  shift
done

ID_APP=io.github.Josue2727.Axolot
aqui=$(cd "$(dirname "$0")" && pwd)
raiz=$(cd "$aqui/../.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"[[:space:]]*$/\1/p' "$raiz/Cargo.toml" | tr -d '\r' | head -n 1)
[ -n "$version" ] || { echo "artefactos.sh: no version in Cargo.toml" >&2; exit 1; }
mkdir -p "$salida"
salida=$(cd "$salida" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# ---- Source ------------------------------------------------------------------------------------
nombre=axolot-$version
mkdir "$tmp/$nombre"
if git -C "$raiz" rev-parse --is-inside-work-tree >/dev/null 2>&1 &&
  [ -z "$(git -C "$raiz" status --porcelain 2>/dev/null)" ]; then
  # No pending changes: exactly the commit. gzip -n does not store the time, so the
  # file (and its SHA-256) is the same every time.
  rmdir "$tmp/$nombre"
  git -C "$raiz" archive --format=tar --prefix="$nombre/" HEAD | gzip -9n >"$salida/$nombre-fuente.tar.gz"
  echo "artefactos.sh: source from commit $(git -C "$raiz" rev-parse --short HEAD)"
  hecho=1
elif git -C "$raiz" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  # Like `git archive`, but from the working tree: files keep the line endings they have
  # on disk (.gitattributes keeps the Linux ones LF on Windows too).
  (cd "$raiz" && git ls-files -z | tar --null -T - -cf -) | tar -xf - -C "$tmp/$nombre"
else
  (cd "$raiz" && tar --exclude=./target --exclude=./.git -cf - .) | tar -xf - -C "$tmp/$nombre"
fi
if [ -z "${hecho:-}" ]; then
  [ -f "$tmp/$nombre/packaging/linux/instalar.sh" ] || { echo "artefactos.sh: the source has no instalar.sh" >&2; exit 1; }
  (cd "$tmp" && tar -cf - "$nombre" | gzip -9n >"$salida/$nombre-fuente.tar.gz")
  rm -rf "${tmp:?}/$nombre"
fi

# ---- The build ---------------------------------------------------------------------------------
if [ -n "$binario" ]; then
  [ -x "$binario" ] || { echo "artefactos.sh: $binario is not an executable" >&2; exit 1; }
  arq=$(uname -m)
  nombre=axolot-$version-linux-$arq
  d=$tmp/$nombre
  mkdir -p "$d/licenses"
  cp "$binario" "$d/axolot"
  chmod 755 "$d/axolot"
  if [ -n "$ffmpeg" ]; then
    mkdir "$d/lib"
    # With their version links (libavcodec.so.61 → libavcodec.so.61.19.101).
    (cd "$ffmpeg" && tar -cf - ./*.so.*) | tar -xf - -C "$d/lib"
    # FFmpeg's license (ffmpeg.sh leaves it next to the libraries).
    [ ! -f "$ffmpeg/ffmpeg-license" ] || cp "$ffmpeg/ffmpeg-license" "$d/licenses/ffmpeg-license"
  fi
  printf '%s\n' "$version" >"$d/VERSION"
  cp "$aqui/instalar.sh" "$aqui/60-axolot.conf" "$aqui/70-axolot.rules" "$aqui/$ID_APP.desktop" "$aqui/$ID_APP.metainfo.xml" "$d/"
  cp "$raiz/crates/chiaki-ui/assets/logo.png" "$d/$ID_APP.png"
  cp "$raiz/LICENSE" "$d/"
  cp "$raiz/crates/chiaki-ui/assets/fonts/Inter-OFL.txt" "$d/licenses/inter-license"
  cp "$raiz/crates/chiaki-ui/assets/fonts/Rubik-OFL.txt" "$d/licenses/rubik-license"
  # Without the user or group of whoever builds it.
  (cd "$tmp" && tar --owner=0 --group=0 --numeric-owner -cf - "$nombre" | gzip -9n >"$salida/$nombre.tar.gz")
fi

cp "$aqui/instalar.sh" "$salida/instalar.sh"
# The checksums of everything in this version (and nothing from others).
(
  cd "$salida"
  for f in instalar.sh "axolot-$version-"*.tar.gz; do
    [ -f "$f" ] && sha256sum "$f"
  done | sed 's/ \*/  /' >SHA256SUMS.txt
)
ls -l "$salida"
cat "$salida/SHA256SUMS.txt"
