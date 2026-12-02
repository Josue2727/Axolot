#!/bin/sh
# Enciende una VM de prueba (sin ventana), corre probar-distro.sh dentro y la apaga. Desde Git
# Bash en Windows, con las VMs de crear-vm.ps1 y el servidor de prueba en 127.0.0.1:
#
#   sh packaging/linux/artefactos.sh /c/VMs/axolot-linux-servir
#   mkdir -p /c/VMs/axolot-linux-servir/pruebas
#   cp packaging/linux/deps.sh packaging/linux/humo.sh scripts/linux-vm/probar-distro.sh \
#     /c/VMs/axolot-linux-servir/pruebas/
#   python -m http.server 8765 --bind 127.0.0.1 -d 'C:\VMs\axolot-linux-servir' &
#   scripts/linux-vm/correr.sh debian13 2222 [compilar|listo|ambos]
#
# Una VM a la vez: con dos encendidas la PC se queda sin memoria. El resultado (las líneas
# RESULTADO) sale por la salida y queda en /c/VMs/axolot-linux-<distro>/resultado.txt.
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
# La prueba sigue aunque se corte el SSH; se espera mirando su registro.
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
