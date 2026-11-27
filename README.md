<p align="center">
  <img src="docs/marca/banner-1280x640.png" alt="Axolot — PS5 & PS4 Remote Play, written in Rust" width="100%">
</p>

# Axolot

**Axolot** is a PS5/PS4 Remote Play client for **Windows x64**, written in Rust. It is a fork of
[chiaki-rust](https://github.com/muentzee/chiaki-rust) (muentzee's from-scratch Rust port of
[chiaki-ng](https://github.com/chiaki-ng/chiaki-ng)). On top of that, it adds a capture-card viewer,
OBS clips, recording and live streaming, and Discord presence. It also ports chiaki-ng's latest
stream-stability fixes.

> Leer en español: [más abajo](#en-español).

## What it adds

| | |
|---|---|
| **Capture-card viewer** | Plays a USB HDMI capture card in a low-latency window with AMD FidelityFX CAS sharpening and a quick menu (Tab or Select+RB). The menu covers screenshots, a private overlay and stats (F4). |
| **Controller mode** | While you watch the capture card, an Xbox or 8BitDo pad on the PC drives the console through Remote Play with the video turned off. Select combos give you PS, Create and the touchpad, and an optional fix straightens crooked sticks. |
| **Clips and recording** | Uses OBS (obs-websocket). F9 saves the last 30 s to 5 min, and you can record a full session. Each clip can also get a vertical 1080×1920 TikTok/Shorts version, a 1440p YouTube version, and local subtitles with whisper.cpp. |
| **Live streaming** | «Go live» from the menu or the Remote Play panel. Twitch, YouTube, Kick, TikTok or your own server is set up in OBS, and the stream uses the GPU encoder that matches your recording one. |
| **Discord** | Rich Presence with the game you are playing. |
| **Stability** | chiaki-ng's Oct–Nov 2026 fixes: lost-IDR recovery, a 1024-packet resend buffer, steady mic bitrate, wakeup resend, PS5 adaptive-trigger effects, STUN parsing and the reorder-queue fix. It also fixes a phantom packet-loss spike every ~655 s, and adds a «touchpad touch» switch for games that react to resting a thumb on the touchpad. |

Everything from chiaki-rust is still here: discovery and registration, LAN and PSN (internet)
remote play, DualSense haptics and adaptive triggers, microphone, NVIDIA VSR and the OBS virtual
camera. See [docs/UPSTREAM-README.md](docs/UPSTREAM-README.md) for those features and for the
architecture.

## Requirements

- Windows 10/11 x64 and a DirectX 11 GPU.
- A PS5 or PS4 and an account that can use Remote Play.
- Optional: [OBS Studio](https://obsproject.com/) 30 or newer for clips, recording and streaming,
  and a UVC capture card (1080p60) for the viewer.

## Build

```
cargo build --release
cargo test --workspace
```

FFmpeg 7.1 (shared win64 build) and Opus are loaded at runtime from next to the exe. The `CHIAKI_FFMPEG_DIR` and `CHIAKI_OPUS_DIR` variables point the tests at them.
`scripts/build-portable-zip.ps1` builds the portable layout.

## Credits and license

Axolot is a modified version of chiaki-rust, changed by the Axolot contributors since
November 2026. Everything after upstream commit `7b95e82` is ours, and the git history records
every change.

It is licensed under the **GNU AGPL v3**, like chiaki-rust and chiaki-ng (see [LICENSE](LICENSE)).
The code ported from chiaki-ng keeps its `AGPL-3.0-only-OpenSSL` notice. It owes everything to
[chiaki-rust](https://github.com/muentzee/chiaki-rust),
[chiaki-ng](https://github.com/chiaki-ng/chiaki-ng) and the original
[Chiaki](https://github.com/thestr4ng3r/chiaki).

The sharpening uses AMD FidelityFX CAS (MIT), with the notice kept in the shader sources.
Subtitles use [whisper.cpp](https://github.com/ggml-org/whisper.cpp) (MIT), which is not
bundled. The logo and mascot were drawn for this project with PhotoCraft; their sources are in
[docs/marca](docs/marca).

**Disclaimer:** this project is not affiliated with or endorsed by Sony Interactive
Entertainment. PlayStation, PS4, PS5 and DualSense are trademarks of Sony Interactive
Entertainment Inc. You need your own console and a legitimate account, and this client does not
bypass any authentication.

## En español

**Axolot** es un cliente de Remote Play para PS5/PS4 en Windows, escrito en Rust (fork de
chiaki-rust). Sobre eso añade:

- **Visor de capturadora** de baja latencia, con nitidez CAS de AMD.
- **Modo mando:** el mando del PC llega a la consola por Remote Play mientras ves la capturadora.
- **Clips de OBS** con duración a elegir (F9) y **grabación** de la partida.
- **Versiones para TikTok y YouTube** de cada clip, con subtítulos locales.
- **Directo** a Twitch, YouTube, Kick o TikTok a través de OBS.
- **Presencia en Discord.**
- **Arreglos de estabilidad** recientes de chiaki-ng.
