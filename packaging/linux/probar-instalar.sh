#!/bin/sh
# Prueba instalar.sh de punta a punta con un HOME y un prefijo temporales: instalar para el
# usuario, actualizar (lo que ya no viene se borra, los ajustes se quedan), desinstalar con y sin
# datos, opciones malas y, solo como root, para todos. No compila: instala el ejecutable que se
# le da, con un FFmpeg de mentira (no se abre nada).
#
#   packaging/linux/probar-instalar.sh target/debug/axolot
#
# Lo usa el CI de Linux (.github/workflows/linux.yml). Con AXOLOT_PRUEBA_SYSCTL=1 (solo en un
# contenedor) también instala y quita /etc/sysctl.d/60-axolot.conf.
set -eu

bin=${1:?ruta del ejecutable de axolot}
aqui=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
pasos=0
fallas=0
ID_APP=io.github.Josue2727.Axolot

paso() { printf '\n== %s\n' "$1"; }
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
# instalar.sh con el HOME de prueba; deja la salida en salida.txt y el código en $codigo.
correr() {
  codigo=0
  HOME=$casa XDG_DATA_HOME='' SUDO_USER='' AXOLOT_PRUEBA_UFW_CONF=$ufw_conf PATH=$tmp/falso:$PATH \
    sh "$aqui/instalar.sh" "$@" >"$tmp/salida.txt" 2>&1 || codigo=$?
  sed 's/^/        | /' "$tmp/salida.txt"
}
# The firewall of the tests: a ufw.conf that says whether ufw is on, and a ufw that only writes
# down how it was called (it must never be called without an explicit yes).
mkdir -p "$tmp/falso"
printf 'ENABLED=no\n' >"$tmp/ufw-no.conf"
printf 'ENABLED=yes\n' >"$tmp/ufw-si.conf"
# `ufw status` prints ufw-reglas.txt (the rules that are "already there"); `ufw allow` says
# what the real one says: "Skipping adding existing rule" with ufw-ya-esta, else "Rule added".
cat >"$tmp/falso/ufw" <<FIN
#!/bin/sh
case \$1 in
  status) cat "$tmp/ufw-reglas.txt" 2>/dev/null ;;
  allow)
    echo "\$*" >>"$tmp/ufw-llamadas.txt"
    if [ -e "$tmp/ufw-ya-esta" ]; then echo "Skipping adding existing rule"; else echo "Rule added"; fi
    ;;
  *) echo "\$*" >>"$tmp/ufw-llamadas.txt" ;;
esac
FIN
chmod +x "$tmp/falso/ufw"
ufw_conf=$tmp/ufw-no.conf
es() { [ "$codigo" -eq "$1" ]; }
# Sin cmp ni find: la imagen de Fedora no siempre trae diffutils ni findutils.
igual() { [ "$(cksum <"$1")" = "$(cksum <"$2")" ]; }
vacia() { ! hay_archivos "$1"; } # ¿no queda ningún archivo dentro (en ninguna subcarpeta)?
hay_archivos() {
  for f in "$1"/* "$1"/.[!.]*; do
    { [ -e "$f" ] || [ -L "$f" ]; } || continue
    if [ -d "$f" ] && [ ! -L "$f" ]; then
      hay_archivos "$f" && return 0
    else
      return 0
    fi
  done
  return 1
}

# Dos FFmpeg de mentira: el segundo ya no trae libextra.
ffa=$tmp/ffmpeg-a
ffb=$tmp/ffmpeg-b
mkdir -p "$ffa" "$ffb"
printf a >"$ffa/libavcodec.so.61.19.101"
printf extra >"$ffa/libextra.so.1"
printf b >"$ffb/libavcodec.so.61.19.101"
for d in "$ffa" "$ffb"; do ln -s libavcodec.so.61.19.101 "$d/libavcodec.so.61"; done

usuario() { # carpeta personal
  casa=$1
  b=$casa/.local/bin/axolot
  lib=$casa/.local/lib/axolot
  entrada=$casa/.local/share/applications/$ID_APP.desktop
  icono=$casa/.local/share/icons/hicolor/512x512/apps/$ID_APP.png
  metainfo=$casa/.local/share/metainfo/$ID_APP.metainfo.xml
  datos=$casa/.local/share/axolot
}
usuario "$tmp/casa"

paso 'install for the user'
correr --binario "$bin" --ffmpeg "$ffa"
que 'exit code 0' es 0
que 'axolot in ~/.local/bin, the same file' igual "$bin" "$b"
que 'it is executable' test -x "$b"
que 'the menu entry runs that one' grep -qxF "Exec=$b" "$entrada"
que 'the rest of the menu entry is kept' grep -qxF "Icon=$ID_APP" "$entrada"
que 'icon' test -f "$icono"
que 'metainfo' test -f "$metainfo"
que 'list of what was installed' grep -qxF "$b" "$lib/instalado.txt"
que 'bundled FFmpeg' test -f "$lib/libavcodec.so.61.19.101"
que 'its soname link' test -e "$lib/libavcodec.so.61"
que 'says ~/.local/bin is not in PATH' dice 'is not in your PATH'
if command -v desktop-file-validate >/dev/null 2>&1; then
  que 'the menu entry is valid' desktop-file-validate "$entrada"
fi

paso 'update: what left goes, the settings stay'
mkdir -p "$datos"
printf '[settings]\n' >"$datos/settings.ini"
correr --binario "$bin" --ffmpeg "$ffb"
que 'exit code 0' es 0
que 'says updated' dice 'updated'
que 'a library that left is gone' no test -e "$lib/libextra.so.1"
que 'the new library' grep -q b "$lib/libavcodec.so.61.19.101"
que 'settings kept' test -f "$datos/settings.ini"
que 'still one Exec line' test "$(grep -c '^Exec=' "$entrada")" -eq 1

paso 'uninstall keeps the settings'
correr --desinstalar
que 'exit code 0' es 0
que 'axolot removed' no test -e "$b"
que 'menu entry removed' no test -e "$entrada"
que 'icon removed' no test -e "$icono"
que 'metainfo removed' no test -e "$metainfo"
que 'lib/axolot removed' no test -e "$lib"
que 'settings kept' test -f "$datos/settings.ini"
que 'says where the settings are' dice "$datos"
correr --desinstalar
que 'a second uninstall fails: nothing installed' es 1

paso 'uninstall --borrar-datos'
correr --binario "$bin"
que 'reinstall: exit code 0' es 0
que 'without --ffmpeg nothing is bundled' no test -e "$lib/libavcodec.so.61"
correr --desinstalar --borrar-datos
que 'exit code 0' es 0
que 'settings deleted' no test -e "$datos"
que 'nothing left in ~/.local' vacia "$casa/.local"

paso 'a home folder with spaces'
usuario "$tmp/casa con espacio"
correr --binario "$bin"
que 'exit code 0' es 0
que 'the menu entry quotes the path' grep -qxF "Exec=\"$b\"" "$entrada"
correr --desinstalar
que 'uninstall: exit code 0' es 0
usuario "$tmp/casa"

paso 'an active firewall: a note, never a change'
ufw_conf=$tmp/ufw-si.conf
correr --binario "$bin"
que 'exit code 0' es 0
que 'says ufw is active' dice 'ufw is active'
que 'gives the rule to add' dice 'to any port 9303:9319'
que 'did not call ufw' no test -e "$tmp/ufw-llamadas.txt"
que 'no rule recorded' no grep -q '^# firewall:' "$lib/instalado.txt"
ufw_conf=$tmp/ufw-no.conf
correr --binario "$bin"
que 'with ufw off: no note' no dice 'ufw is active'
correr --desinstalar
que 'uninstall: exit code 0' es 0

paso 'bad options'
correr --borrar-datos
que '--borrar-datos alone: exit code 1' es 1
correr --prefijo relativo --binario "$bin"
que 'relative --prefijo: exit code 1' es 1
correr --binario "$tmp/no-existe"
que 'missing --binario: exit code 1' es 1
correr --desinstalar --binario "$bin"
que '--desinstalar with --binario: exit code 1' es 1
correr --rara
que 'unknown option: exit code 2' es 2
correr --help
que '--help: exit code 0' es 0
que '--help explains --all-users' dice '--all-users'
que 'no bad option installed anything' no test -e "$casa/.local/bin/axolot"

if [ "$(id -u)" -eq 0 ]; then
  paso 'as root'
  codigo=0
  HOME=$casa SUDO_USER=alguien sh "$aqui/instalar.sh" --binario "$bin" >"$tmp/salida.txt" 2>&1 || codigo=$?
  que 'sudo without --todos is refused' es 1
  que 'and says why' dice 'without sudo'
  sistema=$tmp/sistema
  sysctl=--sin-sysctl
  [ "${AXOLOT_PRUEBA_SYSCTL:-}" != 1 ] || sysctl=
  # shellcheck disable=SC2086
  correr --todos --prefijo "$sistema" --binario "$bin" --ffmpeg "$ffa" $sysctl
  que 'for all users: exit code 0' es 0
  que 'axolot in <prefix>/bin' igual "$bin" "$sistema/bin/axolot"
  que 'menu entry in <prefix>/share' grep -qxF "Exec=$sistema/bin/axolot" "$sistema/share/applications/$ID_APP.desktop"
  que 'bundled FFmpeg' test -f "$sistema/lib/axolot/libavcodec.so.61.19.101"
  que 'nothing in the home folder' no test -e "$casa/.local/bin/axolot"
  if [ -z "$sysctl" ]; then
    que 'sysctl.d file' test -f /etc/sysctl.d/60-axolot.conf
    if [ -d /etc/udev/rules.d ]; then
      que 'udev rule for the controllers' test -f /etc/udev/rules.d/70-axolot.rules
    fi
  fi
  # The firewall rule: without a terminal nobody said yes, so ufw is not touched. A rule that an
  # earlier run did add (written in the list) survives an update and --uninstall takes it back.
  ufw_conf=$tmp/ufw-si.conf
  # shellcheck disable=SC2086
  correr --todos --prefijo "$sistema" --binario "$bin" --ffmpeg "$ffa" $sysctl
  que 'active ufw, nobody to ask: exit code 0' es 0
  que 'says ufw is active' dice 'ufw is active'
  que 'did not call ufw' no test -e "$tmp/ufw-llamadas.txt"
  lista_sistema=$sistema/lib/axolot/instalado.txt
  { head -n 1 "$lista_sistema"; echo '# firewall: ufw 192.0.2.0/24'; tail -n +2 "$lista_sistema"; } >"$tmp/lista"
  cat "$tmp/lista" >"$lista_sistema"
  # shellcheck disable=SC2086
  correr --todos --prefijo "$sistema" --binario "$bin" --ffmpeg "$ffa" $sysctl
  que 'an update keeps the recorded rule' grep -qxF '# firewall: ufw 192.0.2.0/24' "$lista_sistema"
  que 'and does not offer it again' no dice 'ufw is active'
  correr --desinstalar --todos --prefijo "$sistema"
  que 'uninstall for all users: exit code 0' es 0
  que 'uninstall takes the ufw rule back' grep -qxF 'delete allow proto udp from 192.0.2.0/24 to any port 9303:9319' "$tmp/ufw-llamadas.txt"
  que 'nothing left in <prefix>' vacia "$sistema"

  # A rule for those ports that somebody added by hand is theirs: not asked for, not recorded,
  # and --uninstall leaves it alone.
  rm -f "$tmp/ufw-llamadas.txt"
  printf '9303:9319/udp              ALLOW       192.168.1.0/24\n' >"$tmp/ufw-reglas.txt"
  export AXOLOT_PRUEBA_RESPUESTA=y
  # shellcheck disable=SC2086
  correr --todos --prefijo "$sistema" --binario "$bin" --ffmpeg "$ffa" $sysctl
  que 'the rule is already there: exit code 0' es 0
  que 'no question and no note' no dice 'ufw'
  que 'did not call ufw allow' no test -e "$tmp/ufw-llamadas.txt"
  que 'no rule recorded' no grep -q '^# firewall:' "$lista_sistema"
  correr --desinstalar --todos --prefijo "$sistema"
  que 'uninstall does not delete their rule' no test -e "$tmp/ufw-llamadas.txt"
  # The same rule, but `ufw status` does not show it (another way to write it): ufw itself says
  # it exists when asked to add it, and it is still not ours.
  rm -f "$tmp/ufw-reglas.txt"
  : >"$tmp/ufw-ya-esta"
  # shellcheck disable=SC2086
  correr --todos --prefijo "$sistema" --binario "$bin" --ffmpeg "$ffa" $sysctl
  if ip -4 route show default 2>/dev/null | grep -q ' dev '; then
    que 'ufw says it exists: says it was left alone' dice 'already had that rule'
  else
    # No default route here (a container without a network): there is no network to offer,
    # so ufw is not asked.
    que 'without a network to offer, ufw is not asked' no test -e "$tmp/ufw-llamadas.txt"
  fi
  que 'no rule recorded' no grep -q '^# firewall:' "$lista_sistema"
  correr --desinstalar --todos --prefijo "$sistema"
  que 'uninstall does not delete it' no grep -q '^delete' "$tmp/ufw-llamadas.txt"
  # With a yes and no rule there, it is added, recorded and taken back.
  rm -f "$tmp/ufw-ya-esta" "$tmp/ufw-llamadas.txt"
  # shellcheck disable=SC2086
  correr --todos --prefijo "$sistema" --binario "$bin" --ffmpeg "$ffa" $sysctl
  if grep -q '^# firewall: ufw ' "$lista_sistema"; then
    que 'a yes adds the rule' grep -q '^allow proto udp from .* to any port 9303:9319' "$tmp/ufw-llamadas.txt"
    correr --desinstalar --todos --prefijo "$sistema"
    que 'and --uninstall takes it back' grep -q '^delete allow proto udp from .* to any port 9303:9319' "$tmp/ufw-llamadas.txt"
  else
    # No default route here (a container without a network): there is no network to offer.
    que 'without a network to offer, only the note' dice 'ufw is active'
    correr --desinstalar --todos --prefijo "$sistema"
  fi
  unset AXOLOT_PRUEBA_RESPUESTA
  ufw_conf=$tmp/ufw-no.conf
  if [ -z "$sysctl" ]; then
    que 'sysctl.d file removed' no test -e /etc/sysctl.d/60-axolot.conf
    que 'udev rule removed' no test -e /etc/udev/rules.d/70-axolot.rules
  fi
else
  printf '\n   skip  all-users checks: they need root\n'
fi

echo
if [ "$fallas" -gt 0 ]; then
  echo "probar-instalar: $fallas of $pasos checks FAILED"
  exit 1
fi
echo "probar-instalar: all $pasos checks passed"
