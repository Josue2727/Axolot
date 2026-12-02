#!/bin/sh
# Prueba la instalación desde un enlace (`curl <URL>/instalar.sh | sh`) sin salir de la máquina:
# arma lo que publica una versión con el ejecutable que se le da (artefactos.sh), lo sirve en
# 127.0.0.1 y lo instala por la tubería con un HOME temporal. Comprueba que instala, que al
# repetirlo actualiza, que un archivo que no coincide con su SHA-256 no se instala, y que
# desinstala. No compila nada.
#
#   packaging/linux/probar-enlace.sh target/debug/axolot
#
# Lo usa el CI de Linux. Hace falta python3 (el servidor de prueba) y curl.
set -eu

bin=${1:?ruta del ejecutable de axolot}
aqui=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
servidor=
limpiar() {
  if [ -n "$servidor" ]; then kill "$servidor" 2>/dev/null || true; fi
  rm -rf "$tmp"
}
trap limpiar EXIT
pasos=0
fallas=0
puerto=${AXOLOT_PRUEBA_PUERTO:-8769}
url=http://127.0.0.1:$puerto

que() { # descripción, comando
  d=$1
  shift
  pasos=$((pasos + 1))
  if "$@"; then
    echo "   ok    $d"
  else
    echo "   FAIL  $d"
    fallas=$((fallas + 1))
  fi
}
no() { ! "$@"; }
dice() { grep -qF -- "$1" "$tmp/salida.txt"; }
es() { [ "$codigo" -eq "$1" ]; }
# Sin cmp: la imagen de Fedora no siempre trae diffutils.
igual() { [ "$(cksum <"$1")" = "$(cksum <"$2")" ]; }
# instalar.sh por la tubería, con el HOME de prueba y sin terminal.
por_enlace() {
  codigo=0
  curl -fsS "$url/instalar.sh" |
    HOME=$tmp/casa XDG_DATA_HOME='' XDG_CACHE_HOME='' SUDO_USER='' AXOLOT_PRUEBA_HTTP=1 AXOLOT_URL=$url \
      sh -s -- "$@" >"$tmp/salida.txt" 2>&1 || codigo=$?
  sed 's/^/        | /' "$tmp/salida.txt"
}

# Un FFmpeg de mentira (no se abre nada).
mkdir -p "$tmp/ffmpeg" "$tmp/casa" "$tmp/sitio"
printf a >"$tmp/ffmpeg/libavcodec.so.61.19.101"
ln -s libavcodec.so.61.19.101 "$tmp/ffmpeg/libavcodec.so.61"
sh "$aqui/artefactos.sh" "$tmp/sitio" --binario "$bin" --ffmpeg "$tmp/ffmpeg" >/dev/null
python3 -m http.server "$puerto" --bind 127.0.0.1 --directory "$tmp/sitio" >"$tmp/servidor.log" 2>&1 &
servidor=$!
i=0
until curl -fsS -o /dev/null "$url/SHA256SUMS.txt" 2>/dev/null; do
  i=$((i + 1))
  [ "$i" -lt 50 ] || { echo "probar-enlace: the test server did not start"; cat "$tmp/servidor.log"; exit 1; }
  sleep 0.2
done
b=$tmp/casa/.local/bin/axolot
trabajo=$tmp/casa/.cache/axolot-instalar

printf '\n== dry run\n'
por_enlace --simular
que 'exit code 0' es 0
que 'nothing was downloaded' no test -e "$trabajo"

printf '\n== without HTTPS it refuses\n'
codigo=0
curl -fsS "$url/instalar.sh" | HOME=$tmp/casa AXOLOT_URL=$url sh >"$tmp/salida.txt" 2>&1 || codigo=$?
que 'exit code 1' es 1
que 'says only https' dice 'only https://'

printf '\n== install through the pipe\n'
por_enlace
que 'exit code 0' es 0
que 'axolot installed, the same file' igual "$bin" "$b"
que 'bundled FFmpeg' test -e "$tmp/casa/.local/lib/axolot/libavcodec.so.61"
que 'says installed' dice 'installed in'
que 'the download is kept for the next time' test -d "$trabajo/descargas"

printf '\n== again: it updates\n'
por_enlace
que 'exit code 0' es 0
que 'says updated' dice 'updated in'
que 'did not download it again' no dice 'downloading axolot-'

printf '\n== a file that does not match its SHA-256 is not installed\n'
for f in "$tmp/sitio"/axolot-*-linux-*.tar.gz; do printf 'x' >>"$f"; done
rm -rf "$trabajo"
por_enlace --prefijo "$tmp/otro"
que 'exit code 1' es 1
que 'says it does not match' dice 'does not match its SHA-256'
que 'nothing installed' no test -e "$tmp/otro/bin/axolot"
que 'the bad download was deleted' sh -c "! ls '$trabajo'/descargas/axolot-*-linux-*.tar.gz >/dev/null 2>&1"

printf '\n== the stable release has nothing for Linux: the newest test release that does\n'
# Como en GitHub: «latest» es una estable solo de Windows; la lista de versiones trae primero
# (los tags valen con «v» o sin ella: la carpeta sale de la dirección que da la lista)
# una de prueba sin Linux, después la que sí, y una de otro sitio que no se debe usar.
rm -rf "$trabajo"
mkdir -p "$tmp/sitio/latest" "$tmp/sitio/v9.9.0" "$tmp/sitio/9.8.0"
printf '%s  axolot-win64-portable-1.0.0.zip\n' "$(printf a | sha256sum | cut -d ' ' -f 1)" >"$tmp/sitio/latest/SHA256SUMS.txt"
cp "$tmp/sitio/latest/SHA256SUMS.txt" "$tmp/sitio/v9.9.0/SHA256SUMS.txt"
rm -f "$tmp/sitio"/axolot-*.tar.gz "$tmp/sitio/SHA256SUMS.txt"
sh "$aqui/artefactos.sh" "$tmp/sitio/9.8.0" --binario "$bin" --ffmpeg "$tmp/ffmpeg" >/dev/null
cat >"$tmp/sitio/api.json" <<FIN
[{"tag_name":"v9.9.0","prerelease":true,"assets":[{"name":"SHA256SUMS.txt","browser_download_url":"$url/v9.9.0/SHA256SUMS.txt"}]},
 {"tag_name":"v9.8.5","prerelease":true,"assets":[{"name":"SHA256SUMS.txt",
   "browser_download_url": "http://example.invalid/v9.8.5/SHA256SUMS.txt"}]},
 {"tag_name":"9.8.0","prerelease":true,"assets":[{"name":"SHA256SUMS.txt","browser_download_url":"$url/9.8.0/SHA256SUMS.txt"}]}]
FIN
codigo=0
curl -fsS "$url/9.8.0/instalar.sh" |
  HOME=$tmp/casa XDG_DATA_HOME='' XDG_CACHE_HOME='' SUDO_USER='' AXOLOT_PRUEBA_HTTP=1 \
    AXOLOT_URL=$url/latest AXOLOT_PRUEBA_API=$url/api.json sh >"$tmp/salida.txt" 2>&1 || codigo=$?
sed 's/^/        | /' "$tmp/salida.txt"
que 'exit code 0' es 0
que 'says it looked at the test releases' dice 'looking at the newer test releases'
que 'used the newest one with Linux' dice "using $url/9.8.0"
que 'axolot installed, the same file' igual "$bin" "$b"
# Sin la lista (como con --desde o AXOLOT_URL): no busca en otro lado.
rm -rf "$trabajo"
por_enlace --desde "$url/latest"
que 'with --from it does not look elsewhere: exit code 1' es 1
url_antes=$url
url=$url/9.8.0

printf '\n== uninstall through the pipe\n'
por_enlace --desinstalar
que 'exit code 0' es 0
que 'axolot removed' no test -e "$b"

url=$url_antes

echo
if [ "$fallas" -gt 0 ]; then
  echo "probar-enlace: $fallas of $pasos checks FAILED"
  exit 1
fi
echo "probar-enlace: all $pasos checks passed"
