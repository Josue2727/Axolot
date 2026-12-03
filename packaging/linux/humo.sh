#!/bin/sh
# Prueba de humo: abre Axolot en un X11 sin pantalla (Xvfb) con Vulkan por software (lavapipe) y
# comprueba que la ventana aparece, que sigue viva a los 10 segundos y que se cierra con SIGTERM.
# No se conecta a ninguna consola: los datos van a una carpeta temporal y el descubrimiento
# queda apagado.
#
#   packaging/linux/humo.sh target/release/axolot
#
# Hace falta: Xvfb y un Vulkan por software (packaging/linux/deps.sh --humo).
set -eu

bin=${1:?ruta del ejecutable de axolot}
tmp=$(mktemp -d)
pantalla=:${AXOLOT_HUMO_DISPLAY:-97}
limpiar() {
  if [ -n "${app:-}" ]; then kill -9 "$app" 2>/dev/null || true; fi
  if [ -n "${x:-}" ]; then kill "$x" 2>/dev/null || true; fi
  rm -rf "$tmp"
}
trap limpiar EXIT

Xvfb "$pantalla" -screen 0 1280x720x24 -nolisten tcp >"$tmp/xvfb.log" 2>&1 &
x=$!
sleep 2
kill -0 "$x" 2>/dev/null || { echo "humo: Xvfb no arrancó"; cat "$tmp/xvfb.log"; exit 1; }

mkdir -p "$tmp/datos/axolot" "$tmp/run"
chmod 700 "$tmp/run"
# Sin descubrimiento: la prueba no manda nada a la red.
printf '[settings]\nauto_discovery=false\n' >"$tmp/datos/axolot/settings.ini"
env -u WAYLAND_DISPLAY DISPLAY="$pantalla" XDG_DATA_HOME="$tmp/datos" XDG_RUNTIME_DIR="$tmp/run" \
  HOME="$tmp" CHIAKI_MANDOS=gilrs AXOLOT_SIN_LLAVERO=1 "$bin" >"$tmp/axolot.log" 2>&1 &
app=$!

sleep 10
if ! kill -0 "$app" 2>/dev/null; then
  echo "humo: axolot terminó antes de tiempo"
  tail -40 "$tmp/axolot.log"
  exit 1
fi
if grep -q "PANIC" "$tmp/axolot.log"; then
  echo "humo: axolot entró en pánico"
  grep -A20 "PANIC" "$tmp/axolot.log" | head -40
  exit 1
fi
grep -q "chiaki-ui starting" "$tmp/axolot.log" || { echo "humo: la app no llegó a arrancar"; tail -20 "$tmp/axolot.log"; exit 1; }

kill -TERM "$app"
i=0
while kill -0 "$app" 2>/dev/null; do
  i=$((i + 1))
  if [ "$i" -gt 50 ]; then
    echo "humo: axolot no se cerró con SIGTERM"
    exit 1
  fi
  sleep 0.1
done
app=
echo "humo: bien (la ventana abrió, siguió viva 10 s y se cerró con SIGTERM)"
