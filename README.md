<p align="center">
  <img src="docs/marca/banner-1280x640.png" alt="Axolot: Remote Play for PS5, PS4 and Xbox, plus any console via a capture card. Windows, Linux (beta), open source, made in Rust. The axolotl mascot in a propeller cap holds a controller in front of a sunset." width="100%">
</p>

<p align="center">
  <img alt="Version 1.0.3 beta" src="https://img.shields.io/badge/version-1.0.3%20beta-FF4F9A">
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-8B5CF6">
  <img alt="Linux beta" src="https://img.shields.io/badge/Linux-beta-8B5CF6">
  <img alt="Written in Rust" src="https://img.shields.io/badge/Rust-stable-FF9F45">
  <img alt="License AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-22D3EE">
</p>

> [!IMPORTANT]
> **Axolot is free.** Download it only from its [official page](https://github.com/Josue2727/Axolot/releases). If you paid for it, you were scammed.

<p align="center"><b>English</b> · <a href="README.es.md">Español (Latinoamérica)</a> · <a href="https://docs.mjosue.me/">Documentation</a></p>

# Axolot

**Axolot plays your consoles on your PC**, then clips, records and streams them with **OBS**.
It runs on Windows, and on Linux in beta.

| Console | How |
| --- | --- |
| **PS5** and **PS4** | Remote Play, at home or over the internet |
| **Xbox One** and **Xbox Series X\|S** | Xbox Remote Play on your home network (beta) |
| **PS3** | a capture card with the component or AV cable |
| Anything else (Switch, retro…) | a cheap USB HDMI capture card |

It is a hobby project, made for fun, to enjoy our games a little more. It is not a product and
not an official app (see [Disclaimer](#disclaimer)). It was born for one game above all:
**GTA VI** on PS5.

<p align="center">
  <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase.mp4"><img src="docs/video/showcase-en.webp" width="100%" alt="Axolot in 30 seconds: your consoles on your PC, Remote Play at home or over the internet, F9 saves the moment. Click to watch the full video with sound."></a>
</p>

<p align="center"><sub>▶ <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase.mp4"><b>Watch the full video with sound</b></a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-vertical.mp4">Vertical</a> · Other languages: <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-es.mp4">Español</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-pt-BR.mp4">Português (Brasil)</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-fr.mp4">Français</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-de.mp4">Deutsch</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-ja.mp4">日本語</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-zh-CN.mp4">简体中文</a> · <a href="https://github.com/Josue2727/Axolot/releases/tag/video-1.0.3">All the videos</a></sub></p>

<p align="center">
  <a href="https://github.com/Josue2727/Axolot/releases/latest"><img alt="Download for Windows" src="https://img.shields.io/badge/Download-Windows-FF4F9A?style=for-the-badge"></a>
  <a href="#download"><img alt="Install on Linux" src="https://img.shields.io/badge/Install-Linux%20beta-8B5CF6?style=for-the-badge"></a>
  <a href="https://docs.mjosue.me/"><img alt="Read the guides" src="https://img.shields.io/badge/Read-the%20guides-22D3EE?style=for-the-badge"></a>
</p>

<p align="center">
  <img src="docs/capturas/en/inicio.webp" width="49%" alt="Axolot's Home: the PS5 ready to play with a big Play button, your consoles in a row and your recent clips">
  <img src="docs/capturas/en/modo-tv.webp" width="49%" alt="TV mode: full screen with large console cards, used with the controller from the couch">
</p>

## Contents

- [Download](#download)
- [What it does](#what-it-does)
- [First steps](#first-steps)
- [Capture cards: what to buy](#capture-cards-what-to-buy)
- [Keys](#keys)
- [Install options and building](#install-options-and-building)
- [Questions](#questions)
- [Measured performance](#measured-performance)
- [Please be patient](#please-be-patient)
- [Credits](#credits)
- [License](#license)
- [Disclaimer](#disclaimer)
- [Made with AI](#made-with-ai)

## Download

**Windows 10/11 (x64 or Arm):** get **`axolot-setup-1.0.3.exe`** from the
[latest release](https://github.com/Josue2727/Axolot/releases/latest) and run it; on a Snapdragon PC, **`axolot-arm64-setup-1.0.3.exe`**.
It installs for you alone without administrator rights, or for everyone on the PC, and can
install OBS Studio too. There is also a `.msi` for `msiexec`, Intune or Group Policy, and a
portable `.zip`. Check any of them against `SHA256SUMS.txt`. Nothing else is needed: Visual C++
comes inside.

With [Scoop](https://scoop.sh/), which then updates it with `scoop update axolot`:

```powershell
scoop bucket add axolot https://github.com/Josue2727/scoop-axolot
scoop install axolot/axolot
```

A [winget package](https://github.com/microsoft/winget-pkgs/pull/495036) is waiting for review.

**Linux (beta)**, on any distribution, one command:

```sh
curl -fsSL https://raw.githubusercontent.com/Josue2727/Axolot/main/packaging/linux/instalar.sh | sh
```

It downloads the latest release, checks its SHA-256, asks before installing packages or Rust,
and installs for your user in `~/.local`. Running it again updates; `--uninstall` removes it. On
NixOS it installs a Nix package, and on Fedora Atomic or Bazzite it builds inside a toolbox. It
was tested in virtual machines on Debian 13, Ubuntu 26.04, Fedora 45, Arch, CachyOS, openSUSE
Tumbleweed, NixOS 26.11, Linux Mint 22.3 and Fedora CoreOS ([how](docs/LINUX-TESTING.md)), not
yet on a real Linux PC with its own graphics card.

Or take a package from the [latest release](https://github.com/Josue2727/Axolot/releases/latest), for x86_64 or aarch64: `.deb` for
Debian, Ubuntu and Mint, `.rpm` for Fedora and openSUSE, Flatpak or AppImage. Each one is
installed and started on Debian 13, Ubuntu 22.04 and 24.04, Fedora, openSUSE Tumbleweed and Arch
before every release.

```sh
sudo apt install ./axolot_1.0.3_amd64.deb        # Debian, Ubuntu, Mint
sudo dnf install ./axolot-1.0.3-1.x86_64.rpm     # Fedora
```

**Arch Linux, CachyOS, EndeavourOS or Manjaro:** add
[Axolot's pacman repository](https://github.com/Josue2727/pacman-axolot), whose packages are
signed, and `sudo pacman -Syu` keeps Axolot up to date with the rest of the system:

```sh
curl -fsSLO https://raw.githubusercontent.com/Josue2727/pacman-axolot/main/axolot.asc
sudo pacman-key --add axolot.asc
sudo pacman-key --lsign-key 0D6D7C8796192282E39EAF796FCA5EC3FBA1959F
printf '\n[axolot]\nServer = https://github.com/Josue2727/pacman-axolot/releases/download/x86_64\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Syu axolot-bin
```

You need a PS5 or PS4 with a PSN account that can use Remote Play, an Xbox with a Microsoft
account, or a capture card. [OBS Studio](https://obsproject.com/) 30+ is optional: without it
Axolot plays normally and only the recording options stay hidden.

Step-by-step guides: [Windows](https://docs.mjosue.me/install/windows/) ·
[Linux](https://docs.mjosue.me/install/linux/).

## What it does

### Play

- **Remote Play for PS5 and PS4**, on your network or over the internet, with DualSense haptics
  and adaptive triggers, the microphone, HDR (HEVC Main10) and stream settings picked for your PC
  the first time it opens, from a 2012 machine to a new one.
- **Xbox Remote Play** (beta), based on [Greenlight](https://github.com/unknownskl/greenlight):
  sign in with your Microsoft account and your consoles show up on Home; video, audio, your
  controller with rumble and the microphone. Tested on an Xbox One; the Series X|S use the same
  Remote Play but haven't been tested.
- **Capture-card viewer** for any console: a low-delay window with a quick menu (Tab, or Select +
  RB) that only you see. Menus, notices and stats never show up in OBS or Discord. While you
  watch the capture card, your PC controller can play the PS5 through Remote Play with the
  video off.
- **Home, profiles and TV mode:** what you played last with a cover from your latest clip, a
  profile per person (settings, accounts and language), and a full-screen TV mode for the couch.
  Opened from Steam Big Picture or a Steam Deck, it starts in TV mode.

### Picture

- **Upscaling (F7):** AMD FSR 4 on a Radeon RX 9000, Intel XeSS on other cards (Intel Arc, older
  Radeons), NVIDIA RTX Video Super Resolution on a GeForce RTX, and AMD VideoSR in Remote Play.
- **Smoothness (F6):** in-between frames so 30 fps looks like 60, or 60 like 120 on a fast
  monitor. On a Radeon RX 9000 it uses AI (AMD FSR Frame Generation 4); on other Radeons, AMD FRC.
  With **FreeSync** on, each frame is shown at its own time, the HUD stays steady and there's a mode
  for games locked at 30. It costs a little delay, so turn it off for competitive matches.
- **HDR:** RTX Video HDR (F8) turns SDR into HDR; capture cards that pass HDR through can be read
  in 10 bits (HDR10 or HLG) and shown in HDR, or tone-mapped on an SDR screen.
- **Your look:** sharpening (AMD CAS), brightness, contrast, gamma, saturation, temperature, a
  color LUT (`.cube`) and edge smoothing (FXAA). Screenshots stay as the console sent them.

FSR Frame Generation and XeSS aren't bundled: the first time, Axolot downloads the files signed by
AMD (about 30 MB) or Intel (about 78 MB) from their official GitHub. RTX Video only needs the
NVIDIA driver. Upscaling, smoothness and HDR from the capture card are Windows-only for now.
Details: [video and GPU guide](https://docs.mjosue.me/guides/video-gpu/) and
[docs/ESCALADO.md](docs/ESCALADO.md) (measurements, in Spanish).

### Clips and sharing

- **F9 saves the last 15 s to 5 min** through OBS's replay buffer, kept in memory, not on disk.
  Each clip can also get a vertical 1080×1920 version for TikTok, Reels and Shorts, a YouTube
  version and local subtitles with whisper.cpp.
- **Automatic reactions** (off by default): a small sound model on your PC hears laughs and
  shouts in your microphone and saves a clip. The audio is never recorded or sent.
- **Recording** of whole sessions, with chapter markers for each clip, re-compressed with your
  graphics card if you want, and old sessions cleaned up after the days you choose.
- **Go live** on Twitch, YouTube, Kick or TikTok through OBS. Axolot never sees your stream key.
- **Discord** shows what you are playing. **Stream Deck**, Bitfocus Companion or a script can take
  screenshots, record and save clips over `127.0.0.1` ([local control](docs/LOCAL-CONTROL.md)).
- **Performance report:** measures 3, 5 or 10 minutes (F10 marks the moment a problem happens) and
  saves an HTML page with FPS, 1 % and 0.1 % lows, stutters and charts. It never leaves your PC.

The first time, Axolot adds one scene with a Game Capture of `axolot.exe` to the OBS scene
collection you have open, and turns on obs-websocket (built into OBS 28+). It doesn't touch your
other scenes. More in the [clips guide](https://docs.mjosue.me/guides/clips/).

### Make it yours

- **Any controller:** DualSense and DualShock 4 over USB or Bluetooth, and Xbox, 8BitDo and most
  pads through SDL, mapped to a DualSense layout (Select combos give you the PS button, Create and
  the touchpad). Remap buttons and keys on a controller drawing, save profiles, set dead zones and
  ranges, and fix worn sticks. Keyboard and mouse work too, and on Windows the mouse can drive the
  right stick (on foot or driving). See the [controls guide](https://docs.mjosue.me/guides/controls/).
- **40 languages**, switchable live: English, Spanish (Latin America), German, French, Japanese,
  Brazilian Portuguese and Simplified Chinese, plus 33 translated with AI and marked as such until
  a native speaker reviews them. [Help translate](docs/TRANSLATING.md); you don't need Rust.
- **15 color themes** and a color editor, six Home backgrounds or your own picture, and
  community themes as `.toml` files ([themes](docs/THEMES.md)).
- **Extensions:** ZIP packages with themes, backgrounds and small isolated programs
  (WebAssembly) that can add commands to the stream menu and values to the HUD, without access to
  your accounts, files or the network ([guide](docs/EXTENSIONS-GUIDE.md)).
- **Steam:** adds Axolot and the capture-card viewer to your library with artwork, and handles
  Steam Input for the DualSense.
- **Updates:** Axolot can update itself when it opens, keeping your settings and recordings.

<p align="center">
  <img src="docs/capturas/en/temas.webp" width="80%" alt="Settings › Appearance: a preview of Home, 15 color themes and the Home backgrounds">
</p>

## First steps

**PS5 or PS4**
1. On the console: **Settings → System → Remote Play → Enable Remote Play**, then
   **Pair Device** to get the PIN.
2. In Axolot: **Add console**, choose it and type the PIN.
3. To wake it from rest mode: **Settings → System → Power Saving → Features Available in Rest
   Mode** → *Stay Connected to the Internet* and *Enable Turning On PS5 from Network*.

Use a network cable on the console, the PC or both; on Wi-Fi, 5 GHz close to the router. If the
picture breaks up, lower the bitrate before the resolution.
[PS5](https://docs.mjosue.me/consoles/ps5/) · [PS4](https://docs.mjosue.me/consoles/ps4/)

**Xbox:** sign in under **Settings → Accounts**; your consoles appear on Home.
[Xbox guide](https://docs.mjosue.me/consoles/xbox/)

**Capture card:** plug it in, then **Play via capture card** on Home. For the PS3 choose **PS3** in
**Add console** for the cable guide (its HDMI always has HDCP).
[Capture card](https://docs.mjosue.me/consoles/capture-card/) ·
[PS3](https://docs.mjosue.me/consoles/ps3/)

Something wrong? [Troubleshooting](https://docs.mjosue.me/help/troubleshooting/).

## Capture cards: what to buy

You don't need an expensive card. For 1080p60, a **USB 3.0 UVC card with a MacroSilicon MS2130
or MS2131 chip** (about US$15–30) is the sweet spot, and it's what we use: uncompressed 1080p60
over USB 3, 4K HDR passthrough to your TV, and no drivers (Windows sees it as a webcam).

> [!WARNING]
> - **An HDMI splitter is not a capture card.** It only copies the signal to two screens. Look
>   for «USB capture card» and «UVC».
> - **Very cheap «USB 2.0» cards (MS2109 chip)** only send compressed video, often at 1080p30,
>   with more delay.
> - You **don't** need an «HDCP stripper». The PS5 turns HDCP off itself: **Settings → System →
>   HDMI → Enable HDCP → off** (turn it back on for Netflix and other video apps).

Plug the card into a **USB 3 port at the back of the PC**, not a hub or a front port.

## Keys

<details>
<summary>Capture-card viewer and Remote Play keys</summary>

| Key | Action | Key | Action |
|---|---|---|---|
| Tab / Select + RB | Quick menu (H in Remote Play) | F7 | Upscaling (FSR 4, XeSS or RTX Video) |
| F1 | Help | F8 | NVIDIA RTX Video HDR |
| F2 | Colors (BT.709 / 601) | F9 | Save a clip (choose the length) |
| F3 | Clean mode (no notices) | F10 | Mark a moment in the performance report |
| F4 | Private stats | F11 | Full screen |
| F5 | AMD CAS sharpening | F12 / Select + LB | Screenshot, also copied for Discord |
| F6 | Smoothness (AI or AMD FRC) | M, + / − | Mute, volume |
| Ctrl + Alt + M | Release the mouse | Ctrl + Q | Quit |

The quick menu works with the arrows, Enter and Esc, or the D-pad, ✕ and ○. You can drag it
anywhere in the window, or move it with Ctrl + arrows.

</details>

## Install options and building

<details>
<summary>Windows installers: who it's for, silent installs and uninstalling</summary>

The `.exe` asks who it is for:

- **Only me:** in `%LOCALAPPDATA%\Axolot`, without administrator rights;
- **All users of this computer:** in `Program Files` (Windows asks once). Each user keeps their
  own settings, consoles and recordings in `%APPDATA%\Axolot`.

The `.msi` has the same files: per user by default (`%LOCALAPPDATA%\Programs\Axolot`), or for all
users. Use one of the two: the `.msi` won't install over the `.exe`, and the `.exe` replaces a
`.msi` install, keeping its folder and your data. With a screen reader on (or `--classic`) the
`.exe` uses the standard Windows dialogs.

| | `axolot-setup-<version>.exe` | `msiexec /i axolot-setup-<version>.msi` |
| --- | --- | --- |
| Only me, no questions | `--silent` | `/qn` |
| All users (as administrator) | `--silent --all-users` | `/qn MSIINSTALLPERUSER=""` |
| Desktop shortcut | `--desktop` / `--no-desktop` | `DESKTOP_SHORTCUT=1` / `DESKTOP_SHORTCUT=0` |
| No shortcuts at all | `--no-shortcuts` | `SIN_ACCESOS=1` |
| Update automatically on launch | `--auto-update` / `--no-auto-update` | `ACTUALIZAR_SOLO=1` |
| Another folder | `--dir <folder>` | `INSTALLDIR=<folder>` |
| Also OBS Studio | `--with-obs` | |
| Uninstall | **Installed apps**, or its quiet uninstall command | `msiexec /x axolot-setup-<version>.msi /qn` |

Uninstalling keeps your settings, consoles and recordings; the `.exe`'s uninstaller also deletes
them with `--delete-data` (in an Only me install).

**Portable:** unzip `axolot-win64-portable-<version>.zip` anywhere you can write and run
`axolot.exe`. Everything stays in the `data` folder next to it.

</details>

<details>
<summary>Linux: options of the install script</summary>

`instalar.sh` installs for your user in `~/.local`, or with `--all-users` in `/usr/local` (sudo
only to copy). It adds the app menu entry and a udev rule so the DualSense works without root
(`--all-users`), bundles FFmpeg 7.1 when your distribution doesn't have it and tells you which
libraries are missing. `--yes` doesn't ask, `--build` compiles from source, `--uninstall` removes
it (your settings stay in `~/.local/share/axolot` unless you add `--delete-data`), and `--help`
lists the rest. From a clone of this repository, `packaging/linux/instalar.sh` builds what you
have. Remote Play, Xbox and the capture-card viewer work on Linux; RTX Video, the AMD picture
upgrades and capture-card HDR are Windows-only for now.

</details>

**Build from source:**

```
cargo build --release
cargo test --workspace
```

FFmpeg 7.1 (shared build) and Opus are loaded at run time from next to the executable; the
`CHIAKI_FFMPEG_DIR` and `CHIAKI_OPUS_DIR` variables point the tests at them.
`scripts/build-portable-zip.ps1` builds the portable zip.

## Questions

**Do I need PlayStation Plus or Game Pass?** No. Remote Play of your own PS5, PS4 or Xbox doesn't
need a subscription.

**Can I play away from home?** With a PS5 or PS4, yes, over the internet: **Settings › Stream ›
Playing away from home** checks your network first. Xbox Remote Play in Axolot works on your home
network for now.

**Mac, Android or iPhone?** Not yet: Axolot runs on Windows 10/11 and, in beta, on Linux.

**The picture stutters or breaks up.** Use a network cable on the console or the PC, lower the
bitrate before the resolution, and see [Troubleshooting](https://docs.mjosue.me/help/troubleshooting/).

**Where are my settings and logs?** On Windows, in the `data` folder next to `axolot.exe`
(`%LOCALAPPDATA%\Axolot\data` in an Only me install), or in `%APPDATA%\Axolot` when Axolot is
installed for all users. On Linux, in `~/.local/share/axolot`. Uninstalling keeps them.

## Measured performance

We measured Axolot next to other Remote Play clients on one PC, one PS5 and one Xbox One S on a
home network, with small test programs that receive and decode the stream for 60 s without
drawing it. On the PS5, with ASTRO BOT moving at 1080p60, Axolot and chiaki-ng 1.10.1 each used
about 34 ms of CPU per second and chiaki-rust 7b95e82 used 154; when it copies each frame to
system memory, Axolot uses more CPU than chiaki-ng. On the Xbox Home screen, Axolot showed the
first frame in 3.2 s and Greenlight 2.4.2 in 5.7 s, with 61 and 199 ms/s of CPU. These are one
machine's numbers: the tables, the method and the limits are in
[About › Measured performance](https://docs.mjosue.me/about/performance/).

## Please be patient

Axolot is a **hobby**: one person, in their free time, with no schedule. Issues and pull requests
are welcome and will be read, but answers can take a while. A bug report with the log from the
`data\log` folder helps a lot (never paste your PSN tokens, PIN or Microsoft account). Thank you
for trying it!

## Credits

Axolot is built on the work of others, who did all of the hard part:

- [**chiaki-rust**](https://github.com/muentzee/chiaki-rust) by muentzee: the Rust port Axolot is
  forked from (upstream commit `7b95e82`). Its original README, with the architecture, is in
  [docs/UPSTREAM-README.md](docs/UPSTREAM-README.md).
- [**chiaki-ng**](https://github.com/chiaki-ng/chiaki-ng) and the original
  [**Chiaki**](https://github.com/thestr4ng3r/chiaki) by Florian Märkl and contributors: the
  Remote Play protocol work everything is built on.
- [**Greenlight**](https://github.com/unknownskl/greenlight), xal-node and xbox-xcloud-player by
  UnknownSKL (MIT): the Xbox sign-in and Remote Play API that the Xbox section is ported from.
  The license is in `crates/chiaki-xbox/LICENSE-greenlight`.
- [**Veyra-NRVideo**](https://github.com/Likely7/Veyra-NRVideo) by Likely7 and
  [**PushFPS**](https://github.com/DosukaSOL/PushFPS) by DosukaSOL (both GPL-3.0): ideas behind
  several picture features (AMD FRC smoothness with duplicate-frame removal and pacing, AMD VideoSR
  in Remote Play, the chroma placement fix, frame pacing on a fitted line, the steady HUD and the
  locked-30 mode). They were reimplemented here, not copied.
- **AMD**: FidelityFX CAS (MIT, notice kept in the shaders), FSR 4 and FSR Frame Generation 4
  from the FidelityFX SDK (downloaded from AMD, not bundled) and the AMF runtime from the
  Adrenalin driver (headers MIT).
- **Intel**: XeSS (Intel Simplified Software License, downloaded from Intel, not bundled).
- **NVIDIA**: RTX Video Super Resolution and RTX Video HDR through the driver (the Direct3D 11
  video processor extension that VLC, mpv and Chrome also use); NVIDIA VSR with Maxine.
- [**Kenney**](https://kenney.nl/assets/interface-sounds): the clip-saved sounds come from his
  Interface Sounds pack (CC0; the files and their license are in
  `crates/chiaki-plus/assets/sonidos`).
- [**YAMNet**](https://github.com/tensorflow/models/tree/master/research/audioset/yamnet) by
  Google (Apache-2.0), in the ONNX conversion of [audiojs/yamnet](https://huggingface.co/audiojs/yamnet):
  the sound model behind automatic reactions, run by Axolot's own Rust engine and downloaded once.
- [OBS Studio](https://obsproject.com/) and obs-websocket, [FFmpeg](https://ffmpeg.org/),
  [SDL](https://libsdl.org/), [Opus](https://opus-codec.org/) and
  [whisper.cpp](https://github.com/ggml-org/whisper.cpp) (not bundled).
- The [Inter](https://github.com/rsms/inter) and [Rubik](https://github.com/googlefonts/rubik)
  typefaces (SIL Open Font License 1.1, in `crates/chiaki-ui/assets/fonts`).

## License

**GNU AGPL v3** (see [LICENSE](LICENSE)). Code ported from chiaki-ng keeps its
`AGPL-3.0-only-OpenSSL` notice. Axolot is a modified version of chiaki-rust, changed by the Axolot
contributors since November 2026; the git history records every change. The documentation site's
text and screenshots, and the screenshots in `docs/capturas`, are CC BY-NC-SA 4.0.

Anyone may share or even sell copies, but only under this same license and with the complete
source code, which the buyer can then share for free. The official builds are always free.

## Disclaimer

Axolot is an unofficial fan project made **just for fun**, to enjoy our games more.

- It is **not affiliated with, endorsed by or sponsored by Sony Interactive Entertainment**.
  PlayStation, PS3, PS4, PS5, DualShock and DualSense are trademarks of Sony Interactive
  Entertainment Inc.
- It is **not affiliated with, endorsed by or sponsored by Microsoft or Nintendo**. Xbox, Xbox One
  and Xbox Series X|S are trademarks of Microsoft Corporation; Nintendo Switch is a trademark of
  Nintendo.
- It is **not affiliated with Rockstar Games or Take-Two Interactive**. Grand Theft Auto and
  GTA VI are their trademarks; we only mention the game we play.
- AMD, Radeon, FidelityFX, FreeSync, Intel, XeSS, NVIDIA, RTX, Steam, OBS and Discord are
  trademarks of their owners.
- You need your own console and a legitimate account. Axolot does not bypass any authentication,
  DRM or copy protection.

## Made with AI

<p align="center">
  <img src="docs/marca/ia-en-1280x320.png" alt="“Enhancing us, not replacing us.” Fei-Fei Li on human-centered AI, The New York Times, 2018. Written with AI: Claude Code (Anthropic). Directed by a person and tested on real hardware." width="100%">
</p>

Most of Axolot's new code and these docs were written with **AI assistance**, using
[Claude Code](https://claude.com/claude-code) (Anthropic). A person decided what to build, tested
it on real hardware and is responsible for it. Every change is visible in the git history. The
mascot and the icon were drawn with an image model (Gemini), then cleaned up and traced to vectors
([how](docs/marca/mascota)).

The quote is from Fei-Fei Li's essay
[“How to Make A.I. That’s Good for People”](https://www.nytimes.com/2018/03/07/opinion/artificial-intelligence-human.html)
(The New York Times, March 2018), about the goal of AI that enhances people instead of replacing them.

<a href="https://star-history.com/#Josue2727/Axolot&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=Josue2727/Axolot&type=Date&theme=dark">
    <img alt="Star history chart for Axolot" src="https://api.star-history.com/svg?repos=Josue2727/Axolot&type=Date">
  </picture>
</a>
