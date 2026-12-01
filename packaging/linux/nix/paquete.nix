# El paquete de Axolot para Nix y NixOS. Se usa desde default.nix (nix-env, nix-build) y desde
# el flake.nix de la raíz del repo (nix profile install, nix run).
#
# En NixOS un ejecutable compilado «a mano» no encuentra las bibliotecas que Axolot carga al
# ejecutar (Vulkan, Wayland, FFmpeg, Opus, SDL3), porque no hay /usr/lib: aquí se compila con
# las de nixpkgs y el ejecutable queda envuelto con la ruta de esas bibliotecas.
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
  # FFmpeg 7.1: el cargador de Axolot pide libavcodec.so.61.
  ffmpeg_7-headless,
}:
let
  raiz = ../../..;
  id = "io.github.Josue2727.Axolot";
  # Lo que se carga con dlopen al ejecutar (no queda en el RUNPATH del ejecutable).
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
    # Ni compilaciones ni las salidas de los otros empaquetados.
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

  # gpui va dentro del repo (vendor/gpui); todo lo demás sale de crates.io según Cargo.lock.
  cargoLock.lockFile = raiz + "/Cargo.lock";

  cargoBuildFlags = [
    "-p"
    "chiaki-app"
    "--bin"
    "axolot"
  ];
  # Las pruebas corren en el CI de Linux (necesitan FFmpeg y un Vulkan por software).
  doCheck = false;

  # cmake solo lo usan los crates que compilan C (aws-lc-sys), no hay un CMakeLists en la raíz.
  dontUseCmakeConfigure = true;
  # nixpkgs pide el AWS-LC del sistema; se compila el que viene con el crate, como en las
  # demás distros.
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
    platforms = [ "x86_64-linux" ];
  };
}
