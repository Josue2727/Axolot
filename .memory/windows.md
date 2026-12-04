# Windows

- **No Visual C++ runtime.** `.cargo/config.toml` builds MSVC targets with `crt-static`, and the
  release checks every `.exe` and `.dll` it ships with `dumpbin /imports`. None of them may ask
  for `VCRUNTIME140.dll`. A clean Windows doesn't have it, and 1.0.0 failed to start there.
- **opus.dll:** opus 1.5.2's `CMakeLists.txt` sets `CMAKE_MSVC_RUNTIME_LIBRARY` itself, so the
  value passed on the command line is overwritten. Build it with `-DOPUS_STATIC_RUNTIME=ON`.
- **Bundled runtime files** (FFmpeg, SDL3, libopus) are downloaded from their official releases
  and checked against a SHA-256 in `release.yml`. x64 uses gyan.dev's FFmpeg 7.1.1 full shared
  build. ARM64 uses BtbN's winarm64 GPL build (FFmpeg 8.1). Their licenses go into `licenses/`
  next to the executable, together with `packaging/windows/licenses/*` (librashader and its
  shader compilers).
- The NVIDIA VFX SDK (RTX Video) is **not** shipped, because of its license: users unpack it
  themselves.
- **Installer:** `axolot-setup.exe` installs for the current user (no administrator) or for
  everyone. `--empaquetar <portable folder> --salida <exe>` builds an installer from a portable
  folder. `--silencioso` installs without a window and doesn't start the app. The installer
  never touches the `data\` folder (settings, clips, accounts) or `whisper\`.
- The `.msi` has a custom action (`axolot-msi-ca`) that reads the Windows display language.
- **Saved secrets** (PSN tokens, console keys, the Microsoft account) are encrypted with DPAPI.
- **Windows on Arm** has its own file names (`axolot-arm64-setup-*`), so the x64 updater never
  picks them. It was built and tested on GitHub's Arm runners only.
