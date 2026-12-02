#!/bin/sh
# Ayudas para las VMs de prueba de Linux (creadas con crear-vm.ps1), desde Git Bash en Windows:
#
#   scripts/linux-vm/vm.sh <puerto> ssh [orden...]   # una orden (o una sesión) en la VM
#   scripts/linux-vm/vm.sh <puerto> copiar           # copia este árbol de trabajo a ~/axolot
#   scripts/linux-vm/vm.sh <puerto> esperar          # espera a que el SSH responda
#
# El usuario de la VM es `axolot` (AXOLOT_VM_USUARIO lo cambia) y la clave es la de crear-vm.ps1.
# El SSH de cada VM solo se ve desde 127.0.0.1.
set -eu

puerto=${1:?puerto SSH de la VM}
orden=${2:?ssh, copiar o esperar}
shift 2
usuario=${AXOLOT_VM_USUARIO:-axolot}
clave=${AXOLOT_VM_CLAVE:-/c/VMs/axolot-linux-clave/id_ed25519}
raiz=$(cd "$(dirname "$0")/../.." && pwd)

en_vm() {
  ssh -i "$clave" -p "$puerto" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
    -o LogLevel=ERROR -o ConnectTimeout=10 -o ServerAliveInterval=30 "$usuario@127.0.0.1" "$@"
}

case $orden in
  ssh) en_vm "$@" ;;
  esperar)
    i=0
    until en_vm true 2>/dev/null; do
      i=$((i + 1))
      [ "$i" -lt 60 ] || { echo "vm.sh: the VM on port $puerto did not answer" >&2; exit 1; }
      sleep 5
    done
    ;;
  copiar)
    # Solo lo que está en git (más lo cambiado sin confirmar): ni target ni descargas.
    cd "$raiz"
    en_vm 'mkdir -p ~/axolot'
    { git ls-files -z; git ls-files -z --others --exclude-standard; } |
      tar --null -T - -cf - 2>/dev/null | en_vm 'tar -xf - -C ~/axolot'
    ;;
  *)
    echo "vm.sh: unknown command $orden" >&2
    exit 2
    ;;
esac
