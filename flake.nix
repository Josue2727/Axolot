{
  # Axolot para Nix y NixOS (el paquete está en packaging/linux/nix/paquete.nix):
  #
  #   nix run .                       # compilar y abrir
  #   nix profile install .           # instalarlo en tu perfil
  #   nix develop                     # una shell con lo necesario para `cargo build`
  #
  # En la configuración de NixOS (flake): agrega este repo a `inputs` y
  # `inputs.axolot.packages.x86_64-linux.default` a `environment.systemPackages`.
  description = "Axolot: Remote Play for PS5 and PS4, written in Rust";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      sistema = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${sistema};
      axolot = pkgs.callPackage ./packaging/linux/nix/paquete.nix { };
    in
    {
      packages.${sistema} = {
        default = axolot;
        inherit axolot;
      };
      apps.${sistema}.default = {
        type = "app";
        program = "${axolot}/bin/axolot";
      };
      devShells.${sistema}.default = pkgs.mkShell {
        inputsFrom = [ axolot ];
        packages = [
          pkgs.cargo
          pkgs.rustc
          pkgs.clippy
        ];
        # Lo que Axolot carga al ejecutar, para `cargo run` dentro de la shell.
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
          pkgs.vulkan-loader
          pkgs.wayland
          pkgs.libxkbcommon
          pkgs.xorg.libX11
          pkgs.xorg.libxcb
          pkgs.libopus
          pkgs.sdl3
          pkgs.libva
          pkgs.alsa-lib
          pkgs.udev
          pkgs.ffmpeg_7-headless.lib
        ];
      };
    };
}
