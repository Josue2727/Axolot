# Axolot with the system's nixpkgs (no flakes):
#
#   nix-build packaging/linux/nix          # leaves ./result/bin/axolot
#   nix-env -if packaging/linux/nix        # installs it in your profile (and the app menu)
#   nix-env -e axolot                      # removes it
#
# With flakes, the same comes from the flake.nix at the repo root.
{
  pkgs ? import <nixpkgs> { },
}:
pkgs.callPackage ./paquete.nix { }
