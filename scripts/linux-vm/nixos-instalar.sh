#!/bin/sh
# Installs NixOS on the disk of a test VM, from the minimal ISO booted live (as
# root: `sudo sh nixos-instalar.sh <SSH public key>`). Leaves the user `axolot` with that key,
# passwordless sudo, SSH, a software Vulkan and Xvfb (for humo.sh). BIOS, a single disk.
#
# How to get here without a window (docs/LINUX-TESTING.md): the VM boots from the ISO, which
# logs in by itself as `nixos`; `VBoxManage controlvm <vm> keyboardputstring` types the command
# that downloads the public key to ~/.ssh/authorized_keys, and the rest goes over SSH.
set -eu

clave=${1:?clave pública SSH (el contenido de id_ed25519.pub)}
disco=${2:-/dev/sda}

parted -s "$disco" -- mklabel msdos mkpart primary ext4 1MiB 100% set 1 boot on
# The kernel takes a moment to see the new partition.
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
  # Mesa with lavapipe (software Vulkan) in /run/opengl-driver, and Xvfb for the smoke test.
  hardware.graphics.enable = true;
  environment.systemPackages = with pkgs; [ curl gnutar gzip xorg.xorgserver dejavu_fonts ];
  fonts.packages = [ pkgs.dejavu_fonts ];
  system.stateVersion = "$(nixos-version | cut -d. -f1-2)";
}
FIN
nixos-install --no-root-passwd
echo "nixos-instalar: done; power off, and the VM boots from the disk"
