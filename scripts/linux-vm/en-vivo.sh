#!/bin/sh
# Prepara la sesión en vivo de un ISO de escritorio (Linux Mint, que no tiene imagen cloud) para
# probar Axolot por SSH, sin instalar la distro: formatea el disco vacío de la VM y lo monta como
# carpeta personal (la compilación no cabe en la memoria), instala el servidor SSH y deja entrar
# con la clave de las VMs de prueba.
#
# Se corre dentro de la VM, en una terminal de la sesión en vivo, tecleado desde fuera con
# `VBoxManage controlvm <vm> keyboardputstring` (docs/PRUEBAS-LINUX.md):
#
#   wget -qO- http://10.0.2.2:8765/pruebas/en-vivo.sh | sh -s -- http://10.0.2.2:8765
set -eu

url=${1:?URL del servidor de prueba}
usuario=$(id -un)
casa=$HOME
disco=/dev/sda

sudo mkfs.ext4 -q -F -L trabajo "$disco"
sudo mkdir -p /mnt/trabajo
sudo mount "$disco" /mnt/trabajo
sudo cp -a "$casa/." /mnt/trabajo/
sudo mount --move /mnt/trabajo "$casa"
sudo chown "$usuario": "$casa"
# Lo que apt baja, también al disco.
sudo mkdir -p "$casa/.apt-archivos/partial"
sudo mount --bind "$casa/.apt-archivos" /var/cache/apt/archives

mkdir -p "$casa/.ssh"
chmod 700 "$casa/.ssh"
wget -qO "$casa/.ssh/authorized_keys" "$url/pruebas/clave.pub"
chmod 600 "$casa/.ssh/authorized_keys"
echo "$usuario ALL=(ALL) NOPASSWD:ALL" | sudo tee /etc/sudoers.d/90-prueba >/dev/null
sudo apt-get update -qq
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends openssh-server curl
sudo systemctl start ssh
echo "en-vivo: ready; SSH as $usuario"
