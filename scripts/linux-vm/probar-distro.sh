#!/bin/sh
# Prueba completa de Axolot en una distro recién instalada (una VM de crear-vm.ps1), instalando
# desde un enlace como lo haría cualquiera:
#
#   sh probar-distro.sh <URL> [compilar|listo|ambos]
#
# <URL> es la carpeta que sirve instalar.sh, SHA256SUMS.txt y los .tar.gz de artefactos.sh. En
# las pruebas es el servidor de la PC (http://10.0.2.2:8765 desde el NAT de VirtualBox), por eso
# va con AXOLOT_PRUEBA_HTTP=1.
#
#   compilar  baja el código, instala dependencias y Rust, compila, instala y abre Axolot
#   listo     instala el Axolot ya compilado (si corre en esta distro) y lo abre
#   ambos     primero compilar y después listo, que tiene que quedar como una actualización
#
# Abrir Axolot es humo.sh: en un X11 sin pantalla (Xvfb) con Vulkan por software; no se ve nada
# y no se conecta a ninguna consola. Al final lo desinstala. Escribe una línea RESULTADO por paso.
set -u

url=${1:?URL de la carpeta con instalar.sh}
modo=${2:-ambos}
export AXOLOT_PRUEBA_HTTP=1 AXOLOT_URL="$url"
trabajo=${XDG_CACHE_HOME:-$HOME/.cache}/axolot-instalar
bin=$HOME/.local/bin/axolot
# En NixOS queda en el perfil de Nix.
[ ! -e /etc/NIXOS ] || bin=$HOME/.nix-profile/bin/axolot
PATH=$HOME/.cargo/bin:$PATH

resultado() { printf 'RESULTADO %s: %s\n' "$1" "$2"; }
# shellcheck disable=SC1091
resultado distro "$(. /etc/os-release && echo "${PRETTY_NAME:-$ID}"), kernel $(uname -r), glibc $(ldd --version 2>&1 | head -n 1 | sed 's/.* //')"

instalar() { # opciones de instalar.sh
  curl -fsSL "$url/instalar.sh" | sh -s -- "$@"
}
paso() { # nombre, orden...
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
  # deps.sh --humo y humo.sh salen del código bajado; si solo se bajó el compilado, de <URL>.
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
    # Sistema por imágenes: Xvfb y el Vulkan por software van en el contenedor donde se compiló.
    # Que el instalado encuentra sus bibliotecas fuera del contenedor lo mira el paso «bibliotecas».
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
faltan() { # bibliotecas que el instalado no encuentra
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
