#!/bin/sh
# Full test of Axolot on a freshly installed distro (a VM from crear-vm.ps1), installing
# from a link the way anyone would:
#
#   sh probar-distro.sh <URL> [compilar|listo|ambos]
#
# <URL> is the folder serving instalar.sh, SHA256SUMS.txt and the .tar.gz files from
# artefactos.sh. In tests it is the PC's server (http://10.0.2.2:8765 from VirtualBox's NAT),
# hence AXOLOT_PRUEBA_HTTP=1.
#
#   compilar  downloads the source, installs dependencies and Rust, builds, installs and opens Axolot
#   listo     installs the prebuilt Axolot (if it runs on this distro) and opens it
#   ambos     first compilar and then listo, which must end up as an update
#
# Opening Axolot is humo.sh: in a headless X11 (Xvfb) with a software Vulkan; nothing is shown
# and it connects to no console. At the end it uninstalls it. Writes one RESULTADO line per step.
set -u

url=${1:?URL de la carpeta con instalar.sh}
modo=${2:-ambos}
export AXOLOT_PRUEBA_HTTP=1 AXOLOT_URL="$url"
trabajo=${XDG_CACHE_HOME:-$HOME/.cache}/axolot-instalar
bin=$HOME/.local/bin/axolot
# On NixOS it ends up in the Nix profile.
[ ! -e /etc/NIXOS ] || bin=$HOME/.nix-profile/bin/axolot
PATH=$HOME/.cargo/bin:$PATH

resultado() { printf 'RESULTADO %s: %s\n' "$1" "$2"; }
# shellcheck disable=SC1091
resultado distro "$(. /etc/os-release && echo "${PRETTY_NAME:-$ID}"), kernel $(uname -r), glibc $(ldd --version 2>&1 | head -n 1 | sed 's/.* //')"

instalar() { # instalar.sh options
  curl -fsSL "$url/instalar.sh" | sh -s -- "$@"
}
paso() { # name, command...
  n=$1
  shift
  t0=$(date +%s)
  codigo=0
  "$@" >"/tmp/axolot-prueba-$n.log" 2>&1 || codigo=$?
  if [ "$codigo" -eq 0 ]; then
    resultado "$n" "ok ($(($(date +%s) - t0)) s)"
    return 0
  fi
  resultado "$n" "FALLA (código $codigo, $(($(date +%s) - t0)) s); últimas líneas:"
  tail -n 15 "/tmp/axolot-prueba-$n.log" | sed 's/^/    | /'
  return 1
}
humo() {
  # deps.sh --humo and humo.sh come from the fetched source; from <URL> if only the build was fetched.
  d=
  for c in "$trabajo"/fuente/*/packaging/linux; do
    [ -d "$c" ] && d=$c
  done
  if [ -z "$d" ]; then
    d=/tmp/axolot-prueba-scripts
    mkdir -p "$d"
    for f in deps.sh humo.sh; do curl -fsSL -o "$d/$f" "$url/pruebas/$f" || return 1; done
  fi
  if [ -e /run/ostree-booted ] && [ ! -e /run/.containerenv ] && ! command -v Xvfb >/dev/null 2>&1; then
    # Image-based system: Xvfb and the software Vulkan go in the container where it was built.
    # The "bibliotecas" step checks that the installed copy finds its libraries outside the container.
    toolbox run -c axolot-compilar sudo sh "$d/deps.sh" --humo || return 1
    toolbox run -c axolot-compilar sh "$d/humo.sh" "$bin"
    return
  fi
  if ! command -v Xvfb >/dev/null 2>&1; then
    if [ -e /etc/NIXOS ] || [ -e /run/ostree-booted ]; then
      echo "no Xvfb here and the system packages are not installed with deps.sh"
      return 1
    fi
    sudo sh "$d/deps.sh" --humo || return 1
  fi
  sh "$d/humo.sh" "$bin"
}
faltan() { # libraries the installed copy does not find
  f=$(ldd "$bin" 2>/dev/null | grep 'not found' | tr -s ' \t' ' ' | tr '\n' ';')
  [ -z "$f" ] || { echo "$f"; return 1; }
}

paso simular instalar --simular
case $modo in
  compilar | ambos)
    paso compilar instalar --si --compilar
    grep -E 'missing|not in your PATH|another axolot' /tmp/axolot-prueba-compilar.log | sed 's/^/    | /'
    paso bibliotecas faltan
    paso humo-compilado humo
    ;;
esac
case $modo in
  listo | ambos)
    paso listo instalar --si
    grep -E 'missing|needs a newer system|building from the source|updated|installed in' /tmp/axolot-prueba-listo.log | sed 's/^/    | /'
    paso bibliotecas-listo faltan
    paso humo-listo humo
    ;;
esac
paso repetir instalar --si
paso desinstalar instalar --desinstalar
if [ -e "$bin" ]; then resultado limpio "FALLA: queda $bin"; else resultado limpio ok; fi
df -h "$HOME" | tail -n 1 | sed 's/^/RESULTADO disco: /'
