#!/bin/sh
# Arma lo que una versión publica para Linux, en la forma que espera instalar.sh cuando se corre
# desde un enlace (`curl -fsSL <URL>/instalar.sh | sh`):
#
#   packaging/linux/artefactos.sh <salida> [--binario RUTA [--ffmpeg CARPETA]]
#
# Deja en <salida>:
#   instalar.sh                              el instalador (el mismo de esta carpeta)
#   axolot-<versión>-fuente.tar.gz           el código, para compilarlo donde se instala
#   axolot-<versión>-linux-<arq>.tar.gz      con --binario: Axolot ya compilado, con su FFmpeg,
#                                            la entrada del menú, el ícono y su instalar.sh
#   SHA256SUMS.txt                           las huellas de todo lo anterior
#
# El código sale del commit actual (`git archive HEAD`: los mismos bytes en cualquier máquina,
# con finales de línea LF aunque se arme en Windows). Con cambios sin confirmar sale del árbol
# de trabajo (para las pruebas), y sin git (una copia suelta), de la carpeta entera menos
# target/. Si en <salida> ya
# hay artefactos de la misma versión hechos en otra máquina (el compilado, que se hace en
# Linux), se conservan y entran en SHA256SUMS.txt.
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

# ---- El código ---------------------------------------------------------------------------------
nombre=axolot-$version
mkdir "$tmp/$nombre"
if git -C "$raiz" rev-parse --is-inside-work-tree >/dev/null 2>&1 &&
  [ -z "$(git -C "$raiz" status --porcelain 2>/dev/null)" ]; then
  # Sin cambios pendientes: exactamente el commit. gzip -n no guarda la hora, así que el
  # archivo (y su SHA-256) es el mismo cada vez.
  rmdir "$tmp/$nombre"
  git -C "$raiz" archive --format=tar --prefix="$nombre/" HEAD | gzip -9n >"$salida/$nombre-fuente.tar.gz"
  echo "artefactos.sh: source from commit $(git -C "$raiz" rev-parse --short HEAD)"
  hecho=1
elif git -C "$raiz" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  # Como `git archive`, pero con el árbol de trabajo: los archivos salen con el final de línea
  # que tienen en el disco (.gitattributes deja los de Linux en LF también en Windows).
  (cd "$raiz" && git ls-files -z | tar --null -T - -cf -) | tar -xf - -C "$tmp/$nombre"
else
  (cd "$raiz" && tar --exclude=./target --exclude=./.git -cf - .) | tar -xf - -C "$tmp/$nombre"
fi
if [ -z "${hecho:-}" ]; then
  [ -f "$tmp/$nombre/packaging/linux/instalar.sh" ] || { echo "artefactos.sh: the source has no instalar.sh" >&2; exit 1; }
  (cd "$tmp" && tar -cf - "$nombre" | gzip -9n >"$salida/$nombre-fuente.tar.gz")
  rm -rf "${tmp:?}/$nombre"
fi

# ---- El compilado ------------------------------------------------------------------------------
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
    # Con sus enlaces de versión (libavcodec.so.61 → libavcodec.so.61.19.101).
    (cd "$ffmpeg" && tar -cf - ./*.so.*) | tar -xf - -C "$d/lib"
    # La licencia de FFmpeg (la deja ffmpeg.sh junto a las bibliotecas).
    [ ! -f "$ffmpeg/ffmpeg-license" ] || cp "$ffmpeg/ffmpeg-license" "$d/licenses/ffmpeg-license"
  fi
  printf '%s\n' "$version" >"$d/VERSION"
  cp "$aqui/instalar.sh" "$aqui/60-axolot.conf" "$aqui/70-axolot.rules" "$aqui/$ID_APP.desktop" "$aqui/$ID_APP.metainfo.xml" "$d/"
  cp "$raiz/crates/chiaki-ui/assets/logo.png" "$d/$ID_APP.png"
  cp "$raiz/LICENSE" "$d/"
  cp "$raiz/crates/chiaki-ui/assets/fonts/Inter-OFL.txt" "$d/licenses/inter-license"
  cp "$raiz/crates/chiaki-ui/assets/fonts/Rubik-OFL.txt" "$d/licenses/rubik-license"
  # Sin el usuario ni el grupo de quien lo arma.
  (cd "$tmp" && tar --owner=0 --group=0 --numeric-owner -cf - "$nombre" | gzip -9n >"$salida/$nombre.tar.gz")
fi

cp "$aqui/instalar.sh" "$salida/instalar.sh"
# Las huellas de todo lo de esta versión (y nada de otras).
(
  cd "$salida"
  for f in instalar.sh "axolot-$version-"*.tar.gz; do
    [ -f "$f" ] && sha256sum "$f"
  done | sed 's/ \*/  /' >SHA256SUMS.txt
)
ls -l "$salida"
cat "$salida/SHA256SUMS.txt"
