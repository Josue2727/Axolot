#!/bin/sh
# Smoke test: opens Axolot on a display nobody sees and checks that the window comes up, that it
# is still alive after 10 seconds and that it closes on SIGTERM. It connects to no console: the
# data goes to a temporary folder, discovery is off and the desktop keyring is left alone.
#
#   packaging/linux/humo.sh target/release/axolot
#
# The display is one of:
# - Xvfb with a software Vulkan (lavapipe): `packaging/linux/deps.sh --humo` installs both. This
#   is what the CI uses.
# - Without Xvfb, on a KDE desktop: an offscreen KWin (`kwin_wayland --virtual`) in a session of
#   its own (its own D-Bus, HOME and runtime folder), so nothing shows up on the real screen and
#   nothing of the real session is touched. It uses the real GPU, so it also checks Wayland and
#   the real Vulkan driver. AXOLOT_HUMO=kwin forces it.
set -eu

bin=${1:?path of the axolot executable}

# The KWin way runs this same script again inside the private session.
if [ -z "${AXOLOT_HUMO_DENTRO:-}" ]; then
  modo=${AXOLOT_HUMO:-}
  if [ -z "$modo" ]; then
    if command -v Xvfb >/dev/null 2>&1; then
      modo=xvfb
    elif command -v kwin_wayland >/dev/null 2>&1 && command -v dbus-run-session >/dev/null 2>&1; then
      modo=kwin
    else
      echo "humo: no Xvfb and no kwin_wayland: install what packaging/linux/deps.sh --humo installs" >&2
      exit 1
    fi
  fi
  if [ "$modo" = kwin ]; then
    case $bin in
      /*) ;;
      *) bin=$(pwd)/$bin ;;
    esac
    privado=$(mktemp -d)
    mkdir -p "$privado/home" "$privado/run"
    chmod 700 "$privado/run"
    codigo=0
    # The environment is set before the private bus starts: the services it activates inherit
    # it, so none of them sees the real HOME, the real display or the real session bus. No
    # sound server either.
    env -u WAYLAND_DISPLAY -u DISPLAY -u DBUS_SESSION_BUS_ADDRESS -u XAUTHORITY \
      HOME="$privado/home" XDG_RUNTIME_DIR="$privado/run" XDG_CONFIG_HOME="$privado/config" \
      XDG_CACHE_HOME="$privado/cache" XDG_DATA_HOME="$privado/datos" \
      PULSE_SERVER=unix:/nonexistent PIPEWIRE_RUNTIME_DIR=/nonexistent \
      AXOLOT_HUMO_DENTRO=kwin dbus-run-session -- sh "$0" "$bin" || codigo=$?
    rm -rf "$privado"
    exit "$codigo"
  fi
fi

tmp=$(mktemp -d)
limpiar() {
  if [ -n "${app:-}" ]; then kill -9 "$app" 2>/dev/null || true; fi
  if [ -n "${x:-}" ]; then kill "$x" 2>/dev/null || true; fi
  rm -rf "$tmp"
}
trap limpiar EXIT

mkdir -p "$tmp/datos/axolot" "$tmp/run"
chmod 700 "$tmp/run"
# No discovery: the test sends nothing to the network.
printf '[settings]\nauto_discovery=false\n' >"$tmp/datos/axolot/settings.ini"

if [ "${AXOLOT_HUMO_DENTRO:-}" = kwin ]; then
  zocalo=axolot-humo
  kwin_wayland --virtual --no-lockscreen --no-global-shortcuts --socket "$zocalo" >"$tmp/kwin.log" 2>&1 &
  x=$!
  i=0
  until [ -S "$XDG_RUNTIME_DIR/$zocalo" ]; do
    i=$((i + 1))
    if [ "$i" -gt 100 ] || ! kill -0 "$x" 2>/dev/null; then
      echo "humo: kwin_wayland did not start"
      tail -n 20 "$tmp/kwin.log"
      exit 1
    fi
    sleep 0.1
  done
  WAYLAND_DISPLAY=$zocalo XDG_DATA_HOME="$tmp/datos" CHIAKI_MANDOS=gilrs AXOLOT_SIN_LLAVERO=1 \
    "$bin" >"$tmp/axolot.log" 2>&1 &
  app=$!
else
  pantalla=:${AXOLOT_HUMO_DISPLAY:-97}
  Xvfb "$pantalla" -screen 0 1280x720x24 -nolisten tcp >"$tmp/xvfb.log" 2>&1 &
  x=$!
  sleep 2
  kill -0 "$x" 2>/dev/null || { echo "humo: Xvfb did not start"; cat "$tmp/xvfb.log"; exit 1; }
  env -u WAYLAND_DISPLAY DISPLAY="$pantalla" XDG_DATA_HOME="$tmp/datos" XDG_RUNTIME_DIR="$tmp/run" \
    HOME="$tmp" CHIAKI_MANDOS=gilrs AXOLOT_SIN_LLAVERO=1 "$bin" >"$tmp/axolot.log" 2>&1 &
  app=$!
fi

sleep 10
if ! kill -0 "$app" 2>/dev/null; then
  echo "humo: axolot exited too soon"
  tail -40 "$tmp/axolot.log"
  exit 1
fi
if grep -q "PANIC" "$tmp/axolot.log"; then
  echo "humo: axolot panicked"
  grep -A20 "PANIC" "$tmp/axolot.log" | head -40
  exit 1
fi
grep -q "chiaki-ui starting" "$tmp/axolot.log" || { echo "humo: the app did not get to start"; tail -20 "$tmp/axolot.log"; exit 1; }
# The first frame is what says the window is really there.
if [ "${AXOLOT_HUMO_DENTRO:-}" = kwin ]; then
  grep -q "first frame on screen" "$tmp/axolot.log" || { echo "humo: no frame was drawn"; tail -20 "$tmp/axolot.log"; exit 1; }
fi

kill -TERM "$app"
i=0
while kill -0 "$app" 2>/dev/null; do
  i=$((i + 1))
  if [ "$i" -gt 50 ]; then
    echo "humo: axolot did not close on SIGTERM"
    exit 1
  fi
  sleep 0.1
done
app=
echo "humo: bien (la ventana abrió, siguió viva 10 s y se cerró con SIGTERM)"
