{
  # Axolot for Nix and NixOS (the package is in packaging/linux/nix/paquete.nix):
  #
  #   nix run .                       # build and open
  #   nix profile install .           # install it in your profile
  #   nix develop                     # a shell with what `cargo build` needs
  #
  # In a NixOS configuration (flake): add this repo to `inputs` and
  # `inputs.axolot.packages.x86_64-linux.default` to `environment.systemPackages`.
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
        # What Axolot loads at run time, for `cargo run` inside the shell.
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
