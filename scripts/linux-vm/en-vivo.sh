#!/bin/sh
# Prepares the live session of a desktop ISO (Linux Mint, which has no cloud image) to test
# Axolot over SSH without installing the distro: formats the VM's empty disk and mounts it as
# the home folder (the build does not fit in memory), installs the SSH server and lets in the
# test VMs' key.
#
# Runs inside the VM, in a terminal of the live session, typed from outside with
# `VBoxManage controlvm <vm> keyboardputstring` (docs/LINUX-TESTING.md):
#
#   wget -qO- http://10.0.2.2:8765/pruebas/en-vivo.sh | sh -s -- http://10.0.2.2:8765
set -eu

url=${1:?URL del servidor de prueba}
usuario=$(id -un)
casa=$HOME
disco=/dev/sda

if ! mountpoint -q "$casa"; then
  sudo umount /mnt/trabajo 2>/dev/null || true
  sudo mkfs.ext4 -q -F -L trabajo "$disco"
  sudo mkdir -p /mnt/trabajo
  sudo mount "$disco" /mnt/trabajo
  sudo cp -a "$casa/." /mnt/trabajo/
  # (mount --move does not work here: the live session's root is a shared mount.)
  sudo umount /mnt/trabajo
  sudo mount "$disco" "$casa"
  sudo chown "$usuario": "$casa"
  # What apt downloads goes to the disk too.
  sudo mkdir -p "$casa/.apt-archivos/partial"
  sudo mount --bind "$casa/.apt-archivos" /var/cache/apt/archives
fi

mkdir -p "$casa/.ssh"
chmod 700 "$casa/.ssh"
wget -qO "$casa/.ssh/authorized_keys" "$url/pruebas/clave.pub"
chmod 600 "$casa/.ssh/authorized_keys"
echo "$usuario ALL=(ALL) NOPASSWD:ALL" | sudo tee /etc/sudoers.d/90-prueba >/dev/null
# The live session has the ISO itself as an apt source, and it has no Release file.
sudo sed -i "/cdrom:/d" /etc/apt/sources.list
sudo rm -f /etc/apt/sources.list.d/*cdrom*
sudo apt-get update -qq
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends openssh-server curl
sudo systemctl start ssh
echo "en-vivo: ready; SSH as $usuario"
