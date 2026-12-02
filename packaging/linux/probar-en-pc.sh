#!/bin/sh
# Mira qué tiene esta PC con Linux para Axolot y deja un informe de texto: GPU (Vulkan, Vulkan
# Video, VA-API), capturadora (V4L2: formatos y fotogramas por segundo de verdad), mandos
# (hidraw y permisos), bibliotecas y red. Es para una PC de verdad (no una máquina virtual): las
# VMs de prueba no tienen GPU ni USB.
#
#   packaging/linux/probar-en-pc.sh [informe.txt]
#
# No cambia nada del sistema, no instala nada, no suena nada, no abre ventanas y no manda nada a
# la red ni a las consolas. No lee los ajustes de Axolot. En el informe no van el nombre de
# usuario ni el de la máquina (la carpeta personal sale como ~). Las herramientas que falten
# (vulkaninfo, vainfo, v4l2-ctl) se anotan con el paquete que las trae; nada más.
#
# Lo que hay que mirar con los ojos (el visor de la capturadora, el mando, la PS5 por la red
# local) está en docs/PRUEBAS-LINUX.md.
set -u

informe=${1:-axolot-informe-$(date +%Y%m%d-%H%M%S).txt}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
hay() { command -v "$1" >/dev/null 2>&1; }
# Sin el nombre de usuario (el de la máquina no se escribe en ningún lado).
limpiar() {
  sed -e "s|${HOME:-/nonexistent}|~|g" -e "s|/home/[^/ ]*|~|g"
}
titulo() { printf '\n== %s\n' "$1"; }
bien=0 mal=0 dudas=0
ok() { bien=$((bien + 1)); printf '  [ ok ]  %s\n' "$1"; }
falla() { mal=$((mal + 1)); printf '  [FAIL]  %s\n' "$1"; }
duda() { dudas=$((dudas + 1)); printf '  [ ?? ]  %s\n' "$1"; }
falta_herramienta() { # orden, paquete en Arch/CachyOS, Debian/Ubuntu, Fedora
  duda "$1 is not installed (Arch/CachyOS: $2, Debian/Ubuntu: $3, Fedora: $4): skipped"
}

{
  echo "Axolot: report of this PC ($(date -u +%Y-%m-%dT%H:%MZ))"

  titulo "System"
  # shellcheck disable=SC1091
  [ ! -f /etc/os-release ] || (. /etc/os-release && echo "  distribution: ${PRETTY_NAME:-$ID}")
  echo "  kernel: $(uname -r) ($(uname -m))"
  echo "  glibc: $(ldd --version 2>&1 | head -n 1 | sed 's/.* //')"
  echo "  session: ${XDG_SESSION_TYPE:-?} / ${XDG_CURRENT_DESKTOP:-?}${GAMESCOPE_WAYLAND_DISPLAY:+ (gamescope)}"
  echo "  CPU: $(sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo | head -n 1), $(nproc) threads"
  if hay systemd-detect-virt && [ "$(systemd-detect-virt 2>/dev/null)" != none ]; then
    duda "this is a virtual machine ($(systemd-detect-virt)): GPU and USB results do not count"
  fi

  titulo "Graphics cards"
  if hay lspci; then
    lspci -nn | grep -E 'VGA|3D|Display' | sed 's/^/  /'
  else
    for d in /sys/class/drm/card[0-9]; do
      [ -e "$d/device/vendor" ] && echo "  $(basename "$d"): vendor $(cat "$d/device/vendor") device $(cat "$d/device/device") driver $(basename "$(readlink "$d/device/driver" 2>/dev/null)")"
    done
  fi
  for n in /dev/dri/renderD*; do
    [ -e "$n" ] || continue
    drv=$(basename "$(readlink "/sys/class/drm/$(basename "$n")/device/driver" 2>/dev/null)")
    if [ -r "$n" ] && [ -w "$n" ]; then ok "$n ($drv): your user can use it"; else falla "$n ($drv): your user cannot open it (groups video/render?)"; fi
  done

  titulo "Vulkan (the window, the image shaders and Vulkan Video)"
  if hay vulkaninfo; then
    vulkaninfo --summary >"$tmp/vk.txt" 2>"$tmp/vk.err" || true
    grep -E 'deviceName|deviceType|driverName|driverInfo|apiVersion' "$tmp/vk.txt" | sed 's/^[[:space:]]*/  /'
    if grep -q 'PHYSICAL_DEVICE_TYPE_\(DISCRETE\|INTEGRATED\)_GPU' "$tmp/vk.txt"; then
      ok "Vulkan sees a real GPU"
    elif grep -q deviceName "$tmp/vk.txt"; then
      falla "Vulkan only sees a software device (llvmpipe): the GPU driver is not installed"
    else
      falla "Vulkan does not work: $(head -n 2 "$tmp/vk.err" | tr '\n' ' ')"
    fi
    # Vulkan Video (decodificar H.264/HEVC en la GPU sin VA-API), por cada GPU.
    vulkaninfo >"$tmp/vkfull.txt" 2>/dev/null || true
    for ext in VK_KHR_video_decode_queue VK_KHR_video_decode_h264 VK_KHR_video_decode_h265; do
      n=$(grep -c "$ext" "$tmp/vkfull.txt")
      if [ "$n" -gt 0 ]; then ok "$ext ($n device(s))"; else duda "$ext: not offered by any device"; fi
    done
  else
    falta_herramienta vulkaninfo vulkan-tools vulkan-tools vulkan-tools
  fi

  titulo "VA-API (hardware decoding of the stream)"
  if hay vainfo; then
    for n in /dev/dri/renderD*; do
      [ -e "$n" ] || continue
      if vainfo --display drm --device "$n" >"$tmp/va.txt" 2>&1; then
        echo "  $n: $(sed -n 's/.*Driver version: //p' "$tmp/va.txt")"
        for perfil in VAProfileH264High VAProfileHEVCMain VAProfileHEVCMain10; do
          if grep -q "${perfil}[[:space:]]*:[[:space:]]*VAEntrypointVLD" "$tmp/va.txt"; then
            ok "$n decodes $perfil"
          else
            falla "$n does not decode $perfil"
          fi
        done
      else
        falla "$n: vainfo failed: $(tail -n 1 "$tmp/va.txt")"
      fi
    done
  else
    falta_herramienta vainfo libva-utils vainfo libva-utils
  fi

  titulo "Libraries Axolot loads"
  cache=$( (ldconfig -p 2>/dev/null || /sbin/ldconfig -p 2>/dev/null) | limpiar)
  for so in libvulkan.so.1 libwayland-client.so.0 libxkbcommon.so.0 libopus.so.0 libva.so.2 \
    libva-drm.so.2 libSDL3.so.0 libasound.so.2; do
    if printf '%s\n' "$cache" | grep -q "^[[:space:]]*$so "; then ok "$so"; else falla "$so is missing"; fi
  done
  if printf '%s\n' "$cache" | grep -q 'libavcodec\.so\.61 '; then
    ok "FFmpeg 7.1 from the distribution (libavcodec.so.61)"
  else
    v=$(printf '%s\n' "$cache" | sed -n 's/^[[:space:]]*\(libavcodec\.so\.[0-9]*\) .*/\1/p' | sort -u | tr '\n' ' ')
    echo "  the distribution has ${v:-no FFmpeg}: Axolot uses the FFmpeg 7.1 it takes along"
  fi
  bin=$(command -v axolot 2>/dev/null) || bin=$HOME/.local/bin/axolot
  if [ -x "$bin" ]; then
    echo "  axolot: $(printf '%s' "$bin" | limpiar)"
    f=$(ldd "$bin" 2>/dev/null | grep 'not found' | tr -s ' \t' ' ' | tr '\n' ';')
    if [ -z "$f" ]; then ok "axolot finds all its libraries"; else falla "axolot does not find: $f"; fi
    d=$(dirname "$bin")/../lib/axolot
    # shellcheck disable=SC2012
    [ ! -d "$d" ] || echo "  bundled: $(ls "$d" | tr '\n' ' ')"
  else
    duda "Axolot is not installed (packaging/linux/instalar.sh)"
  fi

  titulo "Capture cards and cameras (V4L2)"
  hubo=
  for v in /sys/class/video4linux/video*; do
    [ -e "$v" ] || continue
    dev=/dev/$(basename "$v")
    nombre=$(cat "$v/name" 2>/dev/null)
    # El aparato USB (vendedor:producto), para reconocer la capturadora.
    usb=$(cd -P "$v/device/.." 2>/dev/null && [ -f idVendor ] && echo "$(cat idVendor):$(cat idProduct)")
    indice=$(cat "$v/index" 2>/dev/null)
    # El índice 0 es el de video; los demás son metadatos.
    [ "${indice:-0}" = 0 ] || continue
    hubo=1
    echo "  $dev: $nombre${usb:+ (USB $usb)}"
    if [ -r "$dev" ] && [ -w "$dev" ]; then ok "$dev: your user can open it"; else falla "$dev: your user cannot open it (group video?)"; fi
    if hay v4l2-ctl; then
      v4l2-ctl -d "$dev" --list-formats-ext 2>/dev/null |
        awk '/\[[0-9]+\]:/ {f=$2} /Size:/ {s=$3} /Interval:/ {gsub(/[()]/,""); print "    " f " " s " " $4 " fps"}' |
        sort -u | sort -t ' ' -k 6 -n -r | head -n 12
      # Fotogramas por segundo de verdad, 3 segundos por formato (sin mostrar nada).
      for fmt in YUYV MJPG; do
        v4l2-ctl -d "$dev" --list-formats 2>/dev/null | grep -q "'$fmt'" || continue
        if timeout 12 v4l2-ctl -d "$dev" --set-fmt-video=width=1920,height=1080,pixelformat="$fmt" \
          --set-parm=60 --stream-mmap=3 --stream-count=180 --stream-to=/dev/null >"$tmp/cap.txt" 2>&1; then
          fps=$(tr '\r' '\n' <"$tmp/cap.txt" | grep '^<' | sed -n 's/.* \([0-9.]*\) fps.*/\1/p' | tail -n 1)
          ok "$dev $fmt 1920x1080: 180 frames read${fps:+, $fps fps measured}"
        else
          duda "$dev $fmt 1920x1080: no frames (no HDMI signal, or the device is in use?): $(tr '\r' '\n' <"$tmp/cap.txt" | tail -n 1)"
        fi
      done
    fi
    # El sonido de la misma capturadora (su tarjeta de ALSA).
    for s in "$v"/device/../*/sound/card*; do
      [ -e "$s" ] && echo "    sound: $(basename "$s") ($(cat "$s/id" 2>/dev/null))"
    done
  done
  [ -n "$hubo" ] || duda "no V4L2 video device: plug the capture card in and run this again"
  hay v4l2-ctl || falta_herramienta v4l2-ctl v4l-utils v4l-utils v4l-utils
  if [ -e /sys/module/v4l2loopback ]; then ok "v4l2loopback is loaded (virtual camera)"; else echo "  v4l2loopback is not loaded (only needed for the virtual camera)"; fi

  titulo "Controllers (hidraw)"
  hubo=
  for h in /sys/class/hidraw/hidraw*; do
    [ -e "$h" ] || continue
    uevent=$(cat "$h/device/uevent" 2>/dev/null)
    id=$(printf '%s\n' "$uevent" | sed -n 's/^HID_ID=//p')
    nombre=$(printf '%s\n' "$uevent" | sed -n 's/^HID_NAME=//p')
    # Bus:vendedor:producto. Sony (054C), 8BitDo (2DC8), Microsoft (045E), Nintendo (057E), Valve (28DE).
    case $id in
      *:0000054C:* | *:00002DC8:* | *:0000045E:* | *:0000057E:* | *:000028DE:*) ;;
      *) continue ;;
    esac
    hubo=1
    dev=/dev/$(basename "$h")
    case $id in
      0005:*) bus=Bluetooth ;;
      0003:*) bus=USB ;;
      *) bus=$id ;;
    esac
    echo "  $dev: $nombre ($bus, $id)"
    if [ -r "$dev" ] && [ -w "$dev" ]; then
      ok "$dev: your user can open it (touchpad, gyro, haptics and adaptive triggers of a DualSense go through here)"
    else
      falla "$dev: your user cannot open it: a udev rule is missing (the steam-devices or game-devices-udev package has it)"
    fi
  done
  [ -n "$hubo" ] || duda "no PlayStation, 8BitDo, Xbox, Nintendo or Valve controller connected"
  for m in hid_playstation hid_sony; do
    [ -e "/sys/module/$m" ] && echo "  kernel driver loaded: $m"
  done
  for j in /dev/input/js*; do
    [ -e "$j" ] && echo "  joystick: $j"
  done

  titulo "Sound"
  if hay pactl && pactl info >"$tmp/pa.txt" 2>/dev/null; then
    echo "  $(sed -n 's/^Server Name: //p' "$tmp/pa.txt")"
    ok "the sound server answers"
  else
    duda "no PipeWire/PulseAudio answering (pactl): Axolot would use ALSA directly"
  fi

  titulo "Network (Remote Play)"
  r=$(cat /proc/sys/net/core/rmem_max 2>/dev/null)
  if [ "${r:-0}" -ge 4194304 ]; then
    ok "net.core.rmem_max = $r"
  else
    duda "net.core.rmem_max = $r: the video socket gets a small buffer (instalar.sh --all-users, or the package, raises it to 4194304)"
  fi
  if hay firewall-cmd && firewall-cmd --state >/dev/null 2>&1; then
    duda "firewalld is running: finding consoles on the network needs the UDP answers to get in (ports 987 and 9302)"
  elif hay ufw && ufw status 2>/dev/null | grep -q 'Status: active'; then
    duda "ufw is active: finding consoles on the network needs the UDP answers to get in (ports 987 and 9302)"
  else
    echo "  no active firewalld or ufw found"
  fi

  titulo "Summary"
  echo "  $bien ok, $mal failed, $dudas to look at"
} 2>&1 | limpiar | tee "$informe"
echo
echo "Report saved in $informe (no user or machine name in it)."
