# Testing Axolot on Linux

Which distributions were tested, how, what failed and how to repeat it. Also: how the install
from a link works, what was found about passing USB devices and a GPU to a virtual machine, and
the checklist for testing on a real Linux PC.

Test dates: December 1 and 2, 2026. The table is from the development code (numbered 1.2.0 at
the time); the public link was tested afterwards with the published release, 1.0.0 beta. The
first run on a real Linux PC is in [First run on real hardware](#first-run-on-real-hardware).

## Troubleshooting

### No console is found (firewall)

Axolot finds consoles by sending a request to the local network; the console answers from its
own port (PS5: UDP 9302, PS4: UDP 987) to the local port the request left from (UDP
9303-9319). A firewall that drops incoming packets by default drops those answers and the
console never shows up, although a stream to a console added by hand works. CachyOS ships ufw
enabled this way.

Let the answers in from your own network (use your network instead of `192.168.1.0/24`):

```
sudo ufw allow proto udp from 192.168.1.0/24 to any port 9303:9319
```

With firewalld:

```
sudo firewall-cmd --permanent --add-port=9303-9319/udp && sudo firewall-cmd --reload
```

`packaging/linux/instalar.sh` says this when it sees an active firewall. With `--all-users` and
ufw it offers to add the rule itself: the question defaults to no, `--yes` does not answer it,
and `--uninstall` takes the rule back. `packaging/linux/probar-en-pc.sh` reports an active
firewall too.

### The PlayStation sign-in ends on a page that only says "redirect"

That is the right page, not an error. Copy its whole address (it starts with
`remoteplay.dl.playstation.net`), go back to Axolot and press **Paste address**.

### Saved secrets and the desktop keyring

The PlayStation tokens and the keys of each registered console are written to `settings.ini`
encrypted. The key that encrypts them is one item in the desktop keyring ("Axolot: key for the
saved secrets" in the Secret Service: KWallet, GNOME Keyring; inside Flatpak, the Secret
portal). The values in the file start with `axolot-llavero:`.

- The keyring is asked once when Axolot starts, so the desktop may ask to unlock it then.
- If it is locked and you dismiss the prompt, or there is no keyring at all, nothing is lost:
  the encrypted values stay in the file as they are and Axolot runs without the account and the
  console keys until the next start with the keyring. New secrets saved meanwhile stay in clear
  text (the file is only readable by you) and are encrypted on the first save with a keyring.
- While the keyring is not there, the account shows as signed out. Signing out or removing the
  account cannot be saved in that state; do it once the keyring is back.
- `settings.ini` from Windows cannot be opened on Linux (there it is tied to the Windows user):
  sign in and pair the consoles again.
- `AXOLOT_SIN_LLAVERO=1` makes Axolot leave the keyring alone (secrets stay as the file has
  them).

### Controller features missing (touchpad, gyroscope, adaptive triggers)

They go through hidraw, which is root-only unless a udev rule grants it. The `steam-devices` or
`game-devices-udev` package has one; so does `packaging/linux/70-axolot.rules`, which
`instalar.sh --all-users` and the distro packages install.

## Result per distribution

Each distro ran in a freshly created virtual machine (VirtualBox, headless), installing from a
link the way anyone would: `curl -fsSL <URL>/instalar.sh | sh`. "Builds" means downloading the
source, installing the dependencies and Rust, building and installing. "Prebuilt" means
installing the ready-made Axolot (built on Debian 13, glibc 2.41) on top, as an update. "Opens"
is `humo.sh`: the window appears on an X11 server with no screen (Xvfb) with software Vulkan
(lavapipe), stays alive for 10 seconds and closes on SIGTERM.

| Distro | Kernel, glibc | Builds | Opens | Prebuilt | Updates and uninstalls | Notes |
|---|---|---|---|---|---|---|
| Debian 13 | 6.12, 2.41 | yes (246 s) | yes | yes, opens | yes | FFmpeg 7.1 from the distro |
| Ubuntu 26.04 LTS | 7.0, 2.43 | yes (306 s) | yes | yes, opens | yes | |
| Fedora 45 (Cloud) | 7.2, 2.44 | yes (405 s) | yes | yes, opens | yes | bundles its own FFmpeg 7.1 |
| Arch Linux | 7.3, 2.44 | yes (338 s) | yes | yes, opens | yes | bundles its own FFmpeg 7.1 |
| CachyOS | 7.3 `-cachyos`, 2.44 | yes (340 s) | yes | yes, opens | yes | the Arch VM switched to the CachyOS repositories and kernel |
| openSUSE Tumbleweed | 7.3, 2.44 | yes (348 s) | yes | yes, opens | yes | `deps.sh` learned zypper |
| NixOS 26.11 | 6.18, 2.44 | yes (419 s), with Nix | yes | not applicable | yes (`nix-env`) | installs the Nix package, not into `~/.local` |
| Linux Mint 22.3 | 6.14, 2.39 | yes (338 s) | yes | yes, opens | yes | live session of the ISO (Cinnamon, X11); also opened on its desktop |
| Fedora CoreOS 45 (rpm-ostree) | 7.2, 2.44 | yes (460 s), in toolbox | yes, inside the container | not tested | yes | image-based system with no desktop: outside the container it lacks `libxcb`, `libxkbcommon-x11` and `libasound`, and the script says so |
| Bazzite, Fedora Silverblue | | the VM could not be installed | | | | see below |

The times are from the virtual machine (6 or 8 cores on WHP), with everything downloaded from
scratch.

### What was tested and what was not

- **Tested:** that `instalar.sh` recognizes the distro, installs what is missing (asking
  first), builds, installs for the user, adds the menu entry and the icon, that Axolot starts
  and draws its window, that running it again updates, and that `--uninstall` leaves nothing
  behind.
- **Not tested**, because a VirtualBox virtual machine has no GPU and no desktop session:
  hardware decoding (VA-API, Vulkan Video, NVDEC), Wayland with a real compositor (GNOME, KDE,
  Gamescope), sound, controllers, a capture card with smooth video, and a console over the
  network. That is what [On a real PC](#on-a-real-pc) is for.
- The install for all users (`--all-users`) is tested in CI (`probar-instalar.sh`, as root in
  containers) and once by hand in the Linux Mint VM (with sudo, including the udev rule).
- Untested: a musl distro (Alpine, Void musl). The script says so and builds from the source,
  but it was never run there.
- **Bazzite and Fedora Silverblue could not be tested.** What they share with Fedora CoreOS
  (rpm-ostree, read-only `/usr`, building inside toolbox, installing into `~/.local`) was
  tested on CoreOS. What is left is checking that their desktop ships the libraries Axolot
  loads (it should: they are full desktops with Mesa, Wayland and ALSA). What was tried:
  switching the CoreOS VM to the Bazzite image and to the Silverblue image with
  `rpm-ostree rebase` (the 350 MB `/boot` of CoreOS is too small for their kernel), and
  installing Silverblue from its ISO with a kickstart (`scripts/linux-vm/silverblue.ks`: it
  boots fine, but copying the system from the ISO ran at about 7 MB per minute in VirtualBox
  on WHP and was stopped after 40 minutes).

### On a real desktop (inside the VM)

The Linux Mint live session is a full Cinnamon desktop (X11, 1280×800, software Vulkan). Axolot
was opened there, on the VM's virtual screen, and looked at through a screenshot from
`VBoxManage controlvm ... screenshotpng`:

- The welcome screen draws correctly, with all 40 languages in their own script (Latin, Arabic,
  Hebrew, Devanagari, Tamil, Chinese, Japanese, Korean, Thai...), the desktop's window frame,
  and the first frame 1.2 seconds after starting.
- The window carries the class `io.github.Josue2727.Axolot`, the same as the `.desktop` file.
  Right after installing, the taskbar icon was a generic one: Cinnamon did not know the app
  yet, because the folder for menu entries had been created while the session was already
  open. Once it reloads its list (or after logging in again) it matches the window to the
  `.desktop` file and shows Axolot's icon. It is not a bug in the app; `instalar.sh` now says
  so when it creates that folder.
- At 1280×800 the welcome card did not fit and the **Skip** and **Next** buttons were cut off
  at the bottom. Fixed after 1.0.0 beta: the margin moved to the container and only the
  content of the step scrolls; the title and the buttons stay in view (checked in the same VM
  with a screenshot).

### What failed and was fixed

- **Tumbleweed:** `deps.sh` did not know openSUSE. It now installs what is needed with zypper.
- **NixOS:** an executable built "by hand" does not find Vulkan, Wayland or FFmpeg (there is no
  `/usr/lib`). A Nix package was written (`packaging/linux/nix`, and `flake.nix` at the root)
  and `instalar.sh` installs it with `nix-env`. When building, nixpkgs asks for the system
  AWS-LC (`AWS_LC_SYS_USE_SYSTEM`) and there is none: the package builds the one that comes
  with the crate, as on the other distros.
- **Through a pipe** (`curl | sh`) the script has no files next to it and no keyboard: it now
  downloads what it needs, asks on the terminal (`/dev/tty`) and, with no terminal, requires
  `--yes`.
- **VirtualBox 7:** the guest does not reach the PC's `127.0.0.1` through `10.0.2.2` unless
  the VM has `--nat-localhostreachable1 on`. `crear-vm.ps1` sets it.
- **Controllers without root:** in the Debian VM the controller ended up at `/dev/hidraw0`
  readable by root only. Without the `steam-devices` (or `game-devices-udev`) package the user
  cannot open a controller through hidraw. `packaging/linux/70-axolot.rules` was added
  (DualSense, DualSense Edge and DualShock 4); `instalar.sh --all-users` puts it in
  `/etc/udev/rules.d`. It still has to be tested with a DualSense.
- **Linux Mint:** the prebuilt made on Debian 13 runs on glibc 2.39 (it needs no newer
  symbols), so it also works on the Ubuntu 24.04 base.
- **Memory of the PC:** two 8 GB VMs at once left Windows out of memory. VMs are now 6 GB and
  `correr.sh` refuses to start a second one.

## Installing from a link

```
curl -fsSL <URL>/instalar.sh | sh
curl -fsSL <URL>/instalar.sh | sh -s -- --all-users    # with options
curl -fsSL <URL>/instalar.sh | sh -s -- --uninstall
```

What it does, in order:

1. Downloads `<URL>/SHA256SUMS.txt`.
2. If that release has an Axolot already built for the machine
   (`axolot-<version>-linux-x86_64.tar.gz`) and it runs here (same architecture, new enough
   glibc), it downloads that one. Otherwise (old glibc, NixOS, musl, another architecture, or
   with `--build`), it downloads the source (`axolot-<version>-fuente.tar.gz`).
3. Checks the SHA-256 of the download against `SHA256SUMS.txt`. If it does not match, it
   deletes the file and installs nothing.
4. Unpacks it in `~/.cache/axolot-instalar` and continues with that release's `instalar.sh`.
   With the source: it looks at what is missing to build, asks before installing it with the
   distro's package manager (`deps.sh`) and before installing Rust with rustup, builds and, if
   the distro has no FFmpeg 7.1, builds the small one Axolot takes along.
5. Installs for your user in `~/.local` (or, with `--all-users`, in `/usr/local`, using sudo
   only to copy).

Running the same command again updates: what was already downloaded is reused if it is what is
published, and the build (`~/.cache/axolot-instalar/target`) only redoes what changed. `--clean`
deletes that folder (about 3 GB after a build). `--dry-run` says what it would do without
changing anything. `--yes` accepts the questions (required when there is no terminal).

Special cases:

- **NixOS:** builds and installs the Nix package into your profile (`nix-env -if`). For the
  whole system, add the package from `flake.nix` to your configuration. `--uninstall` removes
  it with `nix-env -e axolot`.
- **Fedora Atomic, Bazzite and other image-based systems (rpm-ostree):** the build tools are
  not installed into the system; the build runs inside a toolbox (or distrobox) container
  named `axolot-compilar`, which shares your home folder, and Axolot ends up installed outside
  it, in `~/.local`.
- **musl:** the prebuilt is for glibc and does not run; it is built from the source.

### The URL

```
curl -fsSL https://raw.githubusercontent.com/Josue2727/Axolot/main/packaging/linux/instalar.sh | sh
```

The script comes from the main branch and finds the release by itself:

1. It looks at the latest stable release (`releases/latest/download/SHA256SUMS.txt`).
2. GitHub does not count pre-releases there. If there is no stable release, or the stable one
   has nothing for Linux, it asks the public API for the list of releases
   (`api.github.com/repos/Josue2727/Axolot/releases`, no account or token, with `sed` and
   without `jq`) and uses the newest one whose `SHA256SUMS.txt` lists a Linux build or the
   source. It only accepts files from this repository's releases. A draft does not show up in
   that list: the release has to be published.
3. The tag name does not matter (`1.0.0` or `v1.0.0`): the folder comes from the address the
   list gives.

`AXOLOT_URL` or `--from <URL>` change the folder it downloads from; then that folder is the
only one used and nothing else is searched. Without a token the API allows 60 requests per hour
per IP address, and it is only queried in step 2.

Tested with the published release (December 2, 2026, Axolot 1.0.0 beta, a pre-release with tag
`1.0.0`) on Linux Mint 22.3 and Fedora 45: it finds 1.0.0, downloads
`axolot-1.0.0-linux-x86_64.tar.gz`, checks its SHA-256 against the release's `SHA256SUMS.txt`
(the same file that lists the Windows downloads), installs, Axolot opens, running the command
again updates without downloading again, and `--uninstall` removes it.

### What each release publishes

`instalar.sh`, `axolot-<version>-fuente.tar.gz` and `axolot-<version>-linux-x86_64.tar.gz`, with
their lines in the release's `SHA256SUMS.txt`. `packaging/linux/version.sh <folder>` makes
them: it builds in release mode without leaving paths of the build machine inside the
executable, builds the FFmpeg 7.1 that goes with it (with its license) and calls
`artefactos.sh`. The source comes from `git archive` of the commit, so it is the same file on
any machine.

1.0.0 beta was built by hand in the Debian 13 VM: the executable needs glibc 2.39 or newer
(Debian 13, Ubuntu 24.04 and Linux Mint 22 onwards, Fedora, Arch, CachyOS, openSUSE
Tumbleweed). Where glibc is older, `instalar.sh` notices and builds from the source. Moving
this into `release.yml` is pending, on a base with an older glibc and recent Vulkan headers
(with old headers FFmpeg comes out without Vulkan Video).

Security: downloads are HTTPS only, and what is downloaded is checked against `SHA256SUMS.txt`,
which comes from the same site: that protects against truncated downloads or files changed on a
mirror, not against someone who controls the site. `AXOLOT_PRUEBA_HTTP=1` allows `http://` and
is only for tests with a server on the same machine.

## Repeating the tests

Everything runs headless. The VMs live in `C:\VMs\axolot-linux-<distro>`, on NAT with SSH
forwarded to `127.0.0.1`. Only one VM powered on at a time.

```
# 1. What a release would serve, and the test scripts (Git Bash):
sh packaging/linux/artefactos.sh /c/VMs/axolot-linux-servir
mkdir -p /c/VMs/axolot-linux-servir/pruebas
cp packaging/linux/deps.sh packaging/linux/humo.sh scripts/linux-vm/*.sh /c/VMs/axolot-linux-servir/pruebas/
cp /c/VMs/axolot-linux-clave/id_ed25519.pub /c/VMs/axolot-linux-servir/pruebas/clave.pub
python -m http.server 8765 --bind 127.0.0.1 -d 'C:\VMs\axolot-linux-servir' &

# 2. One VM per distro (cloud image checked against the checksum the distro publishes):
pwsh scripts/linux-vm/crear-vm.ps1 -Distro debian13 -Imagen C:/VMs/axolot-linux-imagenes/disk.raw -Puerto 2222

# 3. Power on, test and power off:
sh scripts/linux-vm/correr.sh debian13 2222
```

The server only listens on `127.0.0.1`; the guest sees it at `http://10.0.2.2:8765`. The
prebuilt is made once in the Debian VM (`artefactos.sh <folder> --binario
target/release/axolot --ffmpeg <folder from ffmpeg.sh>`) and copied to the folder being served.

Where each VM came from:

| Distro | Image | Port |
|---|---|---|
| Debian 13 | `debian-13-genericcloud-amd64.tar.xz` (cloud.debian.org), cloud-init | 2222 |
| Ubuntu 26.04 | `ubuntu-26.04-server-cloudimg-amd64.vmdk` (cloud-images.ubuntu.com), cloud-init | 2223 |
| Fedora 45 | `Fedora-Cloud-Base-Generic-45-1.4.x86_64.qcow2`, cloud-init | 2224 |
| Arch and CachyOS | `Arch-Linux-x86_64-cloudimg.qcow2` (arch-boxes), cloud-init. CachyOS publishes no cloud image: the already tested Arch VM (snapshot `arch-probado`) got the CachyOS repositories through their official script (`cachyos-repo.sh`), plus `linux-cachyos`, `cachyos-settings` and `cachyos-hooks`. It ends up with `ID=cachyos`, their x86-64-v3 packages and their kernel; it is not an install made with their installer | 2225 |
| NixOS 26.11 | Minimal ISO. It logs in by itself as `nixos`; the command that downloads the public key into `~/.ssh/authorized_keys` is typed from outside (`VBoxManage controlvm axolot-linux-nixos keyboardputstring '...'`, Enter with `keyboardputscancode 1c 9c`), and `nixos-instalar.sh` installs it to the disk over SSH | 2226 |
| openSUSE Tumbleweed | `openSUSE-Tumbleweed-Minimal-VM.x86_64-Cloud.qcow2`, cloud-init | 2227 |
| Fedora CoreOS 45 | `fedora-coreos-45.20261030.3.1-virtualbox.x86_64.ova`, with the user and the key in Ignition (`VBoxManage guestproperty set <vm> /Ignition/Config '<json>'`; in Git Bash with `MSYS_NO_PATHCONV=1`, or the path gets rewritten) | 2228 |
| Linux Mint 22.3 | Live Cinnamon ISO (there is no cloud image). Ctrl+Alt+T (`keyboardputscancode 1d 38 14 94 b8 9d`) opens a terminal and `wget -qO- http://10.0.2.2:8765/pruebas/en-vivo.sh \| sh -s -- http://10.0.2.2:8765` is typed into it: it mounts the empty disk as the home folder and allows SSH as `mint`. It was not installed to the disk | 2230 |

VirtualBox reads `.qcow2`, `.vmdk` and `.raw` directly (`clonemedium` or `convertfromraw`), so
nothing else had to be installed on Windows.

## USB and GPU in a virtual machine

What was found about testing "like the real thing" with this PC (Windows 11 Home, VirtualBox
7.2.22 on WHP, no WSL), with the MS2131 capture card (USB `345f:2131`), the controllers and the
Radeon RX 9060 XT.

### USB in VirtualBox

- **The Extension Pack is not needed.** The USB 2 and 3 controllers (EHCI and xHCI) have been
  part of the open source base package since VirtualBox 7.0: "The EHCI and XHCI USB controller
  devices are now part of the open source base package"
  ([7.0 changelog](https://www.virtualbox.org/wiki/Changelog-7.0)). In 7.2 the virtual webcam
  is too
  ([7.2 changelog](https://docs.oracle.com/en/virtualization/virtualbox/7.2/relnotes/ChangeLog.html)).
  The Extension Pack has a different license (PUEL, free only for personal or educational use:
  [Licensing FAQ](https://www.virtualbox.org/wiki/Licensing_FAQ)) and adds nothing needed here.
- While the VM uses a USB device, Windows does not see it; the manual also warns that on
  Windows a device has to be unplugged and plugged back in after creating a filter for it
  ([USB Settings](https://www.virtualbox.org/manual/topics/BasicConcepts.html)).

**Test done** (December 1, 2026, with permission): the capture card and an 8BitDo Ultimate 2
controller (`2dc8:6013`) passed to the Debian 13 VM, headless.

- How: `VBoxManage modifyvm <vm> --usb-xhci on` with the VM powered off and, once it is
  running, `VBoxManage controlvm <vm> usbattach <UUID>` with the UUID from
  `VBoxManage list usbhost`. No filters are created that way and nothing had to be unplugged.
  At the end, `usbdetach`: Windows saw both devices again in a working state. Before starting
  it was checked that Axolot, OBS and games were not running.
- Debian's "cloud" kernel has no USB support: `linux-image-amd64` had to be installed.
- **Capture card:** it shows up as USB 3 (5000M) with `uvcvideo`, `snd-usb-audio` and
  `usbhid`. `v4l2-ctl --list-formats-ext` lists YUYV and MJPG up to 3840×2160 at 18 fps,
  2560×1440 at 60 and 1920×1080 at 60.
- **Frames per second measured at 1080p** (300 frames with `v4l2-ctl --stream-mmap`): MJPEG
  60.0; YUYV 16. The virtual USB cannot carry the 124 MB/s of uncompressed YUYV: the limit is
  the VM, not the capture card. With no HDMI signal (the console was off) it delivered black
  frames, so a real picture was never seen.
- **Axolot finds it:** `axolot --capturadora --sin-obs` under Xvfb opened
  `USB3.0 Video (/dev/video0)` at 1920×1080 60 fps YUY2 and its sound (`hw:CARD=Video`,
  48 kHz), found through the same USB device. It picks YUY2, which runs at 16 fps in the VM: on
  a PC, over USB 3, it should give 60 (to be measured with `probar-en-pc.sh`).
- **Controller:** it shows up with `usbhid`, `/dev/hidraw0` and `/dev/input/js0`. The hidraw
  node was root-only (see the udev rule above). No DualSense was connected.
- What this is good for: enumeration, formats, Axolot opening the device and its sound. What
  it is not good for: smoothness and latency of uncompressed video.

### usbipd-win with WSL 2 (not installed)

- [usbipd-win](https://github.com/dorssel/usbipd-win) (GPL-3.0, version 5.3.0) passes USB
  devices to WSL 2. It installs a service, a driver and a firewall rule, and sharing each
  device (`usbipd bind`) asks for administrator permission once
  ([Microsoft's guide](https://learn.microsoft.com/windows/wsl/connect-usb),
  [project wiki](https://github.com/dorssel/usbipd-win/wiki/WSL-support)).
- The current WSL kernel (branch `linux-msft-wsl-6.18.y`, version 6.18.64.1 from November 23,
  2026) already ships as modules what a UVC capture card needs: `CONFIG_USB_VIDEO_CLASS=m`,
  `CONFIG_VIDEO_DEV=m`, `CONFIG_SND_USB_AUDIO=m`, `CONFIG_USBIP_VHCI_HCD=m`, plus
  `CONFIG_HIDRAW=y`, `CONFIG_USB_HID=m` and `CONFIG_INPUT_JOYDEV=m`
  ([config-wsl](https://github.com/microsoft/WSL2-Linux-Kernel/blob/linux-msft-wsl-6.18.y/arch/x86/configs/config-wsl)).
  No custom kernel would be needed. What it lacks: `CONFIG_HID_PLAYSTATION` and
  `CONFIG_HID_SONY`, so a DualSense would only be visible through generic hidraw.
- It means installing WSL 2 and usbipd-win on the system: not done. It remains an option.

### GPU

- **Passing the graphics card to a VM is not possible on this PC.** VirtualBox removed PCI
  passthrough in 6.1, and it only ever existed with a Linux host: "Linux host: Drop PCI
  passthrough, the current code is too incomplete"
  ([6.1 changelog](https://www.virtualbox.org/wiki/Changelog-6.1)). Windows 11 Home does not
  have Hyper-V's device assignment either. VirtualBox VMs are left with software Vulkan: good
  for installing, starting and looking at the interface, not for decoding on a GPU.
- **WSL 2 does share the GPU** (GPU-PV, `/dev/dxg`), but not through the Linux drivers: OpenGL
  and VA-API go through Mesa on top of Direct3D 12. With `LIBVA_DRIVER_NAME=d3d12` it decodes
  H.264 and HEVC (Main and Main10) on the Windows GPU; AMD from the Radeon RX 5000 series with
  Adrenalin 23.3.1
  ([Microsoft's announcement](https://devblogs.microsoft.com/commandline/d3d12-gpu-video-acceleration-in-the-windows-subsystem-for-linux-now-available/)).
  Axolot's VA-API decoder could be tested there with the RX 9060 XT. Axolot's window needs
  Vulkan, which in WSL would be `dzn` (Vulkan on Direct3D 12, from Mesa): no official source
  was found saying it is enough for the interface or for Vulkan Video, so it would have to be
  tried. There is no DRM/KMS, no RADV and no FreeSync: it is not the path a Linux PC uses.

### Conclusion

1. GPU, capture card with smooth video, controllers and a console: on the real PC with CachyOS
   (below).
2. Installing and starting on many distros: the VirtualBox VMs (above).
3. USB enumeration on Linux without rebooting: VirtualBox's xHCI, with nothing to install.
4. VA-API on Direct3D 12 without rebooting: WSL 2 with usbipd-win, if it is ever worth
   installing.

## On a real PC

For a PC with its own graphics card. None of this could be tested in the VMs.

### First run on real hardware

December 2, 2026: Intel Core Ultra 7 265K with a Radeon RX 9060 XT, CachyOS (kernel 7.3,
glibc 2.44), KDE Plasma 6.8 on Wayland, Mesa 26.3. Axolot built from the source and installed
for the user with `instalar.sh`.

Automatic checks: `probar-en-pc.sh` with everything ok (RADV and VA-API on both GPUs with H.264
High, HEVC Main and Main10; Vulkan Video decode; the MS2131 capture card at 1080p with 59.45
fps in YUYV and 60.01 in MJPEG over real USB 3; an 8BitDo controller on hidraw, open to the
user), `probar-instalar.sh` and `cargo test --workspace --exclude chiaki-xbox` (1437 passed).

| Checked by eye | Result |
|---|---|
| Opens on Wayland (KDE) | ok: first screen in about 0.2 s |
| Test stream on the GPU path (`CHIAKI_UI_FAKE_STREAM=1`) | ok: smooth, HUD on top |
| Capture card (`--capturadora --sin-obs`) | ok: 1920×1080 60 fps YUY2, smooth; sound, mute and volume ok (the 10 ms audio blocks were refused and the fallback to the default blocks worked) |
| Capture viewer menu, colors, sharpness | ok |
| PlayStation sign-in through the system browser | ok, once it was clear that the "redirect" page is the right one |
| Pairing a PS5 | ok |
| PS5 stream over the wired network | ok: 1920×1080 at 60 fps H.264, VA-API on the RX 9060 XT, 3.4 ms average decode, no video packet lost, sound and controller ok |
| Closing the window | ok: no process left |

What that run found, all fixed afterwards: ufw dropping the discovery answers (see
[Troubleshooting](#troubleshooting)); `probar-en-pc.sh` not seeing an active ufw and naming the
wrong FFmpeg; the hardware detection not knowing what the GPU decodes, so the recommended
settings stayed at H.264 (it now asks VA-API); an ERROR line about a GPU sink that does not
exist on Linux; and a relative `DESTDIR` in `ffmpeg.sh`.

Since then Axolot uses the distribution's FFmpeg when it is 7.1, 8 or 9 and decodes H.264 and
HEVC, and the bundled 7.1 only as a fallback; on CachyOS (FFmpeg 9) the bundled one is not
needed.

Not checked yet on real hardware: a DualSense over USB and Bluetooth (touchpad, gyroscope,
haptics, adaptive triggers), HEVC, 4K and HDR streams, the Intel GPU for decoding, sharpness in
a real stream, recording and clips with OBS, the screen staying on while only the controller is
used, and Gamescope.

### 1. The automatic report

```
sh packaging/linux/probar-en-pc.sh
```

It changes nothing, opens no windows, makes no sound and sends nothing over the network. It
writes `axolot-informe-<date>.txt` (without the user name) with:

- the graphics cards and whether your user can use `/dev/dri/renderD*`;
- Vulkan: which GPU it sees, and whether it offers Vulkan Video (`VK_KHR_video_decode_h264`
  and `_h265`);
- VA-API on each GPU: whether it decodes H.264, HEVC and 10-bit HEVC;
- the libraries Axolot loads (Vulkan, Wayland, Opus, libva, SDL3, FFmpeg 7.1);
- the capture card: formats and, reading 180 frames of each at 1080p, the real frames per
  second in YUYV and in MJPEG, and its sound card;
- the controllers on hidraw and whether your user can open them (if not, a udev rule is
  missing: the `steam-devices` or `game-devices-udev` package);
- the sound server, `net.core.rmem_max` and whether a firewall is active.

Run it with the capture card plugged in and receiving a signal from the console, and the
DualSense connected. Tools it uses when present: `vulkaninfo` (vulkan-tools), `vainfo`
(libva-utils) and `v4l2-ctl` (v4l-utils).

### 2. Install

```
sh packaging/linux/instalar.sh --dependencies
```

For all users (`--all-users`) it also installs `/etc/sysctl.d/60-axolot.conf`, which raises the
network buffer for the video, and the udev rule for the controllers.

### 3. What has to be checked by eye

| What | How | What to note |
|---|---|---|
| Opens on Wayland | open Axolot from the menu, on KDE or GNOME | whether the window and the title bar look right, and scaling on a HiDPI monitor |
| Gamescope | `gamescope -f -- axolot` | whether it opens full screen and responds to the controller |
| Test video on the GPU | `CHIAKI_UI_FAKE_STREAM=1 axolot` | whether it is smooth, with the HUD on top; compare with `AXOLOT_VIDEO=cpu` |
| Capture card | Home → Play through the capture card, or `axolot --capturadora --sin-obs` | picture at 1080p60, latency by eye, sound, F4 (statistics: frames per second and format), F2 (colors), F5 (sharpness), Tab (menu) |
| Capture card, sound busy | if there is no sound: `axolot --capturadora --audio pipewire` | whether it plays that way |
| DualSense over USB and Bluetooth | Settings → controllers, and inside a stream | buttons, touchpad, gyroscope, rumble, adaptive triggers |
| 8BitDo and others | the same | whether it is recognized (SDL3) |
| PS5 over the local network | sign in to PSN, pair the console, connect | whether it is found automatically, 1080p60, which decoder is used (HUD: VA-API, Vulkan or software), HEVC and HDR if applicable |
| Integrated GPU | Settings → Video → pick the Intel GPU | whether it decodes with it |
| Sharpness and picture settings | Extras → Picture and performance, in a stream | that it is visible and does not lower the frame rate |
| Recording and clips | with OBS open, F9 | that the clip lands in Videos |
| The screen stays on | play for 15 minutes with only the controller | |
| Closing | Ctrl+Q and closing the window | that no process is left behind (`pgrep axolot`) |

The improvements that depend on Windows drivers (AMD frame generation, RTX Video) do not exist
on Linux; the full list is in `CAPTURADORA-LINUX.md` and `VIDEO-GPU-LINUX.md`.

## Pending

- Build the Linux artifacts in `release.yml` (`version.sh`), with the prebuilt made on an older
  glibc; today they are made by hand in the Debian 13 VM.
- The in-app updater on Linux (today it only opens the release page): not done.
- The saved secrets in the keyring: done and tested with a fake keyring; the round trip with a
  real one is a test to run by hand in a desktop session
  (`cargo test -p chiaki-settings -- --ignored de_verdad`), and the first start with a real
  KWallet or GNOME Keyring still has to be looked at.
- Test on a musl distro, and Bazzite or Fedora Silverblue on real hardware.
- Everything in [On a real PC](#on-a-real-pc).
