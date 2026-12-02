# Axolot con el nixpkgs del sistema (sin flakes):
#
#   nix-build packaging/linux/nix          # deja ./result/bin/axolot
#   nix-env -if packaging/linux/nix        # lo instala en tu perfil (y en el menú de aplicaciones)
#   nix-env -e axolot                      # lo quita
#
# Con flakes, lo mismo sale del flake.nix de la raíz del repo.
{
  pkgs ? import <nixpkgs> { },
}:
pkgs.callPackage ./paquete.nix { }
