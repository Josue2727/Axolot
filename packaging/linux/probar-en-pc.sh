#!/bin/sh
# Checks what this Linux PC has for Axolot and writes a text report: GPU (Vulkan, Vulkan
# Video, VA-API), capture card (V4L2: formats and real frames per second), controllers
# (hidraw and permissions), libraries and network. It is meant for a real PC (not a virtual
# machine): the test VMs have no GPU or USB.
#
#   packaging/linux/probar-en-pc.sh [report.txt]
#
# It changes nothing on the system: no installs, no sound, no windows, and nothing is sent to
# the network or the consoles. It does not read Axolot's settings. The report has neither the
# user name nor the machine name (the home folder shows as ~). Missing tools (vulkaninfo,
# vainfo, v4l2-ctl) are noted along with the package that provides them; nothing more.
#
# What has to be checked by eye (the capture card viewer, the controller, the PS5 over the
# local network) is in docs/LINUX-TESTING.md.
set -u

informe=${1:-axolot-informe-$(date +%Y%m%d-%H%M%S).txt}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
hay() { command -v "$1" >/dev/null 2>&1; }
# Without the user name (the machine name is not written anywhere).
limpiar() {
  sed -e "s|${HOME:-/nonexistent}|~|g" -e "s|/home/[^/ ]*|~|g"
}
titulo() { printf '\n== %s\n' "$1"; }
bien=0 mal=0 dudas=0
ok() { bien=$((bien + 1)); printf '  [ ok ]  %s\n' "$1"; }
falla() { mal=$((mal + 1)); printf '  [FAIL]  %s\n' "$1"; }
duda() { dudas=$((dudas + 1)); printf '  [ ?? ]  %s\n' "$1"; }
falta_herramienta() { # command, package on Arch/CachyOS, Debian/Ubuntu, Fedora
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
    # Vulkan Video (decoding H.264/HEVC on the GPU without VA-API), for each GPU.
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
  # Axolot uses the distribution's FFmpeg when it is 7.1, 8 or 9 (libavcodec 61, 62 or 63) and
  # has the H.264 and HEVC decoders; otherwise the minimal 7.1 it takes along (../lib/axolot).
  ffmpeg_distro=''
  for par in '61 7.1' '62 8' '63 9'; do
    if printf '%s\n' "$cache" | grep -q "libavcodec\.so\.${par%% *} "; then
      ffmpeg_distro="FFmpeg ${par#* } (libavcodec.so.${par%% *})"
      break
    fi
  done
  if [ -n "$ffmpeg_distro" ]; then
    ok "$ffmpeg_distro from the distribution: Axolot uses it if it decodes H.264 and HEVC, else the 7.1 it takes along"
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
    # The USB device (vendor:product), to recognize the capture card.
    usb=$(cd -P "$v/device/.." 2>/dev/null && [ -f idVendor ] && echo "$(cat idVendor):$(cat idProduct)")
    indice=$(cat "$v/index" 2>/dev/null)
    # Index 0 is the video one; the others are metadata.
    [ "${indice:-0}" = 0 ] || continue
    hubo=1
    echo "  $dev: $nombre${usb:+ (USB $usb)}"
    if [ -r "$dev" ] && [ -w "$dev" ]; then ok "$dev: your user can open it"; else falla "$dev: your user cannot open it (group video?)"; fi
    if hay v4l2-ctl; then
      v4l2-ctl -d "$dev" --list-formats-ext 2>/dev/null |
        awk '/\[[0-9]+\]:/ {f=$2} /Size:/ {s=$3} /Interval:/ {gsub(/[()]/,""); print "    " f " " s " " $4 " fps"}' |
        sort -u | sort -t ' ' -k 6 -n -r | head -n 12
      # Real frames per second, 3 seconds per format (without showing anything).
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
    # The sound of the same capture card (its ALSA card).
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
    # Bus:vendor:product. Sony (054C), 8BitDo (2DC8), Microsoft (045E), Nintendo (057E), Valve (28DE).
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

  titulo "Keyring (the saved secrets)"
  # Only whether a Secret Service answers on the session bus; nothing in it is read.
  if hay busctl && busctl --user list 2>/dev/null | grep -q '^org\.freedesktop\.secrets[[:space:]]'; then
    ok "a Secret Service is there (KWallet, GNOME Keyring...): the saved secrets are encrypted with a key kept in it"
  elif hay busctl; then
    duda "no Secret Service on the session bus: the saved secrets stay in plain text in a file only you can read"
  else
    echo "  busctl is not here: cannot tell whether there is a Secret Service"
  fi

  titulo "Network (Remote Play)"
  r=$(cat /proc/sys/net/core/rmem_max 2>/dev/null)
  if [ "${r:-0}" -ge 4194304 ]; then
    ok "net.core.rmem_max = $r"
  else
    duda "net.core.rmem_max = $r: the video socket gets a small buffer (instalar.sh --all-users, or the package, raises it to 4194304)"
  fi
  # The console answers a discovery request from its own port (PS5: UDP 9302, PS4: UDP 987) to
  # the local port Axolot sent it from (UDP 9303-9319). A firewall that drops incoming packets
  # by default drops those answers, and no console shows up.
  # `ufw status` needs root and prints nothing without it, so its configuration file is read
  # instead (and the service state where that file cannot be read).
  ufw_activo=''
  if [ -r /etc/ufw/ufw.conf ]; then
    if grep -q '^ENABLED=yes' /etc/ufw/ufw.conf; then ufw_activo=1; fi
  elif hay systemctl && [ "$(systemctl is-active ufw 2>/dev/null)" = active ]; then
    ufw_activo=1
  fi
  if hay firewall-cmd && firewall-cmd --state >/dev/null 2>&1; then
    duda "firewalld is running: if no console is found, let the answers in: sudo firewall-cmd --permanent --add-port=9303-9319/udp && sudo firewall-cmd --reload"
  elif [ -n "$ufw_activo" ]; then
    duda "ufw is active: if no console is found, let the answers in from your network, for example: sudo ufw allow proto udp from 192.168.1.0/24 to any port 9303:9319"
  else
    echo "  no active firewalld or ufw found"
  fi

  titulo "Summary"
  echo "  $bien ok, $mal failed, $dudas to look at"
} 2>&1 | limpiar | tee "$informe"
echo
echo "Report saved in $informe (no user or machine name in it)."
