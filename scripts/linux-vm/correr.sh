#!/bin/sh
# Boots a test VM (headless), runs probar-distro.sh inside and shuts it down. From Git
# Bash on Windows, with the VMs from crear-vm.ps1 and the test server on 127.0.0.1:
#
#   sh packaging/linux/artefactos.sh /c/VMs/axolot-linux-servir
#   mkdir -p /c/VMs/axolot-linux-servir/pruebas
#   cp packaging/linux/deps.sh packaging/linux/humo.sh scripts/linux-vm/probar-distro.sh \
#     /c/VMs/axolot-linux-servir/pruebas/
#   python -m http.server 8765 --bind 127.0.0.1 -d 'C:\VMs\axolot-linux-servir' &
#   scripts/linux-vm/correr.sh debian13 2222 [compilar|listo|ambos]
#
# One VM at a time: with two running, the PC runs out of memory. The result (the RESULTADO
# lines) goes to the output and is kept in /c/VMs/axolot-linux-<distro>/resultado.txt.
set -eu

distro=${1:?distro (el nombre de crear-vm.ps1)}
puerto=${2:?puerto SSH}
modo=${3:-ambos}
url=${AXOLOT_VM_URL:-http://10.0.2.2:8765}
aqui=$(cd "$(dirname "$0")" && pwd)
vbm='/c/Program Files/Oracle/VirtualBox/VBoxManage.exe'
vm=axolot-linux-$distro
en_vm() { sh "$aqui/vm.sh" "$puerto" ssh "$@" </dev/null; }

if "$vbm" list runningvms | grep -q '"axolot-linux-'; then
  "$vbm" list runningvms | grep -q "\"$vm\"" || {
    echo "correr.sh: another test VM is running; one at a time" >&2
    exit 1
  }
else
  "$vbm" startvm "$vm" --type headless >/dev/null
fi
sh "$aqui/vm.sh" "$puerto" esperar
en_vm "curl -fsS $url/pruebas/probar-distro.sh -o /tmp/p.sh || wget -q -O /tmp/p.sh $url/pruebas/probar-distro.sh"
# The test keeps going even if SSH drops; we wait by watching its log.
en_vm "(setsid nohup sh /tmp/p.sh $url $modo >/tmp/prueba.log 2>&1 &)"
i=0
until en_vm 'grep -q "RESULTADO disco" /tmp/prueba.log' 2>/dev/null; do
  i=$((i + 1))
  [ "$i" -lt 240 ] || break
  sleep 15
done
en_vm 'cat /tmp/prueba.log' | tee "/c/VMs/$vm/resultado.txt"
en_vm 'sudo poweroff' 2>/dev/null || true
i=0
while "$vbm" list runningvms | grep -q "\"$vm\""; do
  i=$((i + 1))
  if [ "$i" -gt 24 ]; then
    "$vbm" controlvm "$vm" poweroff >/dev/null 2>&1 || true
    break
  fi
  sleep 5
done
