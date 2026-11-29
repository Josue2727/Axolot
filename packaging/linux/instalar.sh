#!/bin/sh
# Instala Axolot en Linux sin el paquete de la distro: para tu usuario (en ~/.local, sin
# contraseña) o para todos los usuarios (en /usr/local, con sudo). También lo actualiza y lo
# desinstala.
#
#   packaging/linux/instalar.sh                     # para tu usuario
#   packaging/linux/instalar.sh --todos             # para todos (sudo solo para copiar)
#   packaging/linux/instalar.sh --desinstalar       # quitarlo; tus ajustes se quedan
#   packaging/linux/instalar.sh --desinstalar --borrar-datos
#
# De dónde sale Axolot:
#   - --binario RUTA: un ejecutable ya compilado, con --ffmpeg CARPETA si hay que llevar el
#     FFmpeg 7.1 (la distro no lo trae);
#   - un `axolot` junto a este script (y `lib/` con FFmpeg), si alguien lo arma así;
#   - si no, del repo: lo compila con cargo (perfil release) y, si la distro no trae FFmpeg 7.1,
#     construye el mínimo con ffmpeg.sh. Hace falta Rust (https://rustup.rs) y lo de deps.sh
#     (--dependencias lo instala con sudo). Compila como tu usuario: sudo es solo para copiar.
#
# Qué pone (<prefijo> = ~/.local o /usr/local; <datos> = ~/.local/share o /usr/local/share):
#   <prefijo>/bin/axolot, <prefijo>/lib/axolot/ (el FFmpeg que lleva y instalado.txt, la lista
#   de lo instalado, que usan la actualización y --desinstalar), y en <datos> la entrada del menú
#   de aplicaciones, el ícono y el metainfo. Para todos, además /etc/sysctl.d/60-axolot.conf
#   (deja pedir un búfer de red de 4 MB; ver ese archivo). Los ajustes, consolas y grabaciones de
#   cada usuario están en ~/.local/share/axolot: no se tocan salvo con --borrar-datos.
set -eu

ID_APP=io.github.Josue2727.Axolot
aqui=$(cd "$(dirname "$0")" && pwd)
yo=$aqui/$(basename "$0")
raiz=$(cd "$aqui/../.." 2>/dev/null && pwd) || raiz=

uso() {
  cat <<'FIN'
Usage: instalar.sh [options]

  (no options)       install or update Axolot for your user (~/.local, no password)
  --all-users        install or update it for all users (/usr/local; sudo only to copy)
  --uninstall        remove it (your settings, consoles and recordings stay)
  --delete-data      with --uninstall: also delete your settings, consoles and recordings
  --binary PATH      install this axolot executable instead of building it
  --ffmpeg DIR       bundle the FFmpeg 7.1 libraries in DIR (when the distribution lacks them)
  --prefix DIR       program in DIR/bin and DIR/lib (with --all-users, the menu entry in DIR/share)
  --dependencies     first install the build dependencies (packaging/linux/deps.sh, with sudo)
  --no-sysctl        with --all-users: skip /etc/sysctl.d/60-axolot.conf
  -h, --help         show this help

The same options in Spanish: --todos, --desinstalar, --borrar-datos, --binario, --prefijo,
--dependencias, --sin-sysctl.
FIN
}

falla() {
  echo "instalar.sh: $*" >&2
  exit 1
}
nota() { echo "instalar.sh: $*"; }
soy_root() { [ "$(id -u)" -eq 0 ]; }
absoluta() { # ruta → ruta absoluta (el archivo o la carpeta tiene que existir)
  if [ -d "$1" ]; then (cd "$1" && pwd); else printf '%s/%s\n' "$(cd "$(dirname "$1")" && pwd)" "$(basename "$1")"; fi
}

todos='' desinstalar='' borrar_datos='' binario='' ffmpeg='' prefijo='' dependencias=''
sin_sysctl='' como_root=''
while [ $# -gt 0 ]; do
  case $1 in
    --todos | --all-users) todos=1 ;;
    --desinstalar | --uninstall) desinstalar=1 ;;
    --borrar-datos | --delete-data) borrar_datos=1 ;;
    --binario | --binary | --ffmpeg | --prefijo | --prefix)
      { [ $# -ge 2 ] && [ -n "$2" ]; } || falla "$1 needs a value"
      case $1 in
        --binario | --binary) binario=$2 ;;
        --ffmpeg) ffmpeg=$2 ;;
        *) prefijo=$2 ;;
      esac
      shift
      ;;
    --dependencias | --dependencies) dependencias=1 ;;
    --sin-sysctl | --no-sysctl) sin_sysctl=1 ;;
    # Interna: el paso de copiar para todos, que corre con sudo.
    --como-root) como_root=1 ;;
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
if [ -n "$desinstalar" ] && { [ -n "$binario" ] || [ -n "$ffmpeg" ] || [ -n "$dependencias" ]; }; then
  falla "--uninstall does not take --binary, --ffmpeg or --dependencies"
fi
# Con sudo y sin --todos, todo quedaría en la carpeta personal pero a nombre de root.
if [ -z "$todos" ] && soy_root && [ -n "${SUDO_USER:-}" ]; then
  falla "to install for your user run it without sudo; for all users add --all-users"
fi

# ---- Dónde -----------------------------------------------------------------------------------
if [ -n "$prefijo" ]; then
  case $prefijo in
    /*) ;;
    *) falla "--prefix must be an absolute path" ;;
  esac
  while [ "${prefijo%/}" != "$prefijo" ]; do prefijo=${prefijo%/}; done
  [ -n "$prefijo" ] || falla "--prefix cannot be /"
fi
if [ -n "$todos" ]; then
  prefijo=${prefijo:-/usr/local}
  datos=$prefijo/share
else
  { [ -n "${HOME:-}" ] && [ "$HOME" != / ]; } || falla "HOME is not set"
  prefijo=${prefijo:-$HOME/.local}
  # XDG: una XDG_DATA_HOME relativa no vale.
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

# Los datos de quien corre el script (con sudo, los del usuario que lo pidió no se tocan aquí).
datos_usuario() {
  case ${XDG_DATA_HOME:-} in
    /*) printf '%s/axolot\n' "${XDG_DATA_HOME%/}" ;;
    *) printf '%s/.local/share/axolot\n' "$HOME" ;;
  esac
}

# El mismo script con sudo para lo que es de root (copiar o borrar en /usr/local y /etc).
con_sudo() {
  command -v sudo >/dev/null || falla "for all users this needs root, and sudo is not installed"
  nota "asking sudo for permission to write in $prefijo"
  sudo -- sh "$yo" --como-root "$@"
}

ldconfig_p() {
  if command -v ldconfig >/dev/null 2>&1; then
    ldconfig -p 2>/dev/null || true
  elif [ -x /sbin/ldconfig ]; then
    /sbin/ldconfig -p 2>/dev/null || true
  fi
}

refrescar_iconos() {
  hicolor=$datos/icons/hicolor
  [ -d "$hicolor" ] || return 0
  # Solo se rehace la caché si ya había una (crearla en ~/.local/share/icons haría que GTK no
  # viera los íconos que otras apps pongan después sin rehacerla).
  if [ -f "$hicolor/icon-theme.cache" ] && command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "$hicolor" 2>/dev/null || true
  else
    touch "$hicolor" 2>/dev/null || true
  fi
}

# ---- Desinstalar -----------------------------------------------------------------------------
quitar() {
  if [ ! -f "$lista" ]; then
    if [ -z "$todos" ] && [ -f /usr/local/lib/axolot/instalado.txt ]; then
      falla "Axolot is not installed for your user; it is installed for all users (add --all-users)"
    fi
    falla "Axolot is not installed in $prefijo (there is no $lista)"
  fi
  while IFS= read -r f; do
    case $f in
      '' | '#'*) continue ;;
    esac
    # Nunca se borra nada fuera de lo que instala este script.
    case $f in
      "$prefijo"/* | "$datos"/* | "$conf_sysctl") rm -f -- "$f" ;;
      *) nota "not deleting $f: it is outside the install folders" ;;
    esac
  done <"$lista"
  rm -f -- "$lista"
  rmdir -- "$libdir" 2>/dev/null || true
  refrescar_iconos
  nota "Axolot was removed from $prefijo"
}

if [ -n "$desinstalar" ]; then
  if [ -n "$todos" ] && ! soy_root; then
    set -- --desinstalar --todos --prefijo "$prefijo"
    con_sudo "$@"
  else
    quitar
  fi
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

# ---- De dónde sale -----------------------------------------------------------------------------
version=
if [ -f "$aqui/VERSION" ]; then
  version=$(head -n 1 "$aqui/VERSION")
elif [ -n "$raiz" ] && [ -f "$raiz/Cargo.toml" ]; then
  version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$raiz/Cargo.toml" | head -n 1)
fi

hay_ffmpeg_71() {
  cache=$(ldconfig_p)
  for so in libavcodec.so.61 libavutil.so.59 libswscale.so.8; do
    printf '%s\n' "$cache" | grep -q "^[[:space:]]*$so " || return 1
  done
}

if [ -z "$binario" ] && [ -x "$aqui/axolot" ] && [ -f "$aqui/axolot" ]; then
  binario=$aqui/axolot
  [ -n "$ffmpeg" ] || [ ! -d "$aqui/lib" ] || ffmpeg=$aqui/lib
fi
if [ -z "$binario" ]; then
  [ -z "$como_root" ] || falla "internal: no --binary for the root step"
  { [ -n "$raiz" ] && [ -f "$raiz/crates/chiaki-app/Cargo.toml" ]; } ||
    falla "no axolot to install: give --binary PATH, or run this from the Axolot repository"
  if soy_root && [ -n "${SUDO_USER:-}" ]; then
    falla "run it without sudo: it builds as your user and asks for sudo only to copy"
  fi
  if [ -n "$dependencias" ]; then
    if soy_root; then sh "$aqui/deps.sh"; else
      command -v sudo >/dev/null || falla "--dependencies needs sudo"
      sudo -- sh "$aqui/deps.sh"
    fi
  fi
  cargo=$(command -v cargo 2>/dev/null) || cargo=$HOME/.cargo/bin/cargo
  [ -x "$cargo" ] || falla "Rust is not installed: get it from https://rustup.rs and run this again"
  objetivo=${CARGO_TARGET_DIR:-target}
  case $objetivo in
    /*) ;;
    *) objetivo=$raiz/$objetivo ;;
  esac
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

# ---- Para todos: lo que sigue, con sudo ------------------------------------------------------
if [ -n "$todos" ] && ! soy_root; then
  set -- --todos --prefijo "$prefijo" --binario "$binario"
  [ -z "$ffmpeg" ] || set -- "$@" --ffmpeg "$ffmpeg"
  [ -z "$sin_sysctl" ] || set -- "$@" --sin-sysctl
  con_sudo "$@"
  exit $?
fi

# ---- Copiar ------------------------------------------------------------------------------------
fuente() { # el archivo junto a este script (release) o en el repo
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

# Copia con nombre temporal y renombra: si Axolot está abierto, sigue con el archivo de antes.
poner() { # origen destino permisos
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
      # Los enlaces de versión (libavcodec.so.61 → libavcodec.so.61.19.101) se quedan enlaces.
      mkdir -p -- "$libdir"
      ln -sfn -- "$(readlink "$f")" "$destino"
      printf '%s\n' "$destino" >>"$nuevos"
    else
      poner "$f" "$destino" 644
    fi
  done
fi
# La entrada del menú con la ruta completa: ~/.local/bin no siempre está en el PATH de la sesión.
# Con caracteres raros va entre comillas, con los escapes de la especificación de .desktop
# (\\ antes de " ` $ \ dentro de las comillas, y %% por %).
exec_linea=$bindir/axolot
case $exec_linea in
  *[!A-Za-z0-9/._+-]*)
    exec_linea=\"$(printf '%s' "$exec_linea" | sed -e 's/[\\"`$]/\\\\&/g' -e 's/%/%%/g')\"
    ;;
esac
exec_linea=Exec=$exec_linea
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
  if command -v sysctl >/dev/null 2>&1; then s=sysctl; else s=/sbin/sysctl; fi
  "$s" -q -p "$conf_sysctl" >/dev/null 2>&1 ||
    nota "could not apply $conf_sysctl now; it applies on the next boot"
fi

# Lo que traía la versión anterior y esta ya no.
if [ -n "$actualizar" ]; then
  while IFS= read -r f; do
    case $f in
      '' | '#'*) continue ;;
    esac
    grep -qxF -- "$f" "$nuevos" && continue
    case $f in
      "$prefijo"/* | "$datos"/* | "$conf_sysctl") rm -f -- "$f" ;;
    esac
  done <"$lista"
fi
if [ -n "$todos" ]; then para='all users'; else para=$(id -un); fi
{
  printf '# Axolot %s, installed by instalar.sh for %s\n' "${version:-?}" "$para"
  cat "$nuevos"
} >"$nuevos.lista"
mkdir -p -- "$libdir"
mv -f -- "$nuevos.lista" "$lista"
chmod 644 "$lista"
refrescar_iconos

if [ -n "$actualizar" ]; then
  nota "Axolot ${version:+$version }updated in $prefijo"
else
  nota "Axolot ${version:+$version }installed in $prefijo"
fi

# ---- Lo que falta para que arranque, y otras copias --------------------------------------------
cache=$(ldconfig_p)
faltan=
for so in libvulkan.so.1 libwayland-client.so.0 libopus.so.0 libva.so.2 libva-drm.so.2 \
  libavcodec.so.61 libavutil.so.59 libswscale.so.8; do
  [ -e "$libdir/$so" ] && continue
  printf '%s\n' "$cache" | grep -q "^[[:space:]]*$so " && continue
  faltan="$faltan $so"
done
if command -v ldd >/dev/null 2>&1; then
  for so in $(ldd "$bindir/axolot" 2>/dev/null | sed -n 's/^[[:space:]]*\([^[:space:]]*\) => not found.*/\1/p'); do
    case " $faltan " in
      *" $so "*) ;;
      *) faltan="$faltan $so" ;;
    esac
  done
fi
if [ -n "$faltan" ]; then
  familia=
  # shellcheck disable=SC1091
  [ ! -f /etc/os-release ] || familia=$(. /etc/os-release && echo " ${ID:-} ${ID_LIKE:-} ")
  paquetes='' cmd=''
  for so in $faltan; do
    case $familia in
      *" debian "* | *" ubuntu "*)
        case $so in
          libvulkan.so.1) p=libvulkan1 ;; libwayland-client.so.0) p=libwayland-client0 ;;
          libopus.so.0) p=libopus0 ;; libva.so.2) p=libva2 ;; libva-drm.so.2) p=libva-drm2 ;;
          libavcodec.so.61) p=libavcodec61 ;; libavutil.so.59) p=libavutil59 ;;
          libswscale.so.8) p=libswscale8 ;; *) p= ;;
        esac
        cmd="sudo apt install" ;;
      *" fedora "*)
        case $so in
          libvulkan.so.1) p=vulkan-loader ;; libwayland-client.so.0) p=libwayland-client ;;
          libopus.so.0) p=opus ;; libva.so.2 | libva-drm.so.2) p=libva ;; *) p= ;;
        esac
        cmd="sudo dnf install" ;;
      *" arch "*)
        case $so in
          libvulkan.so.1) p=vulkan-icd-loader ;; libwayland-client.so.0) p=wayland ;;
          libopus.so.0) p=opus ;; libva.so.2 | libva-drm.so.2) p=libva ;; *) p= ;;
        esac
        cmd="sudo pacman -S" ;;
      *) p='' cmd='' ;;
    esac
    [ -n "$p" ] || continue
    case " $paquetes " in
      *" $p "*) ;;
      *) paquetes=${paquetes:+$paquetes }$p ;;
    esac
  done
  nota "missing libraries Axolot needs:$faltan"
  [ -z "$paquetes" ] || [ -z "$cmd" ] || nota "install them with: $cmd $paquetes"
  case $faltan in
    *libavcodec*) nota "or bundle FFmpeg 7.1: run this from the repository without --binary (it builds it), or give --ffmpeg DIR" ;;
  esac
fi
if [ -z "$todos" ]; then
  case ":${PATH:-}:" in
    *":$bindir:"*) ;;
    *) nota "$bindir is not in your PATH: open Axolot from the app menu, or add that folder to PATH" ;;
  esac
fi
otro=$(command -v axolot 2>/dev/null) || otro=
if [ -n "$otro" ] && [ "$otro" != "$bindir/axolot" ]; then
  nota "another axolot comes first in PATH ($otro): that one runs when you type axolot"
fi
if [ -z "$todos" ] && [ -f /usr/local/lib/axolot/instalado.txt ]; then
  nota "Axolot is also installed for all users; the app menu opens your copy"
fi
if command -v flatpak >/dev/null 2>&1 && flatpak info "$ID_APP" >/dev/null 2>&1; then
  nota "the Flatpak of Axolot is installed too; it keeps its own settings in ~/.var/app/$ID_APP"
fi
exit 0
