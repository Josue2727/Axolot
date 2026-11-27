# Axolot on NVIDIA GeForce RTX

**English** · [Español](NVIDIA.es.md)

Everything here uses only the NVIDIA driver: no SDK, no extra DLLs, nothing to download.
**Axolot sets it up by itself:** the first time it opens on a PC whose GPU has RTX Video, it turns
on super resolution and HDR (in Remote Play and in the viewer). After that, whatever you choose in
Settings or with F7/F8 stays. Without an NVIDIA card (or with an old driver) it stays off and
Settings says why.

## What Axolot uses

| Feature | Where | How to turn it on |
|---|---|---|
| **RTX Video Super Resolution** | Remote Play and the capture-card viewer | Remote Play: **Settings → Video → NVIDIA RTX Video Super Resolution**. Viewer: **F7** or the quick menu |
| **RTX Video HDR** (SDR → HDR) | Remote Play and the capture-card viewer, on a screen with Windows HDR on | Remote Play: **Settings → Video → NVIDIA RTX Video HDR**. Viewer: **F8** or the quick menu |

These are the same features VLC, mpv and Chrome use: the NVIDIA extension of the Direct3D 11
video processor. In Remote Play the video now stays on the GPU (D3D11VA decoding, no copy to
system memory), unlike NVIDIA VSR with Maxine, which forced the CUDA decoder and needed the
Video Effects SDK. Maxine is still there as a backup.

**Requirements:** a GeForce RTX card, driver 530 or newer for super resolution and 545 or newer
for HDR. HDR also needs **Windows HDR** turned on for that screen.

**NVIDIA App settings.** The driver decides the quality and can be turned off there:
**NVIDIA App → System → Video → RTX Video Enhancement** (*Super Resolution*, quality Auto or 1–4,
and *High Dynamic Range*). NVIDIA doesn't let apps read or change these settings. Axolot checks
when it opens whether super resolution really changes the picture, and if it's off in the NVIDIA
App, **Settings → Video** says so and where to turn it on.

**When it acts**
- Super resolution only when the window is bigger than the video, for example 1080p on a 1440p
  or 4K screen. At the same size it does nothing.
- HDR only while the window is on a screen with Windows HDR on. Move the window to an SDR
  screen and it goes back to SDR by itself.
- Remote Play's badge says «RTX VSR», «RTX HDR» or «RTX VSR · HDR» while it acts. The viewer's
  quick menu says «On», «Screen without HDR», «NVIDIA RTX only», and so on.

**Measured on an RTX 5070 Ti (driver 621.40)**

| | GPU time per frame |
|---|---|
| 720p → 1440p with super resolution | about 0.8–2 ms (0.1 ms without it) |
| 1080p → 4K with super resolution | about 1–2 ms; the driver works in parallel, so the time varies |
| 1080p SDR → HDR10 | about 0.5–0.7 ms |

No frame of delay is added: each frame is processed when it arrives.

## PS5 HDR in Remote Play

With **Settings → Stream → Codec → H265 HDR**, the PS5 sends real HDR10 (10-bit HEVC, PQ,
BT.2020). Axolot used to refuse that codec. Now:

- The GPU decodes it in 10 bits (D3D11VA, P010) and Axolot shows it **as is in HDR10** when the
  window is on a display with Windows HDR turned on.
- On a display **without HDR**, it tone-maps to SDR: HDR reference white (203 nits) becomes the
  display's white, shadows and midtones don't change, and only highlights are compressed. It
  doesn't look washed out.
- With RTX Video, **super resolution also works on HDR** (without "RTX Video HDR", which is for
  SDR). Maxine (the VFX SDK) is SDR only, so it isn't used with H265 HDR.
- If video output is set to "CPU", Axolot asks the console for SDR and says so: HDR needs the GPU
  video path.
- The virtual camera stays 8-bit: with HDR, OBS or Discord see it dimmer.

Games that aren't HDR arrive in SDR even with the H265 HDR codec; Axolot notices on every frame.

## Two graphics cards (integrated + dedicated)

Axolot now picks the **high-performance GPU on purpose** for Remote Play and the viewer.
Before, it took the first GPU on the list, and Windows can put the integrated one first (for
example with the app set to «Power saving» in Windows graphics settings). Then decoding, AMD
features and RTX Video would run on the wrong GPU.

**Settings → Video** says which GPU Axolot uses, which one it doesn't use, and whether RTX Video
and AMD VideoSR are available. To force a GPU for a test, set the variable `AXOLOT_GPU` to
`nvidia`, `amd`, `intel` or part of the name.

## Bugs fixed for NVIDIA

- **Remote Play with D3D11VA was black.** The GPU-to-GPU copy assumed one subresource per NV12
  plane. In D3D11, subresource *N* of an NV12 array is the whole slice *N*. With FFmpeg on an RTX
  5070 Ti, slices 16 to 19 of 20 are used, so the copy fell outside the array and copied nothing.
- **The virtual camera (OBS) failed on every frame** with D3D11VA, for the same reason. It also
  read the COM pointer wrongly.
- **Uploading from the CPU (test mode, software decoding) left out the color** on NVIDIA.

`crates/chiaki-render/tests/d3d11va_copia.rs` checks all three paths with real decoding on the
GPU.

## What we looked at and don't use

**DLSS** (Super Resolution, Frame Generation, Ray Reconstruction, any version). It needs data
from the game engine. NVIDIA's Streamline guide says: *"DLSS requires depth, motion vectors,
render-res input color and final-res output color buffers"*. Frame Generation also needs depth,
motion vectors, a HUD-less image and camera data. Axolot only receives video, so DLSS can't
work here.

**Reflex** (NvAPI `SetSleepMode`, `Sleep`, latency markers). It reduces the render queue when
the GPU is the bottleneck. Axolot isn't GPU-bound and already queues at most one frame. We
measured a copy of the Remote Play sink: 60 fps on a 240 Hz screen with RTX VSR on every frame,
running each mode twice in a different order. From frame arrival to the GPU finishing, the
median was 0.38–0.43 ms in every mode (off, low latency + Boost + Sleep, Boost only), with p95
between 2.5 and 4.6 ms. The difference is noise, so Reflex isn't included.

**NVIDIA Optical Flow FRUC (NvOFFRUC)**, the NVIDIA equivalent of «AMD smoothness». Not built
yet, for three reasons:
- **License:** the SDK license forbids using it in a way that puts it under an open-source
  license and requires an agreement with each user. So `NvOFFRUC.dll` can't ship in Axolot's
  zip; each user would download it.
- **Download:** it needs an NVIDIA Developer account.
- **Hardware:** the latest version (5.0, 2023) says «Turing and newer» but doesn't name RTX 50.
If it gets built, Axolot would look for the DLL in a folder chosen by the user.

**Maxine Video Frame Generation** (Video Effects SDK). It is AI frame interpolation for Ada and
Blackwell. It ships through NGC with an API key, carries TensorRT and runs on CUDA. That's too
heavy and too hard to redistribute for Axolot.

**What [Veyra-NRVideo](https://github.com/Likely7/Veyra-NRVideo) uses** (a Direct3D 12 capture
viewer). We read its code in November 2026:
- Super resolution and HDR with the **RTX Video SDK** (NGX) and Maxine, and frame generation with
  Maxine VFG or DLSS-FG fed by the driver's Optical Flow. All three ship proprietary NVIDIA DLLs
  in its release, some of them modified. Axolot uses the D3D11 video processor, which comes with
  the driver and takes HDR10 (P010) directly, without the SDR "proxy" Veyra needs.
- **Driver patches**: it spoofs the GPU architecture and hooks DLLs to unlock frame generation on
  RTX 30/40. Not copied.
- Process settings: no EcoQoS, 1 ms timer, MMCSS and high priority. Axolot already had them
  (`chiaki-plus::rendimiento`, the viewer and startup).
- Ideas left for later if needed: measuring live present latency with `GetFrameStatistics`, and
  repairing the driver's G-SYNC profile for windows.

## NVIDIA Smooth Motion

Smooth Motion is driver frame generation (RTX 50 since driver 572.16, RTX 40 since 581.08) for
DirectX 11/12 games. It needs no code: it is turned on per program in the NVIDIA App. NVIDIA
only documents it for «compatible games», never for video apps, and nothing tells an app
whether it is on.

To try it with the capture-card viewer:
1. **NVIDIA App → Graphics → Program settings → Add** → `axolot.exe`.
2. Turn on **Smooth Motion** for it.
3. Open the viewer at full screen (F11) with a 30 fps game and turn on the stats (F4).
4. If it works you'll see more motion steps, with some delay and artifacts in fast scenes, as in
   games.

Don't use it together with AMD smoothness, and if it looks bad, turn it off. Axolot only
presents when a frame arrives, which is not what Smooth Motion expects from a game.

**Axolot can't turn it on by itself.** We tried writing the `axolot.exe` profile in the driver
through NvAPI, as the NVIDIA App does. The driver protects those settings: it asks for
administrator rights, and on driver 621.40 the setting that turns it on isn't even among the ones
it knows. That's why you turn it on by hand in the NVIDIA App.

## If something doesn't work

The log (`data\log`) says what happened. Look for lines with:
- `GPU en uso` and `GPU-Sink: GPU`: which GPU and driver are in use.
- `RTX Video disponible` / `RTX Video apagado`: whether the driver has it, or why it turned off.
- `GPU-Sink: RTX Video 1920×1080 → 3840×2160`: what it is doing.
- `swapchain en HDR10` / `en SDR`: switches between HDR and SDR.
