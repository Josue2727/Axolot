#!/bin/sh
# Installs Axolot on Linux without the distro package: for your user (in ~/.local, no
# password) or for all users (in /usr/local, with sudo). It also updates and
# uninstalls it.
#
# From a link (no need to clone anything; running it again updates it):
#
#   curl -fsSL <URL>/instalar.sh | sh
#   curl -fsSL <URL>/instalar.sh | sh -s -- --todos       # with options
#
# Downloads SHA256SUMS.txt from the same release and, depending on what it published, Axolot
# prebuilt for this machine or the source (built here); checks the SHA-256 of each download
# before using it, unpacks it in ~/.cache/axolot-instalar and goes on with that release's instalar.sh.
# Asks before installing distro packages or Rust (--yes accepts everything).
#
# From the repo or from a release folder:
#
#   packaging/linux/instalar.sh                     # for your user
#   packaging/linux/instalar.sh --todos             # for everyone (sudo only to copy)
#   packaging/linux/instalar.sh --desinstalar       # remove it; your settings stay
#   packaging/linux/instalar.sh --desinstalar --borrar-datos
#
# Where Axolot comes from:
#   - --binario PATH: a prebuilt binary, with --ffmpeg DIR if FFmpeg 7.1 has to ship with it
#     (the distro does not have it);
#   - an `axolot` next to this script (and `lib/` with FFmpeg): a release folder;
#   - from the repo: builds it with cargo (release profile) and, if the distro lacks FFmpeg 7.1,
#     builds the minimal one with ffmpeg.sh. Needs Rust (https://rustup.rs) and what deps.sh lists
#     (--dependencias installs it with sudo). Builds as your user: sudo is only for copying;
#   - if there is none of that (the loose script, or through a pipe), it downloads it: see above.
#
# What it installs (<prefix> = ~/.local or /usr/local; <data> = ~/.local/share or /usr/local/share):
#   <prefix>/bin/axolot, <prefix>/lib/axolot/ (the bundled FFmpeg and instalado.txt, the list of
#   what was installed, used by updates and --desinstalar), and in <data> the app menu entry,
#   the icon and the metainfo. For everyone, also /etc/sysctl.d/60-axolot.conf (allows asking
#   for a 4 MB network buffer; see that file) and /etc/udev/rules.d/70-axolot.rules
#   (PlayStation controllers through hidraw, without root). Each user's settings, consoles and
#   recordings live in ~/.local/share/axolot: left alone unless --borrar-datos is given.
set -eu

# Everything is inside a function called on the last line: if the download is cut halfway
# (curl | sh), nothing runs.
principal() {

ID_APP=io.github.Josue2727.Axolot
# Where to download from when there is nothing local. Each release publishes instalar.sh,
# SHA256SUMS.txt, axolot-<version>-fuente.tar.gz and axolot-<version>-linux-<arch>.tar.gz there
# (packaging/linux/artefactos.sh builds them). AXOLOT_URL or --desde change it.
#
# "latest" is the newest stable release: GitHub does not count pre-releases there. If the
# stable one has nothing for Linux, the release list is checked (URL_API, no account or
# token) and the newest release that has it is taken, even a pre-release. Only files from
# this repository's releases are accepted (URL_DESCARGAS).
REPO=Josue2727/Axolot
URL_BASE=https://github.com/$REPO/releases/latest/download
URL_API="https://api.github.com/repos/$REPO/releases?per_page=10"
URL_DESCARGAS=https://github.com/$REPO/releases/download/

# Running from a file (with the rest next to it) or through a pipe?
yo='' aqui='' raiz=''
case $(basename -- "$0") in
  sh | bash | dash | ash | ksh | zsh | busybox | -*) ;;
  *)
    if [ -f "$0" ]; then
      aqui=$(cd "$(dirname -- "$0")" && pwd)
      yo=$aqui/$(basename -- "$0")
      raiz=$(cd "$aqui/../.." 2>/dev/null && pwd) || raiz=
    fi
    ;;
esac

uso() {
  cat <<'FIN'
Usage: instalar.sh [options]
       curl -fsSL <URL>/instalar.sh | sh -s -- [options]

  (no options)       install or update Axolot for your user (~/.local, no password)
  --all-users        install or update it for all users (/usr/local; sudo only to copy)
  --uninstall        remove it (your settings, consoles and recordings stay)
  --delete-data      with --uninstall: also delete your settings, consoles and recordings
  --binary PATH      install this axolot executable instead of building it
  --ffmpeg DIR       bundle the FFmpeg 7.1 libraries in DIR (when the distribution lacks them)
  --prefix DIR       program in DIR/bin and DIR/lib (with --all-users, the menu entry in DIR/share)
  --dependencies     first install the build dependencies (packaging/linux/deps.sh, with sudo)
  --no-sysctl        with --all-users: skip /etc/sysctl.d/60-axolot.conf and the udev rule
  --from URL         download Axolot from URL (a folder with SHA256SUMS.txt) instead of using
                     what is next to this script; the default when there is nothing next to it
  --build            with a download: build from the source even if a ready-made build exists
  --clean            delete the download and build folder (~/.cache/axolot-instalar) and exit
  -y, --yes          do not ask before installing distribution packages or Rust
  -n, --dry-run      show what would be done, change nothing
  -h, --help         show this help

The same options in Spanish: --todos, --desinstalar, --borrar-datos, --binario, --prefijo,
--dependencias, --sin-sysctl, --desde, --compilar, --limpiar, --si, --simular.
FIN
}

# Colors only on a terminal.
c_error='' c_aviso='' c_bien='' c_fin=''
if [ -t 2 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-dumb}" != dumb ]; then
  c_error=$(printf '\033[1;31m') c_aviso=$(printf '\033[33m')
  c_bien=$(printf '\033[32m') c_fin=$(printf '\033[0m')
fi
falla() {
  printf '%sinstalar.sh: %s%s\n' "$c_error" "$*" "$c_fin" >&2
  exit 1
}
nota() { printf 'instalar.sh: %s\n' "$*"; }
aviso() { printf '%sinstalar.sh: %s%s\n' "$c_aviso" "$*" "$c_fin" >&2; }
listo() { printf '%sinstalar.sh: %s%s\n' "$c_bien" "$*" "$c_fin"; }
soy_root() { [ "$(id -u)" -eq 0 ]; }
hay() { command -v "$1" >/dev/null 2>&1; }
absoluta() { # path → absolute path (the file or folder must exist)
  if [ -d "$1" ]; then (cd "$1" && pwd); else printf '%s/%s\n' "$(cd "$(dirname "$1")" && pwd)" "$(basename "$1")"; fi
}

todos='' desinstalar='' borrar_datos='' binario='' ffmpeg='' prefijo='' dependencias=''
sin_sysctl='' como_root='' desde='' compilar='' limpiar='' si='' simular='' por_enlace=''
while [ $# -gt 0 ]; do
  case $1 in
    --todos | --all-users) todos=1 ;;
    --desinstalar | --uninstall) desinstalar=1 ;;
    --borrar-datos | --delete-data) borrar_datos=1 ;;
    --binario | --binary | --ffmpeg | --prefijo | --prefix | --desde | --from)
      { [ $# -ge 2 ] && [ -n "$2" ]; } || falla "$1 needs a value"
      case $1 in
        --binario | --binary) binario=$2 ;;
        --ffmpeg) ffmpeg=$2 ;;
        --desde | --from) desde=$2 ;;
        *) prefijo=$2 ;;
      esac
      shift
      ;;
    --dependencias | --dependencies) dependencias=1 ;;
    --sin-sysctl | --no-sysctl) sin_sysctl=1 ;;
    --compilar | --build) compilar=1 ;;
    --limpiar | --clean) limpiar=1 ;;
    -y | --si | --yes) si=1 ;;
    -n | --simular | --dry-run) simular=1 ;;
    # Internal: the copy step for everyone, which runs with sudo; and the second half of an
    # install from a link (the downloaded release's instalar.sh).
    --como-root) como_root=1 ;;
    --por-enlace) por_enlace=1 ;;
    -h | --help)
      uso
      exit 0
      ;;
    *)
      echo "instalar.sh: unknown option $1" >&2
      uso >&2
      exit 2
      ;;
  esac
  shift
done

[ -z "$borrar_datos" ] || [ -n "$desinstalar" ] || falla "--delete-data goes with --uninstall"
if [ -n "$desinstalar" ] && { [ -n "$binario" ] || [ -n "$ffmpeg" ] || [ -n "$dependencias" ] || [ -n "$desde" ]; }; then
  falla "--uninstall does not take --binary, --ffmpeg, --dependencies or --from"
fi
[ -z "$desde" ] || [ -z "$binario" ] || falla "--from and --binary do not go together"
# With sudo and without --todos, everything would land in the home folder but owned by root.
if [ -z "$todos" ] && soy_root && [ -n "${SUDO_USER:-}" ]; then
  falla "to install for your user run it without sudo; for all users add --all-users"
fi

# Asks yes or no. Through a pipe (curl | sh) stdin is not the keyboard: it asks on the
# terminal; with no terminal it cannot ask, and --yes is needed to accept.
confirmar() {
  [ -z "$si" ] || return 0
  if [ -t 0 ]; then
    printf 'instalar.sh: %s [Y/n] ' "$1" >&2
    read -r r || r=n
  elif (: </dev/tty) 2>/dev/null; then
    printf 'instalar.sh: %s [Y/n] ' "$1" >/dev/tty
    read -r r </dev/tty || r=n
  else
    falla "$1 -- there is no terminal to ask: run it again with --yes to accept"
  fi
  case $r in
    '' | y | Y | yes | Yes | YES | s | S | si | Si | sí | Sí) return 0 ;;
    *) return 1 ;;
  esac
}

# An opt-in question: only an explicit yes counts. --yes does not answer it, and without a
# terminal the answer is no. AXOLOT_PRUEBA_RESPUESTA: only for the tests, the answer to give.
confirmar_opcional() {
  if [ -n "${AXOLOT_PRUEBA_RESPUESTA:-}" ]; then
    r=$AXOLOT_PRUEBA_RESPUESTA
  elif [ -t 0 ]; then
    printf 'instalar.sh: %s [y/N] ' "$1" >&2
    read -r r || r=n
  elif (: </dev/tty) 2>/dev/null; then
    printf 'instalar.sh: %s [y/N] ' "$1" >/dev/tty
    read -r r </dev/tty || r=n
  else
    return 1
  fi
  case $r in
    y | Y | yes | Yes | YES | s | S | si | Si | sí | Sí) return 0 ;;
    *) return 1 ;;
  esac
}

# ---- Firewall --------------------------------------------------------------------------------
# A console answers a discovery request from its own port (PS5: UDP 9302, PS4: UDP 987) to the
# local port Axolot sent it from (UDP 9303-9319). A firewall that drops incoming packets by
# default (ufw on CachyOS, for example) drops those answers and no console shows up.
PUERTOS_BUSQUEDA=9303:9319
# AXOLOT_PRUEBA_UFW_CONF: only for the tests, another ufw.conf to read.
ufw_activo() {
  conf=${AXOLOT_PRUEBA_UFW_CONF:-/etc/ufw/ufw.conf}
  if [ -r "$conf" ]; then
    grep -q '^ENABLED=yes' "$conf"
  else
    hay systemctl && [ "$(systemctl is-active ufw 2>/dev/null)" = active ]
  fi
}
# The network of the default route, as a.b.c.d/n (empty if it cannot be told).
red_local() {
  hay ip || return 0
  dev=$(ip -4 route show default 2>/dev/null | sed -n 's/.* dev \([^ ]*\).*/\1/p' | head -n 1)
  [ -n "$dev" ] || return 0
  ip -4 route show dev "$dev" scope link 2>/dev/null | sed -n 's/^\([0-9.]*\/[0-9]*\) .*/\1/p' | head -n 1
}
# Does ufw already let the discovery answers in? (A rule for those ports that somebody added
# before: it is theirs, so it is neither asked for again nor recorded as ours.) `ufw status`
# only answers to root; for anyone else this says no.
ufw_ya_deja() {
  hay ufw || return 1
  ufw status 2>/dev/null | grep -E "^$PUERTOS_BUSQUEDA/udp[[:space:]]+ALLOW" >/dev/null
}
# The ufw rule instalar.sh added, as recorded in the list of what was installed (empty: none).
regla_ufw_anotada() {
  [ -f "$1" ] || return 0
  sed -n 's/^# firewall: ufw \([0-9.]*\/[0-9]*\)$/\1/p' "$1" | head -n 1
}

# ---- Where -----------------------------------------------------------------------------------
if [ -n "$prefijo" ]; then
  case $prefijo in
    /*) ;;
    *) falla "--prefix must be an absolute path" ;;
  esac
  while [ "${prefijo%/}" != "$prefijo" ]; do prefijo=${prefijo%/}; done
  [ -n "$prefijo" ] || falla "--prefix cannot be /"
fi
prefijo_dado=$prefijo
if [ -n "$todos" ]; then
  prefijo=${prefijo:-/usr/local}
  datos=$prefijo/share
else
  { [ -n "${HOME:-}" ] && [ "$HOME" != / ]; } || falla "HOME is not set"
  prefijo=${prefijo:-$HOME/.local}
  # XDG: a relative XDG_DATA_HOME is not valid.
  case ${XDG_DATA_HOME:-} in
    /*) datos=${XDG_DATA_HOME%/} ;;
    *) datos=$HOME/.local/share ;;
  esac
fi
bindir=$prefijo/bin
libdir=$prefijo/lib/axolot
lista=$libdir/instalado.txt
entrada=$datos/applications/$ID_APP.desktop
icono=$datos/icons/hicolor/512x512/apps/$ID_APP.png
metainfo=$datos/metainfo/$ID_APP.metainfo.xml
conf_sysctl=/etc/sysctl.d/60-axolot.conf
regla_udev=/etc/udev/rules.d/70-axolot.rules

# The folder for the downloads and the build of an install from a link.
carpeta_trabajo() {
  case ${XDG_CACHE_HOME:-} in
    /*) printf '%s/axolot-instalar\n' "${XDG_CACHE_HOME%/}" ;;
    *) printf '%s/.cache/axolot-instalar\n' "$HOME" ;;
  esac
}

# The data of whoever runs the script (with sudo, the requesting user's data is not touched here).
datos_usuario() {
  case ${XDG_DATA_HOME:-} in
    /*) printf '%s/axolot\n' "${XDG_DATA_HOME%/}" ;;
    *) printf '%s/.local/share/axolot\n' "$HOME" ;;
  esac
}

# The same script with sudo for what belongs to root (copying or deleting in /usr/local and /etc).
con_sudo() {
  [ -n "$yo" ] || falla "internal: no script file for the root step"
  hay sudo || falla "for all users this needs root, and sudo is not installed"
  nota "asking sudo for permission to write in $prefijo"
  sudo -- sh "$yo" --como-root "$@"
}

ldconfig_p() {
  if hay ldconfig; then
    ldconfig -p 2>/dev/null || true
  elif [ -x /sbin/ldconfig ]; then
    /sbin/ldconfig -p 2>/dev/null || true
  fi
}

# " id id_like " from /etc/os-release (empty if there is none).
familia_distro() {
  # shellcheck disable=SC1091
  [ ! -f /etc/os-release ] || (. /etc/os-release && echo " ${ID:-} ${ID_LIKE:-} ")
}
nombre_distro() {
  # shellcheck disable=SC1091
  if [ -f /etc/os-release ]; then (. /etc/os-release && echo "${PRETTY_NAME:-${NAME:-Linux}}"); else echo Linux; fi
}
es_nixos() { [ -e /etc/NIXOS ]; }
# An image-based system (Fedora Atomic, Bazzite, Kinoite, CoreOS...): /usr is read-only
# and build packages are not installed with dnf. Not inside a container (toolbox).
es_de_imagen() { [ -e /run/ostree-booted ] && [ ! -e /run/.containerenv ] && [ ! -e /.dockerenv ]; }
es_musl() { ! ldconfig_p | grep -q 'libc\.so\.6' && ls /lib/ld-musl-* >/dev/null 2>&1; }

refrescar_iconos() {
  hicolor=$datos/icons/hicolor
  [ -d "$hicolor" ] || return 0
  # Only rebuild the cache if one already existed (creating it in ~/.local/share/icons would
  # make GTK miss the icons other apps add later without rebuilding it).
  if [ -f "$hicolor/icon-theme.cache" ] && hay gtk-update-icon-cache; then
    gtk-update-icon-cache -q -t -f "$hicolor" 2>/dev/null || true
  else
    touch "$hicolor" 2>/dev/null || true
  fi
}

# ---- Clean up --------------------------------------------------------------------------------
if [ -n "$limpiar" ]; then
  t=$(carpeta_trabajo)
  case $t in
    /*/axolot-instalar) ;;
    *) falla "unexpected work folder: $t" ;;
  esac
  if [ -n "$simular" ]; then
    nota "would delete $t"
  elif [ -d "$t" ]; then
    rm -rf -- "$t"
    nota "deleted $t"
  else
    nota "nothing to delete: there is no $t"
  fi
  exit 0
fi

# ---- Uninstall -------------------------------------------------------------------------------
quitar() {
  if [ ! -f "$lista" ]; then
    if [ -z "$todos" ] && [ -f /usr/local/lib/axolot/instalado.txt ]; then
      falla "Axolot is not installed for your user; it is installed for all users (add --all-users)"
    fi
    falla "Axolot is not installed in $prefijo (there is no $lista)"
  fi
  if [ -n "$simular" ]; then
    nota "would remove what $lista lists:"
    grep -v '^#' "$lista" | sed 's/^/  /'
    return 0
  fi
  red_ufw=$(regla_ufw_anotada "$lista")
  if [ -n "$red_ufw" ]; then
    if soy_root && hay ufw &&
      ufw delete allow proto udp from "$red_ufw" to any port "$PUERTOS_BUSQUEDA" >/dev/null 2>&1; then
      nota "removed the ufw rule for console discovery (UDP $PUERTOS_BUSQUEDA from $red_ufw)"
    else
      nota "the ufw rule for console discovery stays; remove it with: sudo ufw delete allow proto udp from $red_ufw to any port $PUERTOS_BUSQUEDA"
    fi
  fi
  while IFS= read -r f; do
    case $f in
      '' | '#'*) continue ;;
    esac
    # Never delete anything outside what this script installs.
    case $f in
      "$prefijo"/* | "$datos"/* | "$conf_sysctl" | "$regla_udev") rm -f -- "$f" ;;
      *) nota "not deleting $f: it is outside the install folders" ;;
    esac
  done <"$lista"
  rm -f -- "$lista"
  rmdir -- "$libdir" 2>/dev/null || true
  refrescar_iconos
  nota "Axolot was removed from $prefijo"
}

if [ -n "$desinstalar" ]; then
  # Installed as a Nix package (NixOS): nix removes it, not instalar.sh's list.
  if [ ! -f "$lista" ] && [ -z "$todos" ] && hay nix-env && nix-env -q 2>/dev/null | grep -q '^axolot-'; then
    if [ -n "$simular" ]; then
      nota "would remove the Nix package with: nix-env -e axolot"
    else
      nix-env -e axolot || falla "nix-env could not remove Axolot"
      nota "Axolot was removed from your Nix profile"
      nota "your settings, consoles and recordings stay in $(datos_usuario)"
    fi
    exit 0
  fi
  if [ -n "$todos" ] && ! soy_root && [ -z "$simular" ]; then
    if [ -z "$yo" ]; then
      # Through a pipe there is no file to run with sudo: a copy is saved.
      falla "to uninstall for all users, save the script first: curl -fsSLO <URL>/instalar.sh && sh instalar.sh --uninstall --all-users"
    fi
    set -- --desinstalar --todos --prefijo "$prefijo"
    con_sudo "$@"
  else
    quitar
  fi
  [ -z "$simular" ] || exit 0
  if [ -n "$borrar_datos" ] && [ -z "$como_root" ]; then
    d=$(datos_usuario)
    case $d in
      /*/axolot) ;;
      *) falla "unexpected data folder: $d" ;;
    esac
    if [ -d "$d" ]; then
      rm -rf -- "$d"
      nota "deleted your settings, consoles and recordings ($d)"
    fi
  elif [ -z "$como_root" ]; then
    nota "your settings, consoles and recordings stay in $(datos_usuario)"
  fi
  exit 0
fi

# ---- From a link -------------------------------------------------------------------------------
# The options that still apply in the second half (the downloaded instalar.sh).
opciones_que_siguen() {
  set --
  [ -z "$todos" ] || set -- "$@" --todos
  [ -z "$prefijo_dado" ] || set -- "$@" --prefijo "$prefijo_dado"
  [ -z "$sin_sysctl" ] || set -- "$@" --sin-sysctl
  [ -z "$dependencias" ] || set -- "$@" --dependencias
  [ -z "$si" ] || set -- "$@" --si
  [ -z "$simular" ] || set -- "$@" --simular
  # One per line: paths may contain spaces.
  for o in "$@"; do printf '%s\n' "$o"; done
}

sha256_de() { # file → its SHA-256 in hex
  if hay sha256sum; then
    sha256sum "$1" | cut -d ' ' -f 1
  elif hay shasum; then
    shasum -a 256 "$1" | cut -d ' ' -f 1
  elif hay openssl; then
    openssl dgst -sha256 -r "$1" | cut -d ' ' -f 1
  else
    falla "no tool to check SHA-256 (sha256sum, shasum or openssl): install coreutils"
  fi
}

bajar() { # url destination
  rm -f -- "$2.parte"
  if hay curl; then
    # shellcheck disable=SC2086
    curl -fL --retry 3 --connect-timeout 20 $protos_curl -sS -o "$2.parte" "$1" || return 1
  elif hay wget; then
    # shellcheck disable=SC2086
    wget -q --tries=3 --timeout=20 $protos_wget -O "$2.parte" "$1" || return 1
  else
    falla "curl or wget is needed to download Axolot"
  fi
  mv -f -- "$2.parte" "$2"
}

# The name (second column of SHA256SUMS.txt) ending in $2, if it is Axolot's and has no
# slashes (a name with / is not a release file).
nombre_en_sumas() { # sums suffix
  while read -r x1 n x2; do
    : "$x1" "$x2"
    n=${n#\*}
    case $n in
      */* | *\\* | .*) continue ;;
      axolot-*"$2")
        printf '%s\n' "$n"
        return 0
        ;;
    esac
  done <"$1"
  return 1
}
huella_en_sumas() { # sums name
  while read -r h n x2; do
    : "$x2"
    if [ "${n#\*}" = "$2" ]; then
      printf '%s\n' "$h" | tr 'A-F' 'a-f'
      return 0
    fi
  done <"$1"
  return 1
}

# Does the prebuilt binary run on this system? (new enough glibc and the same x86-64/arm64
# architecture). A missing library does not count: installing packages fixes that.
corre_aqui() { # binary
  hay ldd || return 1
  salida=$(ldd "$1" 2>&1) || return 1
  case $salida in
    *"not a dynamic executable"* | *"version \`GLIBC_"* | *"version \`GLIBCXX_"* | *"Exec format error"* | *"No such file"*) return 1 ;;
  esac
  return 0
}

# Does SHA256SUMS.txt list anything for Linux (a build or the source)?
trae_linux() {
  grep -q -e '-linux-[A-Za-z0-9_]*\.tar\.gz' -e '-fuente\.tar\.gz' "$1" 2>/dev/null
}

desde_enlace() {
  base=${desde:-${AXOLOT_URL:-$URL_BASE}}
  # With the default address the pre-releases can be searched; with --desde or AXOLOT_URL
  # that folder rules and nothing else is checked.
  api='' descargas=''
  if [ -z "$desde" ] && [ -z "${AXOLOT_URL:-}" ]; then
    api=$URL_API
    descargas=$URL_DESCARGAS
  elif [ -z "$desde" ] && [ "${AXOLOT_PRUEBA_HTTP:-}" = 1 ] && [ -n "${AXOLOT_PRUEBA_API:-}" ]; then
    # Tests only: a release list served on the machine itself.
    api=$AXOLOT_PRUEBA_API
    descargas=${api%/*}/
  fi
  while [ "${base%/}" != "$base" ]; do base=${base%/}; done
  protos_curl="--proto =https --proto-redir =https --tlsv1.2"
  protos_wget="--https-only"
  case $base in
    https://*) ;;
    http://*)
      # Tests only (a server on the machine itself): without HTTPS anyone on the network
      # could change what gets downloaded.
      [ "${AXOLOT_PRUEBA_HTTP:-}" = 1 ] || falla "only https:// addresses are downloaded: $base"
      aviso "AXOLOT_PRUEBA_HTTP=1: downloading over plain HTTP, only for tests"
      protos_curl="--proto =http,https"
      protos_wget=""
      ;;
    *) falla "--from needs an https:// address: $base" ;;
  esac
  trabajo=$(carpeta_trabajo)
  case $trabajo in
    /*/axolot-instalar) ;;
    *) falla "unexpected work folder: $trabajo" ;;
  esac
  arq=$(uname -m)
  if [ -n "$simular" ]; then
    nota "would download $base/SHA256SUMS.txt"
    [ -z "$api" ] || nota "if that release has nothing for Linux, would look for the newest one that does (test releases too) in $api"
    nota "would then download and check the build for linux-$arq if that release has one and it runs here, or else the source (axolot-<version>-fuente.tar.gz) to build it"
    nota "would unpack it in $trabajo and run its instalar.sh with: $(opciones_que_siguen | tr '\n' ' ')"
    exit 0
  fi
  hay tar || falla "tar is needed to unpack Axolot"
  hay gzip || falla "gzip is needed to unpack Axolot"
  mkdir -p -- "$trabajo/descargas"
  chmod 700 "$trabajo" 2>/dev/null || true
  sumas=$trabajo/descargas/SHA256SUMS.txt
  nota "looking for the latest Axolot in $base"
  rm -f -- "$sumas"
  if bajar "$base/SHA256SUMS.txt" "$sumas" 2>/dev/null && { [ -z "$api" ] || trae_linux "$sumas"; }; then
    :
  elif [ -n "$api" ]; then
    # The latest stable has nothing for Linux (or there is none): take the newest that does,
    # even a pre-release. The list goes from newest to oldest.
    nota "no stable release with a Linux build yet: looking at the test releases"
    lista_versiones=$trabajo/descargas/versiones.json
    bajar "$api" "$lista_versiones" ||
      falla "could not get the list of releases from $api (no connection, or too many requests: try again later)"
    encontrada=
    for u in $(tr ',' '\n' <"$lista_versiones" |
      sed -n 's/.*"browser_download_url"[[:space:]]*:[[:space:]]*"\([^"]*\/SHA256SUMS\.txt\)".*/\1/p'); do
      case $u in
        "$descargas"*) ;;
        *) continue ;;
      esac
      case $u in
        *[!A-Za-z0-9:/._+~-]*) continue ;;
      esac
      bajar "$u" "$sumas" 2>/dev/null || continue
      if trae_linux "$sumas"; then
        base=${u%/SHA256SUMS.txt}
        encontrada=1
        break
      fi
    done
    rm -f -- "$lista_versiones"
    [ -n "$encontrada" ] || falla "no published release of Axolot has a Linux build or the source yet"
    nota "using $base"
  else
    falla "could not download $base/SHA256SUMS.txt (no connection, or nothing is published there yet)"
  fi

  # Downloads $1 (a name from SHA256SUMS.txt), checks it and unpacks it into $trabajo/$2.
  # Leaves in $carpeta the top folder of what was unpacked.
  traer() {
    archivo=$trabajo/descargas/$1
    esperada=$(huella_en_sumas "$sumas" "$1") || falla "SHA256SUMS.txt does not list $1"
    [ "${#esperada}" -eq 64 ] || falla "SHA256SUMS.txt has no SHA-256 for $1"
    # What was already downloaded is reused if it is exactly what was published.
    if [ ! -f "$archivo" ] || [ "$(sha256_de "$archivo")" != "$esperada" ]; then
      nota "downloading $1"
      bajar "$base/$1" "$archivo" || falla "could not download $base/$1"
    fi
    if [ "$(sha256_de "$archivo")" != "$esperada" ]; then
      rm -f -- "$archivo"
      falla "$1 does not match its SHA-256 in SHA256SUMS.txt: nothing was installed"
    fi
    rm -rf -- "${trabajo:?}/$2.nuevo"
    mkdir -p -- "$trabajo/$2.nuevo"
    gzip -dc "$archivo" | tar -xf - -C "$trabajo/$2.nuevo" || falla "could not unpack $1"
    rm -rf -- "${trabajo:?}/$2"
    mv -- "$trabajo/$2.nuevo" "$trabajo/$2"
    carpeta=
    for d in "$trabajo/$2"/*/; do
      [ -z "$carpeta" ] || falla "$1 has more than one top folder"
      carpeta=${d%/}
    done
    [ -n "$carpeta" ] || falla "$1 is empty"
    # Downloads of earlier releases are no longer needed.
    for viejo in "$trabajo/descargas"/axolot-*"$3"; do
      [ "$viejo" = "$archivo" ] || rm -f -- "$viejo"
    done
  }

  siguiente=
  if [ -z "$compilar" ]; then
    if es_nixos; then
      nota "NixOS: a ready-made build does not find its libraries here, so Axolot is built from the source"
    elif es_musl; then
      nota "this system uses musl instead of glibc: the ready-made build does not run here, so Axolot is built from the source"
    elif listo_nombre=$(nombre_en_sumas "$sumas" "-linux-$arq.tar.gz"); then
      traer "$listo_nombre" listo "-linux-$arq.tar.gz"
      if [ -x "$carpeta/axolot" ] && [ -f "$carpeta/instalar.sh" ] && corre_aqui "$carpeta/axolot"; then
        siguiente=$carpeta/instalar.sh
      else
        nota "the ready-made build needs a newer system than this one: building from the source instead"
      fi
    else
      nota "that release has no ready-made build for linux-$arq: building from the source"
    fi
  fi
  if [ -z "$siguiente" ]; then
    fuente_nombre=$(nombre_en_sumas "$sumas" "-fuente.tar.gz") ||
      falla "SHA256SUMS.txt lists neither a build for linux-$arq nor the source (axolot-<version>-fuente.tar.gz)"
    traer "$fuente_nombre" fuente "-fuente.tar.gz"
    siguiente=$carpeta/packaging/linux/instalar.sh
    [ -f "$siguiente" ] || falla "$fuente_nombre has no packaging/linux/instalar.sh"
    # The build stays outside the downloaded source: next time it only rebuilds what changed.
    CARGO_TARGET_DIR=$trabajo/target
    export CARGO_TARGET_DIR
  fi
  opciones_que_siguen >"$trabajo/opciones.txt"
  set -- --por-enlace
  while IFS= read -r o; do set -- "$@" "$o"; done <"$trabajo/opciones.txt"
  rm -f -- "$trabajo/opciones.txt"
  exec sh "$siguiente" "$@"
}

# Nothing local to install (through a pipe, or the loose script), or with --desde: download.
if [ -z "$como_root" ] && [ -z "$binario" ]; then
  local_hay=
  if [ -n "$aqui" ]; then
    if [ -x "$aqui/axolot" ] && [ -f "$aqui/axolot" ]; then local_hay=1; fi
    if [ -n "$raiz" ] && [ -f "$raiz/crates/chiaki-app/Cargo.toml" ]; then local_hay=1; fi
  fi
  if [ -n "$desde" ] || [ -z "$local_hay" ]; then
    if soy_root && [ -n "${SUDO_USER:-}" ]; then
      falla "run it without sudo: it downloads and builds as your user and asks for sudo only to copy"
    fi
    desde_enlace
  fi
fi

# Warns about the libraries the installed Axolot does not find on this system, with the
# distro package that provides them.
revisar_bibliotecas() {
cache=$(ldconfig_p)
faltan=
for so in libvulkan.so.1 libwayland-client.so.0 libopus.so.0 libva.so.2 libva-drm.so.2 \
  libavcodec.so.61 libavutil.so.59 libswscale.so.8; do
  [ -e "$libdir/$so" ] && continue
  printf '%s\n' "$cache" | grep -q "^[[:space:]]*$so " && continue
  faltan="$faltan $so"
done
if hay ldd; then
  for so in $(ldd "$bindir/axolot" 2>/dev/null | sed -n 's/^[[:space:]]*\([^[:space:]]*\) => not found.*/\1/p'); do
    case " $faltan " in
      *" $so "*) ;;
      *) faltan="$faltan $so" ;;
    esac
  done
fi
if [ -n "$faltan" ]; then
  familia=$(familia_distro)
  paquetes='' cmd=''
  for so in $faltan; do
    case $familia in
      *" debian "* | *" ubuntu "*)
        case $so in
          libvulkan.so.1) p=libvulkan1 ;; libwayland-client.so.0) p=libwayland-client0 ;;
          libopus.so.0) p=libopus0 ;; libva.so.2) p=libva2 ;; libva-drm.so.2) p=libva-drm2 ;;
          libavcodec.so.61) p=libavcodec61 ;; libavutil.so.59) p=libavutil59 ;;
          libswscale.so.8) p=libswscale8 ;; libxkbcommon.so.0) p=libxkbcommon0 ;;
          libxkbcommon-x11.so.0) p=libxkbcommon-x11-0 ;; libasound.so.2) p=libasound2t64 ;;
          *) p= ;;
        esac
        cmd="sudo apt install" ;;
      *" fedora "*)
        case $so in
          libvulkan.so.1) p=vulkan-loader ;; libwayland-client.so.0) p=libwayland-client ;;
          libopus.so.0) p=opus ;; libva.so.2 | libva-drm.so.2) p=libva ;;
          libxkbcommon.so.0) p=libxkbcommon ;; libxkbcommon-x11.so.0) p=libxkbcommon-x11 ;;
          libasound.so.2) p=alsa-lib ;; *) p= ;;
        esac
        cmd="sudo dnf install"
        # On an image-based system, system packages are added with rpm-ostree.
        if es_de_imagen; then cmd="rpm-ostree install"; fi
        ;;
      *" arch "*)
        case $so in
          libvulkan.so.1) p=vulkan-icd-loader ;; libwayland-client.so.0) p=wayland ;;
          libopus.so.0) p=opus ;; libva.so.2 | libva-drm.so.2) p=libva ;;
          libxkbcommon.so.0) p=libxkbcommon ;; libxkbcommon-x11.so.0) p=libxkbcommon-x11 ;;
          libasound.so.2) p=alsa-lib ;; *) p= ;;
        esac
        cmd="sudo pacman -S" ;;
      *" suse "* | *" opensuse "*)
        case $so in
          libvulkan.so.1) p=libvulkan1 ;; libwayland-client.so.0) p=libwayland-client0 ;;
          libopus.so.0) p=libopus0 ;; libva.so.2) p=libva2 ;; libva-drm.so.2) p=libva-drm2 ;;
          libxkbcommon.so.0) p=libxkbcommon0 ;; libxkbcommon-x11.so.0) p=libxkbcommon-x11-0 ;;
          libasound.so.2) p=libasound2 ;; *) p= ;;
        esac
        cmd="sudo zypper install" ;;
      *) p='' cmd='' ;;
    esac
    [ -n "$p" ] || continue
    case " $paquetes " in
      *" $p "*) ;;
      *) paquetes=${paquetes:+$paquetes }$p ;;
    esac
  done
  aviso "missing libraries Axolot needs:$faltan"
  [ -z "$paquetes" ] || [ -z "$cmd" ] || nota "install them with: $cmd $paquetes"
  case $faltan in
    *libavcodec*) nota "or bundle FFmpeg 7.1: run this from the repository without --binary (it builds it), or give --ffmpeg DIR" ;;
  esac
fi
}

# ---- Where it comes from -----------------------------------------------------------------------
version=
if [ -n "$aqui" ] && [ -f "$aqui/VERSION" ]; then
  version=$(head -n 1 "$aqui/VERSION")
elif [ -n "$raiz" ] && [ -f "$raiz/Cargo.toml" ]; then
  version=$(sed -n 's/^version = "\(.*\)"[[:space:]]*$/\1/p' "$raiz/Cargo.toml" | tr -d '\r' | head -n 1)
fi

hay_ffmpeg_71() {
  cache=$(ldconfig_p)
  for so in libavcodec.so.61 libavutil.so.59 libswscale.so.8; do
    printf '%s\n' "$cache" | grep -q "^[[:space:]]*$so " || return 1
  done
}

# What is missing to build (empty: nothing). A quick check, so sudo is not asked for needlessly.
falta_para_compilar() {
  f=
  for c in cc c++ clang cmake make pkg-config nasm curl tar xz; do
    hay "$c" || f="$f $c"
  done
  if hay pkg-config; then
    for m in alsa fontconfig freetype2 wayland-client xcb x11-xcb xkbcommon xkbcommon-x11 \
      openssl libzstd vulkan libudev libva libdrm; do
      pkg-config --exists "$m" 2>/dev/null || f="$f $m"
    done
  fi
  printf '%s' "$f"
}

instalar_dependencias() { # with sudo if needed
  if soy_root; then
    sh "$aqui/deps.sh"
  else
    hay sudo || falla "installing the build dependencies needs root, and sudo is not installed: as root run sh $aqui/deps.sh"
    sudo -- sh "$aqui/deps.sh"
  fi
}

if [ -z "$binario" ] && [ -n "$aqui" ] && [ -x "$aqui/axolot" ] && [ -f "$aqui/axolot" ]; then
  binario=$aqui/axolot
  [ -n "$ffmpeg" ] || [ ! -d "$aqui/lib" ] || ffmpeg=$aqui/lib
fi
se_compila=
if [ -z "$binario" ]; then
  [ -z "$como_root" ] || falla "internal: no --binary for the root step"
  { [ -n "$raiz" ] && [ -f "$raiz/crates/chiaki-app/Cargo.toml" ]; } ||
    falla "no axolot to install: give --binary PATH, or run this from the Axolot repository"
  if soy_root && [ -n "${SUDO_USER:-}" ]; then
    falla "run it without sudo: it builds as your user and asks for sudo only to copy"
  fi
  se_compila=1
  objetivo=${CARGO_TARGET_DIR:-target}
  case $objetivo in
    /*) ;;
    *) objetivo=$raiz/$objetivo ;;
  esac
fi

if [ -n "$simular" ]; then
  if [ -n "$todos" ]; then nota "would install Axolot ${version:+$version }for all users in $prefijo (asking sudo to copy)"; else nota "would install Axolot ${version:+$version }for $(id -un) in $prefijo"; fi
  if [ -n "$se_compila" ]; then
    f=$(falta_para_compilar)
    if [ -n "$f" ]; then
      nota "missing to build:$f"
      nota "would install them with: $(sh "$aqui/deps.sh" --mostrar 2>/dev/null || echo "(distribution not recognized: see packaging/linux/deps.sh)")"
    fi
    hay cargo || [ -x "$HOME/.cargo/bin/cargo" ] || nota "would install Rust for your user with rustup (https://rustup.rs)"
    nota "would build it with cargo in $objetivo"
    hay_ffmpeg_71 || nota "would build the small FFmpeg 7.1 that Axolot takes along (this distribution has none)"
  else
    nota "would install the executable $binario${ffmpeg:+ with the FFmpeg in $ffmpeg}"
  fi
  nota "would write: $bindir/axolot, $libdir/, $entrada, $icono, $metainfo"
  [ -z "$todos" ] || [ -n "$sin_sysctl" ] || nota "would write $conf_sysctl and $regla_udev"
  exit 0
fi

if [ -n "$se_compila" ]; then
  if es_nixos && [ -z "${IN_NIX_SHELL:-}" ]; then
    # On NixOS there is no /usr/lib: what is built "by hand" does not find Vulkan, Wayland or
    # FFmpeg. The Nix package (packaging/linux/nix) is installed instead, with them linked in.
    nota "this is NixOS: Axolot is installed as a Nix package (built here with nix), not in $prefijo"
    [ -z "$todos" ] || aviso "--all-users does not apply on NixOS: add the package to your configuration instead (see flake.nix)"
    if [ -n "$por_enlace" ] && hay nix-env; then
      confirmar "Build and install it for your user with: nix-env -if $raiz/packaging/linux/nix ?" ||
        falla "nothing was installed"
      nix-env -if "$raiz/packaging/linux/nix" || falla "the Nix build failed"
      listo "Axolot ${version:+$version }installed in your Nix profile"
      nota "to update Axolot later, run the same command again; to remove it: nix-env -e axolot"
      exit 0
    fi
    nota "build and install it (it also goes to the app menu):"
    nota "  nix-env -if $raiz/packaging/linux/nix"
    nota "or, with flakes:  nix profile install $raiz"
    nota "to update, get the new source and run the same command; to remove: nix-env -e axolot"
    exit 3
  fi
  if es_de_imagen; then
    # Fedora Atomic, Bazzite and the like: it is built inside a container (toolbox or
    # distrobox, which share your home folder) and installed outside, in ~/.local.
    f=$(falta_para_compilar)
    if [ -n "$f" ]; then
      contenedor=axolot-compilar
      if hay toolbox; then
        con=toolbox
      elif hay distrobox; then
        con=distrobox
      else
        falla "this is an image-based system (rpm-ostree) and the build tools are missing ($f): install toolbox or distrobox, or build Axolot in a container"
      fi
      nota "this is an image-based system: the build tools go in a $con container, not in the system"
      confirmar "Build Axolot inside the $con container '$contenedor' (created if missing)?" ||
        falla "nothing was installed"
      set -- --dependencias
      [ -z "$si" ] || set -- "$@" --si
      [ -z "$por_enlace" ] || set -- "$@" --por-enlace
      [ -z "$todos" ] || aviso "--all-users is not possible from inside the container: installing for your user"
      [ -z "$prefijo_dado" ] || set -- "$@" --prefijo "$prefijo_dado"
      if [ "$con" = toolbox ]; then
        toolbox list --containers 2>/dev/null | grep -q "[[:space:]]${contenedor}[[:space:]]" ||
          toolbox create -y "$contenedor" || falla "could not create the toolbox container"
        toolbox run -c "$contenedor" env "CARGO_TARGET_DIR=$objetivo" sh "$yo" "$@" || exit $?
      else
        distrobox list 2>/dev/null | grep -q "[[:space:]]${contenedor}[[:space:]]" ||
          distrobox create --yes --name "$contenedor" --image registry.fedoraproject.org/fedora-toolbox:latest ||
          falla "could not create the distrobox container"
        distrobox enter "$contenedor" -- env "CARGO_TARGET_DIR=$objetivo" sh "$yo" "$@" || exit $?
      fi
      # It was built inside the container but runs outside: the libraries are checked here.
      revisar_bibliotecas
      exit 0
    fi
  fi
  if [ -n "$dependencias" ]; then
    instalar_dependencias
  elif [ -n "$por_enlace" ]; then
    f=$(falta_para_compilar)
    if [ -n "$f" ]; then
      nota "$(nombre_distro): missing to build Axolot:$f"
      orden=$(sh "$aqui/deps.sh" --mostrar 2>/dev/null) ||
        falla "this distribution is not known to deps.sh: install the packages for$f and run this again"
      confirmar "Install them with: sudo $orden ?" || falla "nothing was installed"
      instalar_dependencias
    fi
  fi
  cargo=$(command -v cargo 2>/dev/null) || cargo=$HOME/.cargo/bin/cargo
  if [ ! -x "$cargo" ]; then
    [ -n "$por_enlace" ] || falla "Rust is not installed: get it from https://rustup.rs and run this again"
    confirmar "Rust is not installed. Install it for your user with rustup (https://rustup.rs)?" ||
      falla "nothing was installed"
    hay curl || falla "curl is needed to install Rust"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs |
      sh -s -- -y --profile minimal --default-toolchain none >/dev/null ||
      falla "could not install Rust"
    cargo=$HOME/.cargo/bin/cargo
    PATH=$HOME/.cargo/bin:$PATH
    export PATH
  fi
  nota "building Axolot ${version:+$version }(release); the first time takes a while"
  (cd "$raiz" && "$cargo" build --release --locked -p chiaki-app --bin axolot) ||
    falla "the build failed; the build dependencies are installed with: sudo sh $aqui/deps.sh"
  binario=$objetivo/release/axolot
  if [ -z "$ffmpeg" ] && ! hay_ffmpeg_71; then
    nota "this distribution has no FFmpeg 7.1: building the small one Axolot takes along"
    rm -rf "$objetivo/ffmpeg-instalar"
    sh "$aqui/ffmpeg.sh" "$objetivo/ffmpeg-src" /usr "$objetivo/ffmpeg-instalar" >/dev/null ||
      falla "building FFmpeg failed (it needs nasm and the headers from deps.sh)"
    ffmpeg=$objetivo/ffmpeg-instalar/usr/lib/axolot
  fi
fi
{ [ -f "$binario" ] && [ -x "$binario" ]; } || falla "$binario is not an executable"
binario=$(absoluta "$binario")
if [ -n "$ffmpeg" ]; then
  [ -d "$ffmpeg" ] || falla "--ffmpeg $ffmpeg is not a folder"
  ffmpeg=$(absoluta "$ffmpeg")
fi

# ---- For everyone: what follows, with sudo ---------------------------------------------------
if [ -n "$todos" ] && ! soy_root; then
  set -- --todos --prefijo "$prefijo" --binario "$binario"
  [ -z "$ffmpeg" ] || set -- "$@" --ffmpeg "$ffmpeg"
  [ -z "$sin_sysctl" ] || set -- "$@" --sin-sysctl
  con_sudo "$@"
  exit $?
fi

# ---- Copy --------------------------------------------------------------------------------------
fuente() { # the file next to this script (release) or in the repo
  for f in "$@"; do
    if [ -f "$f" ]; then
      printf '%s\n' "$f"
      return 0
    fi
  done
  falla "missing $1"
}
src_entrada=$(fuente "$aqui/$ID_APP.desktop")
src_metainfo=$(fuente "$aqui/$ID_APP.metainfo.xml")
src_icono=$(fuente "$aqui/$ID_APP.png" "$raiz/crates/chiaki-ui/assets/logo.png")
src_sysctl=$(fuente "$aqui/60-axolot.conf")

actualizar=
[ ! -f "$lista" ] || actualizar=1
nuevos=$(mktemp)
trap 'rm -f "$nuevos" "$nuevos.lista"' EXIT

# Copies under a temporary name and renames: if Axolot is open, it keeps the old file.
poner() { # source destination mode
  mkdir -p -- "$(dirname "$2")"
  cp -- "$1" "$2.nuevo.$$"
  chmod "$3" "$2.nuevo.$$"
  mv -f -- "$2.nuevo.$$" "$2"
  printf '%s\n' "$2" >>"$nuevos"
}

poner "$binario" "$bindir/axolot" 755
if [ -n "$ffmpeg" ]; then
  for f in "$ffmpeg"/*.so.*; do
    [ -e "$f" ] || continue
    destino=$libdir/$(basename "$f")
    if [ -L "$f" ]; then
      # Version links (libavcodec.so.61 → libavcodec.so.61.19.101) stay links.
      mkdir -p -- "$libdir"
      ln -sfn -- "$(readlink "$f")" "$destino"
      printf '%s\n' "$destino" >>"$nuevos"
    else
      poner "$f" "$destino" 644
    fi
  done
fi
# The menu entry with the full path: ~/.local/bin is not always in the session's PATH.
# With unusual characters it goes in quotes, with the escapes of the .desktop spec
# (\\ before " ` $ \ inside the quotes, and %% for %).
exec_linea=$bindir/axolot
case $exec_linea in
  *[!A-Za-z0-9/._+-]*)
    exec_linea=\"$(printf '%s' "$exec_linea" | sed -e 's/[\\"`$]/\\\\&/g' -e 's/%/%%/g')\"
    ;;
esac
exec_linea=Exec=$exec_linea
# If the menu entries folder did not exist, the desktop session already running does not
# watch it yet (seen on Cinnamon): Axolot appears in the menu, with its icon, at the next login.
menu_nuevo=''
[ -d "$(dirname "$entrada")" ] || menu_nuevo=1
mkdir -p -- "$(dirname "$entrada")"
while IFS= read -r l || [ -n "$l" ]; do
  case $l in
    Exec=*) printf '%s\n' "$exec_linea" ;;
    *) printf '%s\n' "$l" ;;
  esac
done <"$src_entrada" >"$entrada.nuevo.$$"
chmod 644 "$entrada.nuevo.$$"
mv -f -- "$entrada.nuevo.$$" "$entrada"
printf '%s\n' "$entrada" >>"$nuevos"
poner "$src_icono" "$icono" 644
poner "$src_metainfo" "$metainfo" 644
if [ -n "$todos" ] && [ -z "$sin_sysctl" ]; then
  poner "$src_sysctl" "$conf_sysctl" 644
  if hay sysctl; then s=sysctl; else s=/sbin/sysctl; fi
  "$s" -q -p "$conf_sysctl" >/dev/null 2>&1 ||
    nota "could not apply $conf_sysctl now; it applies on the next boot"
  # PlayStation controllers through hidraw (touchpad, gyroscope, triggers) without root.
  if [ -d /etc/udev/rules.d ] && [ -f "$aqui/70-axolot.rules" ]; then
    poner "$aqui/70-axolot.rules" "$regla_udev" 644
    if hay udevadm; then
      udevadm control --reload >/dev/null 2>&1 || true
      udevadm trigger --subsystem-match=hidraw >/dev/null 2>&1 || true
    fi
  fi
fi

# What the previous version had and this one no longer does.
if [ -n "$actualizar" ]; then
  while IFS= read -r f; do
    case $f in
      '' | '#'*) continue ;;
    esac
    grep -qxF -- "$f" "$nuevos" && continue
    case $f in
      "$prefijo"/* | "$datos"/* | "$conf_sysctl" | "$regla_udev") rm -f -- "$f" ;;
    esac
  done <"$lista"
fi
# The firewall: never changed without an explicit yes. A rule added by an earlier run stays
# recorded, so --uninstall can take it back.
red_ufw=$(regla_ufw_anotada "$lista")
aviso_cortafuegos=''
if ufw_activo && [ -z "$red_ufw" ] && ! ufw_ya_deja; then
  red=$(red_local)
  orden_ufw="ufw allow proto udp from ${red:-<your network, like 192.168.1.0/24>} to any port $PUERTOS_BUSQUEDA"
  if [ -n "$todos" ] && soy_root && hay ufw && [ -n "$red" ] &&
    confirmar_opcional "ufw is active and drops the answers of the consoles when Axolot looks for them. Let UDP $PUERTOS_BUSQUEDA in from your network ($red)?"; then
    # Only a rule this run really added is recorded (and taken back by --uninstall). If ufw
    # says the rule was already there, it belongs to whoever added it.
    if salida_ufw=$(ufw allow proto udp from "$red" to any port "$PUERTOS_BUSQUEDA" comment 'Axolot: console discovery' 2>&1); then
      case $salida_ufw in
        *[Ss]kipping*) nota "ufw already had that rule: left as it was" ;;
        *)
          red_ufw=$red
          nota "ufw now lets UDP $PUERTOS_BUSQUEDA in from $red (--uninstall takes the rule back)"
          ;;
      esac
    else
      aviso_cortafuegos="ufw did not take the rule; add it yourself: sudo $orden_ufw"
    fi
  else
    aviso_cortafuegos="ufw is active: if Axolot finds no console on your network, let its answers in: sudo $orden_ufw"
  fi
elif hay firewall-cmd && firewall-cmd --state >/dev/null 2>&1; then
  aviso_cortafuegos="firewalld is running: if Axolot finds no console on your network, let its answers in: sudo firewall-cmd --permanent --add-port=9303-9319/udp && sudo firewall-cmd --reload"
fi
if [ -n "$todos" ]; then para='all users'; else para=$(id -un); fi
{
  printf '# Axolot %s, installed by instalar.sh for %s\n' "${version:-?}" "$para"
  [ -z "$red_ufw" ] || printf '# firewall: ufw %s\n' "$red_ufw"
  cat "$nuevos"
} >"$nuevos.lista"
mkdir -p -- "$libdir"
mv -f -- "$nuevos.lista" "$lista"
chmod 644 "$lista"
refrescar_iconos

if [ -n "$actualizar" ]; then
  listo "Axolot ${version:+$version }updated in $prefijo"
else
  listo "Axolot ${version:+$version }installed in $prefijo"
fi

# ---- What it still needs to start, and other copies --------------------------------------------
revisar_bibliotecas
if [ -z "$todos" ]; then
  case ":${PATH:-}:" in
    *":$bindir:"*) ;;
    *) nota "$bindir is not in your PATH: open Axolot from the app menu, or add that folder to PATH" ;;
  esac
fi
[ -z "$aviso_cortafuegos" ] || nota "$aviso_cortafuegos"
if [ -n "$menu_nuevo" ]; then
  nota "the app menu folder is new: if Axolot is not in the menu yet, log out and in again"
fi
otro=$(command -v axolot 2>/dev/null) || otro=
if [ -n "$otro" ] && [ "$otro" != "$bindir/axolot" ]; then
  nota "another axolot comes first in PATH ($otro): that one runs when you type axolot"
fi
if [ -z "$todos" ] && [ -f /usr/local/lib/axolot/instalado.txt ]; then
  nota "Axolot is also installed for all users; the app menu opens your copy"
fi
if hay flatpak && flatpak info "$ID_APP" >/dev/null 2>&1; then
  nota "the Flatpak of Axolot is installed too; it keeps its own settings in ~/.var/app/$ID_APP"
fi
if [ -n "$por_enlace" ]; then
  nota "to update Axolot later, run the same command again; --uninstall removes it"
fi
exit 0

}

principal "$@"
