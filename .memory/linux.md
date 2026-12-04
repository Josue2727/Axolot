# Linux

- **Packages**, on x86_64 and aarch64: tarball plus `instalar.sh`, `.deb`, `.rpm`, Arch
  (`.pkg.tar.zst`), Flatpak, AppImage, and a Nix flake (`flake.nix`, `packaging/linux/nix`).
  `linux-packages.yml` installs and starts each one in a clean container of its distribution.
  The Nix package is built in CI on both architectures.
- **FFmpeg on Linux** is a minimal LGPL build made by `packaging/linux/ffmpeg.sh` (no GPL
  parts). A relative `DESTDIR` is relative to the folder you call it from.
- **Saved secrets** are encrypted with XChaCha20-Poly1305. The key is random and lives in the
  desktop keyring (Secret Service: GNOME Keyring, KWallet, or the Secret portal inside Flatpak).
  `axolot` and `chiaki-cli` turn the keyring on at startup. The library default is no keyring,
  so tests never touch a real one, and `AXOLOT_SIN_LLAVERO=1` turns it off. If the keyring is
  locked or missing, values are kept as they are and nothing is lost.
- **Console discovery and firewalls:** consoles answer from their own port (PS5 UDP 9302,
  PS4 UDP 987) to UDP 9303-9319 on the PC. A firewall that drops incoming packets by default
  hides them; CachyOS enables ufw this way. `instalar.sh` offers an opt-in ufw rule for the
  local network, and never takes over a rule that was already there.
- **Smoke test** (`humo.sh`): it starts the app on Xvfb in CI. On a KDE desktop without Xvfb it
  uses `kwin_wayland --virtual` in a private session: its own D-Bus, HOME and runtime folder, no
  sound server, nothing on the real screen.
- `packaging/linux/probar-en-pc.sh` checks a real PC before a test: GPU decoding (VA-API), which
  FFmpeg will be used, ufw, and the keyring. It doesn't need root.
- **Tested** in virtual machines and containers on many distributions, plus a first run on a
  real PC with CachyOS and KDE (2026-12-02). Details:
  [docs/LINUX-TESTING.md](../docs/LINUX-TESTING.md). Picture upscaling and capture-card HDR are
  Windows only. The capture viewer's retro filters are still Windows only too.
- **CI, openSUSE Tumbleweed:** the container image lags behind its repositories. Run
  `zypper dup --allow-downgrade` before installing, or dependencies conflict (for example
  libsystemd0).
