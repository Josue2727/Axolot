<p align="center">
  <img src="docs/marca/banner-1280x640.png" alt="Axolot: Remote Play for PS5 and PS4, plus a capture-card viewer. Windows, open source, written in Rust" width="100%">
</p>

<p align="center">
  <img alt="Version 1.2.0 beta" src="https://img.shields.io/badge/version-1.2.0%20beta-FF4F9A">
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-8B5CF6">
  <img alt="Linux beta" src="https://img.shields.io/badge/Linux-beta-8B5CF6">
  <img alt="Written in Rust" src="https://img.shields.io/badge/Rust-stable-FF9F45">
  <img alt="License AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-22D3EE">
</p>

> [!IMPORTANT]
> **Axolot is free.** Download it only from its [official page](https://github.com/Josue2727/Axolot/releases). If you paid for it, you were scammed.

<p align="center"><b>English</b> · <a href="README.es.md">Español (Latinoamérica)</a></p>

# Axolot

**Axolot** lets you play your consoles on your PC, then clip, record and stream them with
**OBS**:

| Console | How |
| --- | --- |
| **PS5** and **PS4** | Remote Play, at home or over the internet |
| **Xbox One** and **Xbox Series X\|S** | Xbox Remote Play, on your home network |
| **PS3** | a capture card with component or AV input |
| Any other console (Switch, retro…) | a cheap HDMI or analog capture card |

It runs on Windows, and on Linux in beta. It was born for one game above all: **GTA VI** on
PS5.

It is a hobby project made for fun, to enjoy our games a little more. It is not a product and not
an official app (see [Disclaimer](#disclaimer)).

https://github.com/user-attachments/assets/ab2a9ca6-6ba3-4acb-b3a1-a9e3d42d5e38

<p align="center"><sub>The video in each language (1080p, 60 fps): <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase.mp4">English</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-es.mp4">Español</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-de.mp4">Deutsch</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-fr.mp4">Français</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-ja.mp4">日本語</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-pt-BR.mp4">Português</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-zh-CN.mp4">简体中文</a></sub></p>

## Contents

- [What Axolot does](#what-axolot-does)
- [Made for GTA VI](#made-for-gta-vi)
- [How it works with OBS](#how-it-works-with-obs)
- [Controllers](#controllers)
- [Capture cards: what to buy](#capture-cards-what-to-buy)
- [Guides and tips](#guides-and-tips)
- [Themes and languages](#themes-and-languages)
- [Install and build](#install-and-build)
- [Please be patient](#please-be-patient)
- [Measured performance](#measured-performance)
- [Credits](#credits)
- [Disclaimer](#disclaimer)
- [Made with AI](#made-with-ai)
- [Star history](#star-history)

## What Axolot does

| | |
|---|---|
| **Capture-card viewer** | Shows a USB HDMI capture card in a low-latency window, with a quick menu (Tab, or Select + RB on a controller) that you can drag anywhere in the window (or move with Ctrl + arrows). The menu, notices and stats are only visible to you: they never show up in OBS or Discord. |
| **AMD smoothness (F6)** | On AMD Radeon cards, AMD FRC adds in-between frames in Remote Play and in the capture-card viewer, so 30 fps games look like 60, and 60 like 120 if your monitor reaches 120 Hz. It costs half a frame of delay, doesn't work with HDR and is off by default. |
| **Sharper, truer picture** | On a 1440p or 4K screen, Radeon cards can upscale the stream with AMD VideoSR, and GeForce RTX cards can upscale Remote Play and the capture card with **NVIDIA RTX Video Super Resolution** (F7 in the viewer) and turn them into HDR with **RTX Video HDR** (F8), using only the driver. The capture-card viewer has AMD FidelityFX CAS sharpening (F5). Both viewers get correct chroma placement and smooth scaling. See [docs/NVIDIA.md](docs/NVIDIA.md). |
| **Tuned to your PC** | The first time it opens, it looks at what your PC can do (your graphics card's video decoder, the processor, the memory, the screen and whether you're on cable or Wi-Fi) and picks resolution, fps, codec and upscaling, from a 2012 PC to a current one. It doesn't touch what you already changed; Settings → Stream → «Set up for this PC» does it again. |
| **Controller mode** | While you watch the capture card, the controller on your PC reaches the console through Remote Play with the video turned off. |
| **Clips and recording** | F9 saves the last 15 s to 5 min, and you can record the whole session. Each clip and reaction also marks a chapter in the recording. Everything here is optional and needs OBS. |
| **Versions for social media** | Each clip can also get a vertical 1080×1920 version for TikTok, Reels and Shorts, a YouTube version, and local subtitles with whisper.cpp (on the graphics card if your whisper.cpp has it, otherwise on the processor). Off by default. |
| **Live streaming** | «Go live» from the menu: Twitch, YouTube, Kick or TikTok through OBS, using your GPU encoder. |
| **Discord** | Rich Presence with the game you are playing. |
| **Home, profiles and TV mode** | Home shows what you played last: a cover with a frame from your latest clip on that console, your consoles in a row and your recent clips. Everyone at home gets their own profile (with their own settings, PSN and Xbox accounts and language), and TV mode goes full screen so you can play with a controller from the couch. |
| **Themes and languages** | Fifteen color themes and six Home backgrounds, and seven languages (English, Spanish, German, French, Japanese, Brazilian Portuguese and Simplified Chinese), all switchable live. The capture-card menu follows the theme too. Anyone can add a language. |
| **Stability** | The latest stream fixes from chiaki-ng, plus a few of our own. |
| **Performance** | Faster startup (preloads the first screen's images and reads only the active language) and less CPU per packet for stream encryption. |

It also has console discovery and registration, LAN and internet (PSN) Remote Play, DualSense
haptics and adaptive triggers, the microphone, NVIDIA VSR and the OBS virtual camera.

### Xbox, PS3 and Linux

- **Xbox Remote Play**, based on [Greenlight](https://github.com/unknownskl/greenlight). Sign in
  with your Microsoft account in Settings → Accounts and your consoles show up on Home; one click
  streams your Xbox over the same network: video, audio, your controller (with rumble) and the
  microphone, with the same picture improvements, HUD and recordings as the PS5. You can also
  turn it on from Home (an Xbox One sometimes ignores the remote sleep request, so turn it off
  with the controller if it stays on). Tested on an Xbox One; the Xbox Series X|S use the same
  Remote Play but haven't been tested yet.
- **PS3** through a capture card, with the component or AV cable: its HDMI output always has
  HDCP, so capture cards can't show it. Choose **PS3** in **Add console** for the cable guide.
- **Linux** (beta). The same app for CachyOS and Arch, Debian and Ubuntu, Fedora and the Steam
  Deck: Remote Play, Xbox and the capture-card viewer. RTX Video and the AMD picture upgrades
  stay Windows-only. There are no Linux downloads yet: build and install it from the source code
  with `packaging/linux/instalar.sh` (see [Install and build](#install-and-build)). Each
  distribution is built and tested in CI, but it hasn't been tried on a real Linux PC yet.

## Made for GTA VI

Axolot started as a way to play, clip and share **Grand Theft Auto VI** sessions from a PS5:

- **Discord** shows *Grand Theft Auto VI* while you play. You can change the game name in
  Settings → Clips & OBS → Discord.
- **F9** saves the chase you just survived, up to the last 5 minutes, and can make a vertical
  version for TikTok right away.
- **AMD smoothness** helps 30 fps modes look smoother on a high-refresh PC monitor.
- The **capture-card viewer** gives the lowest delay when you are next to the console, and
  **Remote Play** covers the rest of the house or another city.

It works with any PS5 or PS4 game. GTA VI is simply what we test with first.

## How it works with OBS

OBS Studio is free and does the heavy lifting: recording, the clip buffer and streaming. Axolot
only tells it what to do. **OBS is optional:** without it Axolot plays normally, and the
recording options stay hidden behind a «Download OBS» button.

1. **Scenes are ready for you.** The first time, Axolot adds one scene to the scene collection
   you have open in OBS, with a **Game Capture** of `axolot.exe`, including its audio. It uses
   your active profile and collection, doesn't touch your other scenes, and warns you if it
   couldn't add the Axolot scene to OBS. Since the menu and notices live in a separate window that
   is excluded from capture, your recording and your stream only show the game.
2. **Remote control.** Axolot controls OBS through **obs-websocket**, which is built into
   OBS 28 and newer. It turns it on for you and keeps the password in OBS's own settings.
3. **Clips.** F9 saves OBS's replay buffer: Axolot turns it on in your active profile and keeps
   the last 5 minutes in memory, not on disk. Axolot then cuts the length you picked.
4. **Chapters.** Each clip and each automatic reaction adds a chapter marker to the recording,
   with OBS 30.2+ and Hybrid MP4.
   Automatic reactions are off until you turn them on (the welcome screen asks). When on, a sound
   model on your PC hears laughs and shouts in your microphone and ignores normal talk, music
   and the game coming from your speakers. The audio is not recorded or sent. The model
   (7.5 MB) is downloaded once.
5. **Your folders.** Recordings and clips go where your OBS profile says (your Videos folder by
   default), with OBS's own file names and format. You can pick another folder for clips in
   Settings. TikTok and YouTube versions go to folders next to it.
6. **Streaming.** The platform and stream key are set up in OBS; Axolot never sees your key.
7. **Stream Deck and scripts.** With **Settings › Clips & OBS › Local control (HTTP)**, Stream Deck,
   Bitfocus Companion or a script can take screenshots, record and save clips over `127.0.0.1`,
   with a token. See [docs/LOCAL-CONTROL.md](docs/LOCAL-CONTROL.md).

> We looked into writing a native OBS plugin. For now obs-websocket does everything a plugin
> would, without breaking on every OBS update. If you have ideas, open an issue.

## Controllers

**You don't need a PlayStation controller.**

- **DualSense and DualShock 4** work over USB or Bluetooth, with haptics and adaptive triggers
  in Remote Play.
- **Xbox, 8BitDo and most generic pads** work through SDL. Axolot maps them to a DualSense
  layout, and Select combos give you the PS button, Create and the touchpad.
- An optional **stick fix** straightens worn, crooked sticks.
- Sticks reach full tilt in every direction (full left or up used to be read as centered).
- **Configure controls…** (Settings › Controller) lets you remap controllers and the keyboard from
  a controller drawing (click a part or pick a row and press what you want to assign, with a live
  view), save **profiles** per controller or keyboard, and set a **radial dead zone** and
  **range** for each stick.
- In Settings › Controller you also have **Buttons by position** (follows physical position using the
  controller's button labels, for controllers with A on the right) and **Background controller
  input** (keeps sending the controller while the window is behind another one). See
  [docs/CONTROLS.md](docs/CONTROLS.md).
- **Keyboard and mouse** work in Remote Play as well, and the keyboard can also play with the
  capture card (Settings → Controller → Controller (Xbox / 8BitDo) → **Keyboard with the capture card**). The keys
  are the same in both places.

With a capture card, your PC controller can also drive the console: open the quick menu →
**More settings** → **PC controller → PS5**.

### Steam and Steam Input

Settings → Stream → Advanced options → Steam adds **Axolot** and **Axolot · Capture card** to
your Steam library, with their own artwork, and tells you whether they're already there. Steam
only reads its library when it opens, so on Windows Axolot offers to close Steam for a moment
and open it again in the tray. **Remove from Steam** takes the shortcuts out.

- After setup, Axolot asks once whether to add it to Steam. **Offer a Steam shortcut**, in
  Settings, turns that off.
- **DualSense:** if you add the shortcuts with a PlayStation controller connected, Axolot turns
  Steam Input off for them; there's also a **Turn off Steam Input for Axolot** switch. With
  Steam Input on, Steam keeps the controller and you lose HD rumble, adaptive triggers, gyro and
  the touchpad.
- **Xbox and 8BitDo:** they work with Steam Input on or off. Steam keeps the Guide button, so
  use **Select + Start** for the PS button.
- **Big Picture and Steam Deck:** opened from Big Picture (or a Steam Deck in Game Mode), Axolot
  starts in TV mode. **TV mode from Big Picture** turns that off.
- If you move the Axolot folder, the section tells you: press **Update**.
- On Linux, close Steam yourself before changing these.

## Capture cards: what to buy

You do not need an expensive card. For PS5 at 1080p60, a **USB 3.0 UVC capture card with a
MacroSilicon MS2130 or MS2131 chip** is the sweet spot. That is what we use. They usually cost
around **US$15–30** and have:

- uncompressed 1080p60 (YUY2/NV12) over USB 3.0, which means low delay;
- 4K HDR passthrough, so your TV or monitor can still get the full picture;
- no drivers to install, because Windows sees them as a webcam.

> ⚠️ **Avoid these by mistake:**
> - **An HDMI splitter is not a capture card.** A splitter only copies the signal to two screens
>   and cannot connect to your PC. Listings mix them up all the time. Look for «USB capture
>   card» and «UVC».
> - **Very cheap «USB 2.0» cards with an MS2109 chip** only send compressed video (MJPEG) and
>   often top out at 1080p30, with more delay.
> - You **don't** need a «HDCP stripper» splitter. The PS5 can turn HDCP off itself:
>   **Settings → System → HDMI → Enable HDCP → off**. While HDCP is off, video apps like Netflix
>   will not play on the PS5, so turn it back on for movies.

Plug the card into a **USB 3 port at the back of the PC** (usually blue or red), not into a hub
or a front-panel port.

## Guides and tips

**First steps**
1. On the PS5: **Settings → System → Remote Play → Enable Remote Play**, then **Pair Device**
   to get the PIN.
2. In Axolot: **Consoles → Add**, then type the PIN.
3. For waking the console from rest mode: **Settings → System → Power Saving → Features
   Available in Rest Mode** → *Stay Connected to the Internet* and *Enable Turning On PS5 from
   Network*.

**Better Remote Play**
- Use a **network cable** on the PS5, the PC or both. If you use Wi-Fi, use 5 GHz and stay
  close to the router.
- Start with **1080p, 60 fps, HEVC**. If the picture breaks up, lower the bitrate before the
  resolution.
- «Video sharpening (FSR-style)» in Settings → Picture is almost free on the GPU.
- Got a Radeon RX 9000? In the capture card viewer, **Settings → Extras → Capture card viewer →
  AI smoothness** (or **F6**, or Enter on the smoothness button of the quick menu) goes from 60 to
  120 fps with AMD FSR Frame Generation 4. Axolot doesn't include it: with an RX 9000, opening the
  viewer downloads about 30 MB of AMD-signed DLLs from AMD's official GitHub on its own. Adds about
  13 ms of delay at 60 fps. With **FreeSync** on, each frame is shown at its own time (the monitor
  follows the game); in-between frames keep the HUD steady, and there's a mode for games locked
  at 30 (Settings → Extras → Capture card viewer).
  Details and measurements in [docs/ESCALADO.md](docs/ESCALADO.md) (Spanish).
- **F7** upscales the capture card picture to the window size with AI: AMD FSR 4 on an RX 9000
  and, on other cards (Intel Arc, older Radeons), **Intel XeSS**. Pick it in **Settings → Extras →
  Capture card viewer → Upscaling (F7)**. XeSS doesn't come with Axolot: the first time it
  downloads about 78 MB signed by Intel from Intel's official GitHub.
- Does your capture card do HDR? In **Settings → Capture card → Capture card HDR** (or in the
  viewer's quick menu, under "More settings") pick **10-bit HDR** to ask it for P010/Y210, or
  force **HDR10 (PQ)** or **HLG** if it passes HDR through without saying so. With the monitor in
  HDR it is shown in HDR; otherwise it is tone-mapped to SDR (BT.2390). F12 screenshots are saved
  in SDR, and AMD smoothing, RTX Video and FSR pause while HDR comes in. Windows only for now.
- Playing with mouse and keyboard? In **Settings → Controller → Mouse as a controller** pick **On
  foot** (the mouse moves the camera) or **Driving** (the mouse is the steering wheel), with
  sensitivity and smoothing. It works in Remote Play and in the capture card viewer (with
  "Keyboard with the capture card"); **Ctrl+Alt+M** releases the mouse and a click on the picture
  takes it back. Windows only for now.
- Stuttering? In the quick menu, **Performance report** measures 3, 5 or 10 minutes (**F10**
  adds a marker when the problem happens) and saves an HTML page with the FPS, 1% and 0.1% lows,
  stutters, the wait until shown and two charts. It goes to the `Informes` folder next to TikTok
  and YouTube, and never leaves your PC. In the capture card viewer it is under **More
  settings**.
- **Settings → Picture** also has saturation, temperature, a **color LUT (.cube)** from DaVinci
  Resolve, Photoshop or OBS (on Windows) and **Smooth edges (FXAA)**. They apply to Remote Play
  and the capture card viewer; screenshots stay as they come.
- Playing 1080p on a bigger screen? The PS5 streams at most 1080p, so upscale it on the PC: with a
  Radeon, **Settings → Picture → AMD VideoSR**; with a GeForce RTX, **Settings → Picture → NVIDIA RTX
  Video Super Resolution** (and RTX Video HDR on an HDR screen). See [docs/NVIDIA.md](docs/NVIDIA.md).
- A 30 fps game? With a Radeon, **F6** during the stream (or **Settings → Picture → AMD
  smoothness**) adds in-between frames so it looks like 60. It adds about 17 ms of delay: turn it
  off for competitive matches.
- During the stream, **H** (or Select + RB on a controller, or the ⚙ button) opens the quick menu:
  PS button, touchpad, microphone, scaling, fullscreen, stats, picture refresh, the AMD or NVIDIA
  picture boosts (**F7**/**F8** toggle RTX Video), clips and rest mode. Use the arrows, Enter and
  Esc, or the D-pad, ✕ and ○.

**Capture-card viewer keys**

| Key | Action | Key | Action |
|---|---|---|---|
| Tab / Select + RB | Quick menu | F6 | AMD smoothness |
| F1 | Help | F9 | Save a clip (choose length) |
| F2 | Colors (BT.709/601) | F11 | Fullscreen |
| F3 | Clean mode (no notices) | F12 / Select + LB | Screenshot, also copied for Discord |
| F4 | Private stats | M, + / − | Mute, volume |
| F5 | AMD CAS sharpness | Ctrl + Q | Quit |
| F7 | NVIDIA RTX Video (upscaling) | F8 | NVIDIA RTX Video HDR |

**Recording without filling your disk**
- By default only clips are saved, and they live in memory until you press F9.
- «Record every session» saves the whole session with your OBS settings (several GB per hour).
  Axolot can re-compress it with your graphics card when you stop (AV1, or HEVC if it can't do
  AV1) and delete old sessions after a set number of days.

## Themes and languages

**Settings → Appearance**, with a live preview of Home:

- **Color theme:** *Vice* (sunset, the default), *Azulejo* (the original blue), *Xochimilco*
  (jade), *Neón* (violet), *Grafito* (orange) and ten more: *Classic blue*, *Console green*,
  *Handheld red*, *Retro 8-bit*, *City at night*, *Nordic realm*, *Spartan*, *Speed*, *Golden
  lands* and *Forest spirit*. They change instantly.
- **Home background:** the soft swoosh, six scenes (sunset, Xochimilco at night, neon city,
  waves, swamp, tiles), none or **Your image…** (a PNG or JPG from your PC, with the same
  limits as a community theme's background).
- The order of the Home cards (and which one comes first), what shows on Home and the card
  size.

**Settings → Appearance**, too:

- **Language:** automatic (follows Windows), English, Español (Latinoamérica), Deutsch,
  Français, 日本語, Português (Brasil) or 简体中文.

The first time Axolot opens, a short welcome asks for the language, the look, how you play
and whether to save a clip when you laugh or shout (**Settings → Appearance → Welcome tour**
shows it again).

Translations are plain text files in
[`crates/chiaki-i18n/locales`](crates/chiaki-i18n/locales). Want Axolot in your language? See
[docs/TRANSLATING.md](docs/TRANSLATING.md). You don't need to know Rust.

## Install and build

**Install:** download `axolot-setup-<version>.exe` from Releases and run it. It asks who it is for:

- **Only me**: in `%LOCALAPPDATA%\Axolot`, without administrator rights;
- **All users of this computer**: in `Program Files` (Windows asks for permission once). Each
  user keeps their own settings, consoles and recordings in `%APPDATA%\Axolot`.

It adds Axolot to the Start menu (and the desktop if you want) and to **Installed apps**, where
you can uninstall it. Updating keeps your settings, consoles and recordings, and goes in the same
mode and folder. If OBS Studio isn't installed, it offers to install it too (the official
`OBSProject.OBSStudio` package through winget; Windows asks for permission). With a screen
reader on (or `--classic`) it uses the standard Windows dialogs.

**Windows Installer (.msi):** `axolot-setup-<version>.msi` has the same files, for Intune, Group
Policy or `msiexec`. Per-user by default (`%LOCALAPPDATA%\Programs\Axolot`); its window also lets
you pick all users. Use one of the two installers: the .msi won't install over the .exe, and the
.exe replaces a .msi install, keeping its folder and your data.

Silent installs:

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

Uninstalling keeps your settings, consoles and recordings; the .exe's uninstaller deletes them
too with `--delete-data` (in an Only me install).

**Portable:** download `axolot-win64-portable-<version>.zip`, unzip it anywhere you can write and
run `axolot.exe`. Settings and data stay in the `data` folder next to it.

**Linux (beta, from the source code):** `packaging/linux/instalar.sh` builds Axolot
(it needs Rust from [rustup](https://rustup.rs); `--dependencies` installs the build packages with
sudo) and installs it for your user in `~/.local`, without a password, or with `--all-users` in
`/usr/local` (sudo only to copy). It adds the app menu entry, bundles FFmpeg 7.1 when your
distribution doesn't have it and tells you which libraries are missing. Running it again
updates; `--uninstall` removes it (your settings stay in `~/.local/share/axolot` unless you add
`--delete-data`). `--help` lists the rest. The same script works without cloning anything, through
a pipe (`curl -fsSL <URL>/instalar.sh | sh`): it downloads the release, checks its SHA-256, asks
before installing packages or Rust and, when run again, updates. On NixOS it installs the Nix
package (`packaging/linux/nix`, or `flake.nix`), and on Fedora Atomic or Bazzite it builds inside
a toolbox container. The distributions it was tested on, and how, are in
[docs/PRUEBAS-LINUX.md](docs/PRUEBAS-LINUX.md) (in Spanish).

Requirements:
- Windows 10/11 x64 and a DirectX 11 GPU;
- a PS5 or PS4 and a PSN account that can use Remote Play;
- optionally, [OBS Studio](https://obsproject.com/) 30+ and a UVC capture card.

**Build:**

```
cargo build --release
cargo test --workspace
```

FFmpeg 7.1 (shared win64 build) and Opus are loaded at run time from next to the exe. The
`CHIAKI_FFMPEG_DIR` and `CHIAKI_OPUS_DIR` variables point the tests at them.
`scripts/build-portable-zip.ps1` builds the portable zip.

## Please be patient

Axolot is a **hobby**: one person, in their free time, with no schedule. Issues and pull requests
are welcome and will be read, but answers can take a while. Bug reports with the log from
`data\log` help a lot. Thank you for trying it!

## Measured performance

We measured Axolot next to other Remote Play clients on one PC, one PS5 and one Xbox One S on a
home network, with small test programs that receive and decode the stream for 60 s without
drawing it. On the PS5, with ASTRO BOT moving at 1080p60, Axolot and chiaki-ng 1.10.1 each used
about 34 ms of CPU per second and chiaki-rust 7b95e82 used 154; when it copies each frame to
system memory, Axolot uses more CPU than chiaki-ng. On the Xbox Home screen, Axolot showed the
first frame in 3.2 s and Greenlight 2.4.2 in 5.7 s, with 61 and 199 ms/s of CPU. These are one
machine's numbers: the tables, the method and the limits are in
[About › Measured performance](https://docs.mjosue.me/about/performance/).

## Credits

Axolot is built on the work of others, who did all of the hard part:

- [**chiaki-rust**](https://github.com/muentzee/chiaki-rust) by muentzee: the Rust port Axolot is
  forked from (upstream commit `7b95e82`). Its original README, with the architecture, is in
  [docs/UPSTREAM-README.md](docs/UPSTREAM-README.md).
- [**chiaki-ng**](https://github.com/chiaki-ng/chiaki-ng) and the original
  [**Chiaki**](https://github.com/thestr4ng3r/chiaki) by Florian Märkl and contributors: the
  Remote Play protocol work everything is built on.
- [**Veyra-NRVideo**](https://github.com/Likely7/Veyra-NRVideo) by Likely7 (GPL-3.0): the ideas
  behind several picture improvements. These are the AMD FRC smoothness with duplicate-frame
  removal and half-frame pacing, AMD VideoSR upscaling in Remote Play, the chroma placement fix
  and the use of AMD AMF. They were
  reimplemented here, not copied.
- [**Greenlight**](https://github.com/unknownskl/greenlight), xal-node and xbox-xcloud-player by
  UnknownSKL (MIT): the Xbox sign-in and Remote Play API that the Xbox section is
  ported from. The license is in `crates/chiaki-xbox/LICENSE-greenlight`.
- [**SoundCraft**](https://github.com/storytold/soundcraft) (MIT or Apache-2.0): the clip-saved
  sounds were made with its synth and plate reverb. The sessions and the script are in
  `crates/chiaki-plus/assets/sonidos`.
- [**YAMNet**](https://github.com/tensorflow/models/tree/master/research/audioset/yamnet) by
  Google (Apache-2.0), in the ONNX conversion of [audiojs/yamnet](https://huggingface.co/audiojs/yamnet):
  the sound model that recognizes laughs and shouts for automatic reactions. It runs on its own
  Rust engine and is downloaded once, not bundled.
- **AMD**: FidelityFX CAS (MIT, notice kept in the shaders) and the AMF runtime from the
  Adrenalin driver (headers MIT).
- **NVIDIA**: RTX Video Super Resolution and RTX Video HDR through the driver (the Direct3D 11
  video processor extension that VLC, mpv and Chrome also use); NVIDIA VSR with Maxine.
- [OBS Studio](https://obsproject.com/) and obs-websocket, [FFmpeg](https://ffmpeg.org/),
  [SDL](https://libsdl.org/), [Opus](https://opus-codec.org/) and
  [whisper.cpp](https://github.com/ggml-org/whisper.cpp) (not bundled).
- The [Inter](https://github.com/rsms/inter) and [Rubik](https://github.com/googlefonts/rubik)
  typefaces (SIL Open Font License 1.1, in `crates/chiaki-ui/assets/fonts`).

**License:** GNU AGPL v3 (see [LICENSE](LICENSE)). Code ported
from chiaki-ng keeps its `AGPL-3.0-only-OpenSSL` notice. Axolot is a modified version of
chiaki-rust, changed by the Axolot contributors since November 2026; the git history records
every change.

Anyone may share or even sell copies, but only under this same license and with the complete source code, which the buyer can then share for free. The official builds are always free.

## Disclaimer

Axolot is an unofficial fan project made **just for fun**, to enjoy our games more.

- It is **not affiliated with, endorsed by or sponsored by Sony Interactive Entertainment**.
  PlayStation, PS4, PS5, DualShock and DualSense are trademarks of Sony Interactive
  Entertainment Inc.
- It is **not affiliated with, endorsed by or sponsored by Microsoft or Nintendo**. Xbox, Xbox One
  and Xbox Series X|S are trademarks of Microsoft Corporation; Nintendo Switch is a trademark of
  Nintendo.
- It is **not affiliated with Rockstar Games or Take-Two Interactive**. Grand Theft Auto and
  GTA VI are their trademarks; we only mention the game we play.
- AMD, Radeon, FidelityFX, NVIDIA, RTX, OBS and Discord are trademarks of their owners.
- You need your own console and a legitimate account. Axolot does not bypass any
  authentication, DRM or copy protection.

## Made with AI

<p align="center">
  <img src="docs/marca/ia-en-1280x320.png" alt="Made with the help of AI: code and text written with Claude Code (Anthropic), directed by a person and tested on real hardware" width="100%">
</p>

Most of Axolot's new code and these docs were written with **AI assistance**, using
[Claude Code](https://claude.com/claude-code) (Anthropic). A person decided what to build, tested
it on real hardware and is responsible for it. Every change is visible in the git history.

## Star history

<a href="https://star-history.com/#Josue2727/Axolot&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=Josue2727/Axolot&type=Date&theme=dark">
    <img alt="Star history chart for Axolot" src="https://api.star-history.com/svg?repos=Josue2727/Axolot&type=Date">
  </picture>
</a>
