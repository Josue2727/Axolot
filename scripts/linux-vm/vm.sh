#!/bin/sh
# Helpers for the Linux test VMs (created with crear-vm.ps1), from Git Bash on Windows:
#
#   scripts/linux-vm/vm.sh <port> ssh [command...]   # a command (or a session) in the VM
#   scripts/linux-vm/vm.sh <port> copiar             # copies this working tree to ~/axolot
#   scripts/linux-vm/vm.sh <port> esperar            # waits until SSH answers
#
# The VM user is `axolot` (AXOLOT_VM_USUARIO changes it) and the key is the one from crear-vm.ps1.
# Each VM's SSH is only reachable from 127.0.0.1.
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
    # Only what is in git (plus uncommitted changes): no target, no downloads.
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
