#!/bin/sh
# Instala NixOS en el disco de una VM de prueba, desde el ISO mínimo arrancado en vivo (como
# root: `sudo sh nixos-instalar.sh <clave pública SSH>`). Deja el usuario `axolot` con esa clave,
# sudo sin contraseña, SSH, Vulkan por software y Xvfb (para humo.sh). BIOS, un solo disco.
#
# Cómo llegar hasta aquí sin ventana (docs/LINUX-TESTING.md): la VM arranca del ISO, que entra
# sola como `nixos`; con `VBoxManage controlvm <vm> keyboardputstring` se le teclea la orden que
# baja la clave pública a ~/.ssh/authorized_keys, y lo demás va por SSH.
set -eu

clave=${1:?clave pública SSH (el contenido de id_ed25519.pub)}
disco=${2:-/dev/sda}

parted -s "$disco" -- mklabel msdos mkpart primary ext4 1MiB 100% set 1 boot on
# El kernel tarda un momento en ver la partición nueva.
udevadm settle
i=0
until [ -b "${disco}1" ] || [ "$i" -ge 20 ]; do
  sleep 1
  i=$((i + 1))
done
mkfs.ext4 -q -F -L nixos "${disco}1"
mount "${disco}1" /mnt
nixos-generate-config --root /mnt
cat >/mnt/etc/nixos/configuration.nix <<FIN
{ config, pkgs, ... }:
{
  imports = [ ./hardware-configuration.nix ];
  boot.loader.grub.enable = true;
  boot.loader.grub.device = "$disco";
  networking.hostName = "axolot-linux-nixos";
  services.openssh.enable = true;
  services.openssh.settings.PasswordAuthentication = false;
  users.users.axolot = {
    isNormalUser = true;
    extraGroups = [ "wheel" ];
    openssh.authorizedKeys.keys = [ "$clave" ];
  };
  security.sudo.wheelNeedsPassword = false;
  nix.settings.experimental-features = [ "nix-command" "flakes" ];
  # Mesa con lavapipe (Vulkan por software) en /run/opengl-driver, y Xvfb para la prueba de humo.
  hardware.graphics.enable = true;
  environment.systemPackages = with pkgs; [ curl gnutar gzip xorg.xorgserver dejavu_fonts ];
  fonts.packages = [ pkgs.dejavu_fonts ];
  system.stateVersion = "$(nixos-version | cut -d. -f1-2)";
}
FIN
nixos-install --no-root-passwd
echo "nixos-instalar: done; power off, and the VM boots from the disk"
