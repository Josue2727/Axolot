# The Axolot package for Nix and NixOS. Used from default.nix (nix-env, nix-build) and from
# the flake.nix at the repo root (nix profile install, nix run).
#
# On NixOS a binary built "by hand" does not find the libraries Axolot loads at run time
# (Vulkan, Wayland, FFmpeg, Opus, SDL3), because there is no /usr/lib: here it is built
# against the nixpkgs ones and the binary is wrapped with the path to those libraries.
{
  lib,
  rustPlatform,
  pkg-config,
  cmake,
  clang,
  makeWrapper,
  alsa-lib,
  fontconfig,
  freetype,
  libdrm,
  libopus,
  libva,
  libxkbcommon,
  openssl,
  sdl3,
  udev,
  vulkan-loader,
  wayland,
  xorg,
  zstd,
  # FFmpeg 7.1: Axolot's loader asks for libavcodec.so.61.
  ffmpeg_7-headless,
}:
let
  raiz = ../../..;
  id = "io.github.Josue2727.Axolot";
  # What gets loaded with dlopen at run time (it is not in the binary's RUNPATH).
  alEjecutar = [
    vulkan-loader
    wayland
    libxkbcommon
    xorg.libX11
    xorg.libxcb
    libopus
    sdl3
    libva
    alsa-lib
    udev
    ffmpeg_7-headless.lib
  ];
in
rustPlatform.buildRustPackage {
  pname = "axolot";
  version = (lib.importTOML (raiz + "/Cargo.toml")).workspace.package.version;

  src = lib.cleanSourceWith {
    src = raiz;
    # Leave out build output and the outputs of the other packagings.
    filter =
      ruta: tipo:
      let
        nombre = baseNameOf ruta;
      in
      !(builtins.elem nombre [
        "target"
        "result"
        "build-flatpak"
        "repo-flatpak"
        ".flatpak-builder"
        ".git"
      ]);
  };

  # gpui lives in the repo (vendor/gpui); everything else comes from crates.io per Cargo.lock.
  cargoLock.lockFile = raiz + "/Cargo.lock";

  cargoBuildFlags = [
    "-p"
    "chiaki-app"
    "--bin"
    "axolot"
  ];
  # The tests run in the Linux CI (they need FFmpeg and a software Vulkan).
  doCheck = false;

  # cmake is only used by the crates that build C (aws-lc-sys); there is no CMakeLists at the root.
  dontUseCmakeConfigure = true;
  # nixpkgs asks for the system AWS-LC; the one bundled with the crate is built instead, as on
  # the other distros.
  preBuild = ''
    unset AWS_LC_SYS_USE_SYSTEM
  '';

  nativeBuildInputs = [
    pkg-config
    cmake
    clang
    makeWrapper
  ];
  buildInputs = [
    alsa-lib
    fontconfig
    freetype
    libdrm
    libva
    libxkbcommon
    openssl
    udev
    vulkan-loader
    wayland
    xorg.libX11
    xorg.libxcb
    zstd
  ];

  postInstall = ''
    install -Dm644 packaging/linux/${id}.desktop $out/share/applications/${id}.desktop
    install -Dm644 packaging/linux/${id}.metainfo.xml $out/share/metainfo/${id}.metainfo.xml
    install -Dm644 crates/chiaki-ui/assets/logo.png $out/share/icons/hicolor/512x512/apps/${id}.png
    install -Dm644 crates/chiaki-ui/assets/fonts/Inter-OFL.txt $out/share/licenses/axolot/inter-license
    install -Dm644 crates/chiaki-ui/assets/fonts/Rubik-OFL.txt $out/share/licenses/axolot/rubik-license
  '';

  postFixup = ''
    wrapProgram $out/bin/axolot \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath alEjecutar}
  '';

  meta = {
    description = "Remote Play for PS5 and PS4, written in Rust";
    homepage = "https://github.com/Josue2727/Axolot";
    license = lib.licenses.agpl3Only;
    mainProgram = "axolot";
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
  };
}
