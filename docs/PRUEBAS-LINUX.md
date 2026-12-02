# Pruebas de Axolot en Linux

Qué distribuciones se probaron, cómo, qué falló y cómo repetirlo. También: cómo se instala
desde un enlace, lo que se averiguó sobre pasar USB y GPU a una máquina virtual, y la lista para
probarlo en una PC con Linux de verdad.

Fecha de las pruebas: 1 y 2 de diciembre de 2026. La tabla es del código en desarrollo
(entonces numerado 1.2.0); el enlace público se probó después con la versión publicada, la
1.0.0 beta.

## Resultado por distribución

Cada distro en una máquina virtual recién creada (VirtualBox, sin ventana), instalando desde un
enlace como lo haría cualquiera: `curl -fsSL <URL>/instalar.sh | sh`. «Compila» es bajar el
código, instalar las dependencias y Rust, compilar e instalar. «Compilado» es instalar el
Axolot ya compilado (hecho en Debian 13, glibc 2.41) encima, como actualización. «Abre» es
`humo.sh`: la ventana aparece en un X11 sin pantalla (Xvfb) con Vulkan por software (lavapipe),
sigue viva 10 segundos y se cierra con SIGTERM.

| Distro | Kernel, glibc | Compila | Abre | Compilado | Actualiza y desinstala | Notas |
|---|---|---|---|---|---|---|
| Debian 13 | 6.12, 2.41 | sí (246 s) | sí | sí, abre | sí | FFmpeg 7.1 de la distro |
| Ubuntu 26.04 LTS | 7.0, 2.43 | sí (306 s) | sí | sí, abre | sí | |
| Fedora 45 (Cloud) | 7.2, 2.44 | sí (405 s) | sí | sí, abre | sí | lleva su FFmpeg 7.1 |
| Arch Linux | 7.3, 2.44 | sí (338 s) | sí | sí, abre | sí | lleva su FFmpeg 7.1 |
| CachyOS | 7.3 `-cachyos`, 2.44 | sí (340 s) | sí | sí, abre | sí | la VM de Arch pasada a los repos y al kernel de CachyOS |
| openSUSE Tumbleweed | 7.3, 2.44 | sí (348 s) | sí | sí, abre | sí | `deps.sh` aprendió zypper |
| NixOS 26.11 | 6.18, 2.44 | sí (419 s), con Nix | sí | no aplica | sí (`nix-env`) | se instala el paquete de Nix, no en `~/.local` |
| Linux Mint 22.3 | 6.14, 2.39 | sí (338 s) | sí | sí, abre | sí | sesión en vivo del ISO (Cinnamon, X11); también se abrió en su escritorio |
| Fedora CoreOS 45 (rpm-ostree) | 7.2, 2.44 | sí (460 s), en toolbox | sí, dentro del contenedor | no se probó | sí | sistema por imágenes sin escritorio: fuera del contenedor le faltan `libxcb`, `libxkbcommon-x11` y `libasound`, y el script lo avisa |
| Bazzite, Fedora Silverblue | | no se pudo instalar la VM | | | | ver abajo |

Los tiempos son de la máquina virtual (6 u 8 núcleos sobre WHP), con todo bajado de cero.

### Lo que se probó y lo que no

- **Sí:** que `instalar.sh` reconoce la distro, instala lo que falta (preguntando), compila,
  instala para el usuario, deja la entrada del menú y el ícono, que Axolot arranca y dibuja su
  ventana, que correrlo otra vez actualiza y que `--desinstalar` no deja nada.
- **No**, porque una máquina virtual de VirtualBox no tiene GPU ni sesión de escritorio:
  decodificación por hardware (VA-API, Vulkan Video, NVDEC), Wayland con un compositor de verdad
  (GNOME, KDE, Gamescope), sonido, mandos, capturadora con video fluido y una consola por la red.
  Eso es lo de [En una PC de verdad](#en-una-pc-de-verdad).
- La instalación para todos (`--todos`) se prueba en el CI (`probar-instalar.sh`, como root en
  contenedores), no en estas máquinas virtuales.
- Sin probar: una distro con musl (Alpine, Void musl). El script lo dice y compila desde el
  código, pero no se corrió.
- **Bazzite y Fedora Silverblue no se pudieron probar.** Lo que comparten con Fedora CoreOS
  (rpm-ostree, `/usr` de solo lectura, compilar dentro de toolbox, instalar en `~/.local`) sí
  quedó probado en CoreOS. Lo que falta es ver que su escritorio trae las bibliotecas que
  Axolot carga (deberían: son escritorios completos con Mesa, Wayland y ALSA). Qué se intentó:
  pasar la VM de CoreOS a la imagen de Bazzite y a la de Silverblue con `rpm-ostree rebase`
  (el `/boot` de 350 MB de CoreOS no alcanza para su kernel), e instalar Silverblue desde su
  ISO con un kickstart (`scripts/linux-vm/silverblue.ks`: arranca bien, pero copiar el sistema
  desde el ISO iba a unos 7 MB por minuto en VirtualBox sobre WHP y se cortó a los 40 minutos).

### En un escritorio de verdad (dentro de la VM)

La sesión en vivo de Linux Mint es un escritorio Cinnamon completo (X11, 1280×800, Vulkan por
software). Axolot se abrió ahí, en la pantalla virtual de la VM, y se miró con una captura de
`VBoxManage controlvm ... screenshotpng`:

- La pantalla de bienvenida se dibuja bien, con los 40 idiomas en su escritura (latín, árabe,
  hebreo, devanagari, tamil, chino, japonés, coreano, tailandés...), el marco de la ventana del
  escritorio y el primer fotograma 1,2 segundos después de arrancar.
- La ventana lleva la clase `io.github.Josue2727.Axolot`, la misma del `.desktop`. Recién
  instalado, el ícono de la barra de tareas salió genérico: Cinnamon todavía no conocía la app,
  porque la carpeta de entradas del menú se había creado con la sesión ya abierta. Al recargar
  su lista (o al volver a entrar) asocia la ventana con el `.desktop` y muestra el ícono de
  Axolot. No es un fallo de la app; `instalar.sh` ahora lo avisa cuando crea esa carpeta.
- A 1280×800 la tarjeta de bienvenida no cabía entera y los botones **Skip** y **Next**
  quedaban cortados por abajo. Arreglado después de la 1.0.0 beta: el margen pasó al
  contenedor y solo se desplaza el contenido del paso; el título y los botones se quedan a la
  vista (visto en la misma VM con una captura).

### Lo que falló y se arregló

- **Tumbleweed:** `deps.sh` no conocía openSUSE. Ahora instala lo necesario con zypper.
- **NixOS:** un ejecutable compilado «a mano» no encuentra Vulkan, Wayland ni FFmpeg (no hay
  `/usr/lib`). Se hizo un paquete de Nix (`packaging/linux/nix`, y `flake.nix` en la raíz) y
  `instalar.sh` lo instala con `nix-env`. Al compilar, nixpkgs pide el AWS-LC del sistema
  (`AWS_LC_SYS_USE_SYSTEM`) y no lo hay: el paquete compila el que trae el crate, como en las
  demás distros.
- **Por una tubería** (`curl | sh`) el script no tiene archivos al lado ni teclado: ahora baja
  lo que necesita, pregunta en la terminal (`/dev/tty`) y, si no hay terminal, pide `--yes`.
- **VirtualBox 7:** el invitado no llega al `127.0.0.1` de la PC por `10.0.2.2` si la VM no
  tiene `--nat-localhostreachable1 on`. `crear-vm.ps1` ya lo pone.
- **Mandos sin ser root:** en la VM de Debian el mando quedó en `/dev/hidraw0` solo para root.
  Sin el paquete `steam-devices` (o `game-devices-udev`) el usuario no puede abrir un mando por
  hidraw. Se agregó `packaging/linux/70-axolot.rules` (DualSense, DualSense Edge y DualShock 4),
  que `instalar.sh --todos` pone en `/etc/udev/rules.d`. Falta probarla con un DualSense.
- **Linux Mint:** el compilado hecho en Debian 13 corre en glibc 2.39 (no pide símbolos más
  nuevos), así que sirve también en la base de Ubuntu 24.04.
- **Memoria de la PC:** dos VMs de 8 GB a la vez dejaron Windows sin memoria. Ahora las VMs son
  de 6 GB y `correr.sh` no deja encender dos.

## Instalar desde un enlace

```
curl -fsSL <URL>/instalar.sh | sh
curl -fsSL <URL>/instalar.sh | sh -s -- --todos        # con opciones
curl -fsSL <URL>/instalar.sh | sh -s -- --desinstalar
```

Qué hace, en orden:

1. Baja `<URL>/SHA256SUMS.txt`.
2. Si esa versión trae un Axolot ya compilado para la máquina
   (`axolot-<versión>-linux-x86_64.tar.gz`) y corre aquí (misma arquitectura, glibc suficiente),
   baja ese. Si no (glibc vieja, NixOS, musl, otra arquitectura, o con `--compilar`), baja el
   código (`axolot-<versión>-fuente.tar.gz`).
3. Comprueba el SHA-256 de lo bajado contra `SHA256SUMS.txt`. Si no coincide, lo borra y no
   instala nada.
4. Lo desempaqueta en `~/.cache/axolot-instalar` y sigue con el `instalar.sh` de esa versión.
   Con el código: mira qué falta para compilar, pregunta antes de instalarlo con el gestor de
   paquetes de la distro (`deps.sh`) y antes de instalar Rust con rustup, compila y, si la
   distro no trae FFmpeg 7.1, compila el mínimo que Axolot lleva.
5. Instala para tu usuario en `~/.local` (o con `--todos` en `/usr/local`, con sudo solo para
   copiar).

Correr la misma orden otra vez actualiza: lo ya bajado se reutiliza si es lo publicado, y la
compilación (`~/.cache/axolot-instalar/target`) solo rehace lo que cambió. `--limpiar` borra esa
carpeta (unos 3 GB tras compilar). `--simular` dice qué haría sin cambiar nada. `--yes` acepta
las preguntas (hace falta si no hay terminal).

Casos aparte:

- **NixOS:** compila e instala el paquete de Nix en tu perfil (`nix-env -if`). Para todo el
  sistema, se agrega el paquete del `flake.nix` a la configuración. `--desinstalar` lo quita con
  `nix-env -e axolot`.
- **Fedora Atomic, Bazzite y otras por imágenes (rpm-ostree):** las herramientas para compilar
  no se instalan en el sistema; se compila dentro de un contenedor de toolbox (o distrobox)
  llamado `axolot-compilar`, que comparte tu carpeta personal, y Axolot queda instalado fuera,
  en `~/.local`.
- **musl:** el compilado es para glibc y no corre; se compila desde el código.

### La URL

```
curl -fsSL https://raw.githubusercontent.com/Josue2727/Axolot/main/packaging/linux/instalar.sh | sh
```

El script sale de la rama principal y busca solo la versión:

1. Mira la última versión estable (`releases/latest/download/SHA256SUMS.txt`).
2. GitHub no cuenta ahí las versiones de prueba (pre-release). Si no hay estable, o la estable
   no trae nada para Linux, pide la lista de versiones a la API pública
   (`api.github.com/repos/Josue2727/Axolot/releases`, sin cuenta ni token, con `sed` y sin
   `jq`) y usa la más nueva cuyo `SHA256SUMS.txt` liste un compilado de Linux o el código.
   Solo acepta archivos de las versiones de este repositorio. Un borrador no aparece en esa
   lista: la versión tiene que estar publicada.
3. El nombre del tag no importa (`1.0.0` o `v1.0.0`): la carpeta sale de la dirección que da
   la lista.

`AXOLOT_URL` o `--desde <URL>` cambian la carpeta de donde se baja; entonces manda esa carpeta
y no se busca en otro lado. Sin token, la API deja 60 consultas por hora por dirección IP, y
solo se consulta en el paso 2.

Probado con la versión publicada (2 de diciembre de 2026, Axolot 1.0.0 beta, pre-release con
tag `1.0.0`), en Linux Mint 22.3 y Fedora 45: encuentra la 1.0.0, baja
`axolot-1.0.0-linux-x86_64.tar.gz`, comprueba su SHA-256 contra el `SHA256SUMS.txt` de la
versión (el mismo que lleva los archivos de Windows), instala, Axolot abre, repetir la orden
actualiza sin volver a bajar y `--desinstalar` lo quita.

### Lo que publica cada versión

`instalar.sh`, `axolot-<versión>-fuente.tar.gz` y `axolot-<versión>-linux-x86_64.tar.gz`, con sus
líneas en el `SHA256SUMS.txt` de la versión. Los arma `packaging/linux/version.sh <carpeta>`:
compila en release sin dejar rutas de la máquina dentro del ejecutable, compila el FFmpeg 7.1
que va con él (con su licencia) y llama a `artefactos.sh`. El código sale de `git archive` del
commit, así que es el mismo archivo en cualquier máquina.

La 1.0.0 beta se compiló a mano en la VM de Debian 13: el ejecutable pide glibc 2.39 o más
nueva (Debian 13, Ubuntu 24.04 y Linux Mint 22 en adelante, Fedora, Arch, CachyOS, openSUSE
Tumbleweed). Donde la glibc es más vieja, `instalar.sh` lo nota y compila desde el código.
Falta pasarlo a `release.yml`, sobre una base con glibc más vieja y cabeceras de Vulkan nuevas
(con las viejas el FFmpeg sale sin Vulkan Video).

Seguridad: solo se baja por HTTPS, y lo bajado se comprueba contra `SHA256SUMS.txt`, que sale del
mismo sitio: protege de descargas cortadas o cambiadas en un espejo, no de alguien que controle
el sitio. `AXOLOT_PRUEBA_HTTP=1` deja usar `http://` y es solo para las pruebas con un servidor
en la propia máquina.

## Cómo repetir las pruebas

Todo corre sin ventana. Las VMs van en `C:\VMs\axolot-linux-<distro>`, con NAT y el SSH
reenviado a `127.0.0.1`. Una sola VM encendida a la vez.

```
# 1. Lo que se serviría en una versión, y los scripts de prueba (Git Bash):
sh packaging/linux/artefactos.sh /c/VMs/axolot-linux-servir
mkdir -p /c/VMs/axolot-linux-servir/pruebas
cp packaging/linux/deps.sh packaging/linux/humo.sh scripts/linux-vm/*.sh /c/VMs/axolot-linux-servir/pruebas/
cp /c/VMs/axolot-linux-clave/id_ed25519.pub /c/VMs/axolot-linux-servir/pruebas/clave.pub
python -m http.server 8765 --bind 127.0.0.1 -d 'C:\VMs\axolot-linux-servir' &

# 2. Una VM por distro (imagen cloud verificada con la suma que publica la distro):
pwsh scripts/linux-vm/crear-vm.ps1 -Distro debian13 -Imagen C:/VMs/axolot-linux-imagenes/disk.raw -Puerto 2222

# 3. Encender, probar y apagar:
sh scripts/linux-vm/correr.sh debian13 2222
```

El servidor solo escucha en `127.0.0.1`; el invitado lo ve en `http://10.0.2.2:8765`. El
compilado se hace una vez en la VM de Debian (`artefactos.sh <carpeta> --binario
target/release/axolot --ffmpeg <carpeta de ffmpeg.sh>`) y se copia a la carpeta que se sirve.

De dónde salió cada VM:

| Distro | Imagen | Puerto |
|---|---|---|
| Debian 13 | `debian-13-genericcloud-amd64.tar.xz` (cloud.debian.org), cloud-init | 2222 |
| Ubuntu 26.04 | `ubuntu-26.04-server-cloudimg-amd64.vmdk` (cloud-images.ubuntu.com), cloud-init | 2223 |
| Fedora 45 | `Fedora-Cloud-Base-Generic-45-1.4.x86_64.qcow2`, cloud-init | 2224 |
| Arch y CachyOS | `Arch-Linux-x86_64-cloudimg.qcow2` (arch-boxes), cloud-init. CachyOS no publica imagen cloud: a la VM de Arch ya probada (instantánea `arch-probado`) se le pusieron los repositorios de CachyOS con su script oficial (`cachyos-repo.sh`), `linux-cachyos`, `cachyos-settings` y `cachyos-hooks`. Queda con `ID=cachyos`, sus paquetes x86-64-v3 y su kernel; no es la instalación con su instalador | 2225 |
| NixOS 26.11 | ISO mínimo. Arranca solo como `nixos`; se le teclea desde fuera (`VBoxManage controlvm axolot-linux-nixos keyboardputstring '...'`, Enter con `keyboardputscancode 1c 9c`) la orden que baja la clave pública a `~/.ssh/authorized_keys`, y `nixos-instalar.sh` lo instala en el disco por SSH | 2226 |
| openSUSE Tumbleweed | `openSUSE-Tumbleweed-Minimal-VM.x86_64-Cloud.qcow2`, cloud-init | 2227 |
| Fedora CoreOS 45 | `fedora-coreos-45.20261030.3.1-virtualbox.x86_64.ova`, con el usuario y la clave en Ignition (`VBoxManage guestproperty set <vm> /Ignition/Config '<json>'`; en Git Bash con `MSYS_NO_PATHCONV=1`, o la ruta se cambia sola) | 2228 |
| Linux Mint 22.3 | ISO de Cinnamon en vivo (no hay imagen cloud). Con Ctrl+Alt+T (`keyboardputscancode 1d 38 14 94 b8 9d`) se abre una terminal y se le teclea `wget -qO- http://10.0.2.2:8765/pruebas/en-vivo.sh \| sh -s -- http://10.0.2.2:8765`: monta el disco vacío como carpeta personal y deja entrar por SSH como `mint`. No se instaló en el disco | 2230 |

VirtualBox lee `.qcow2`, `.vmdk` y `.raw` directamente (`clonemedium` o `convertfromraw`), así
que no hizo falta instalar nada más en Windows.

## USB y GPU en una máquina virtual

Lo que se averiguó para probar «como sería de verdad» con esta PC (Windows 11 Home, VirtualBox
7.2.22 sobre WHP, sin WSL), con la capturadora MS2131 (USB `345f:2131`), los mandos y la
Radeon RX 9060 XT.

### USB en VirtualBox

- **No hace falta el Extension Pack.** Los controladores USB 2 y 3 (EHCI y xHCI) son parte del
  paquete base de código abierto desde VirtualBox 7.0: «The EHCI and XHCI USB controller devices
  are now part of the open source base package»
  ([registro de cambios de 7.0](https://www.virtualbox.org/wiki/Changelog-7.0)). En 7.2 también
  la cámara web virtual
  ([registro de cambios de 7.2](https://docs.oracle.com/en/virtualization/virtualbox/7.2/relnotes/ChangeLog.html)).
  El Extension Pack tiene otra licencia (PUEL, gratis solo para uso personal o educativo:
  [Licensing FAQ](https://www.virtualbox.org/wiki/Licensing_FAQ)) y no aporta nada que haga
  falta aquí.
- Mientras la VM usa un aparato USB, Windows no lo ve; el manual avisa además de que en Windows
  hay que desenchufar y volver a enchufar un aparato después de crearle un filtro
  ([USB Settings](https://www.virtualbox.org/manual/topics/BasicConcepts.html)).

**Prueba hecha** (1 de diciembre de 2026, con permiso): la capturadora y un mando 8BitDo
Ultimate 2 (`2dc8:6013`) pasados a la VM de Debian 13, sin ventana.

- Cómo: `VBoxManage modifyvm <vm> --usb-xhci on` con la VM apagada y, ya encendida,
  `VBoxManage controlvm <vm> usbattach <UUID>` con el UUID de `VBoxManage list usbhost`. Así no
  se crean filtros y no hizo falta desenchufar nada. Al terminar, `usbdetach`: Windows volvió a
  ver los dos aparatos en estado correcto. Antes se comprobó que no hubiera Axolot, OBS ni
  juegos abiertos.
- El kernel «cloud» de Debian no trae USB: hubo que instalar `linux-image-amd64`.
- **Capturadora:** aparece como USB 3 (5000M) con `uvcvideo`, `snd-usb-audio` y `usbhid`.
  `v4l2-ctl --list-formats-ext` da YUYV y MJPG hasta 3840×2160 a 18 fps, 2560×1440 a 60 y
  1920×1080 a 60.
- **Fotogramas por segundo medidos a 1080p** (300 fotogramas con `v4l2-ctl --stream-mmap`):
  MJPEG 60,0; YUYV 16. El USB virtual no da los 124 MB/s del YUYV sin comprimir: el límite es
  de la VM, no de la capturadora. Sin señal HDMI (la consola estaba apagada) entregaba
  fotogramas negros, así que la imagen de verdad no se vio.
- **Axolot la encuentra:** `axolot --capturadora --sin-obs` en Xvfb abrió
  `USB3.0 Video (/dev/video0)` a 1920×1080 60 fps YUY2 y su sonido (`hw:CARD=Video`, 48 kHz),
  encontrado por el mismo aparato USB. Elige YUY2, que en la VM va a 16 fps: en una PC, por
  USB 3, debería dar 60 (por medir con `probar-en-pc.sh`).
- **Mando:** aparece con `usbhid`, `/dev/hidraw0` y `/dev/input/js0`. El hidraw quedó solo para
  root (ver arriba la regla de udev). No había un DualSense conectado.
- Para qué sirve: enumeración, formatos, que Axolot abra el dispositivo y su sonido. Para qué
  no: fluidez y retraso del video sin comprimir.

### usbipd-win con WSL 2 (no instalado)

- [usbipd-win](https://github.com/dorssel/usbipd-win) (GPL-3.0, versión 5.3.0) pasa aparatos
  USB a WSL 2. Instala un servicio, un driver y una regla del cortafuegos, y compartir cada
  aparato (`usbipd bind`) pide permiso de administrador una vez
  ([guía de Microsoft](https://learn.microsoft.com/windows/wsl/connect-usb),
  [wiki del proyecto](https://github.com/dorssel/usbipd-win/wiki/WSL-support)).
- El kernel actual de WSL (rama `linux-msft-wsl-6.18.y`, versión 6.18.64.1 del 23 de noviembre
  de 2026) ya trae como módulos lo que pide una capturadora UVC: `CONFIG_USB_VIDEO_CLASS=m`,
  `CONFIG_VIDEO_DEV=m`, `CONFIG_SND_USB_AUDIO=m`, `CONFIG_USBIP_VHCI_HCD=m`, más `CONFIG_HIDRAW=y`,
  `CONFIG_USB_HID=m` y `CONFIG_INPUT_JOYDEV=m`
  ([config-wsl](https://github.com/microsoft/WSL2-Linux-Kernel/blob/linux-msft-wsl-6.18.y/arch/x86/configs/config-wsl)).
  No haría falta compilar un kernel. Lo que no trae: `CONFIG_HID_PLAYSTATION` ni
  `CONFIG_HID_SONY`, así que un DualSense solo se vería por hidraw genérico.
- Es instalar WSL 2 y usbipd-win en el sistema: no se hizo. Queda como opción.

### GPU

- **Pasar la tarjeta gráfica a una VM no es posible en esta PC.** VirtualBox quitó el paso de
  dispositivos PCI en 6.1, y solo existió con anfitrión Linux: «Linux host: Drop PCI
  passthrough, the current code is too incomplete»
  ([registro de cambios de 6.1](https://www.virtualbox.org/wiki/Changelog-6.1)). Windows 11
  Home tampoco tiene la asignación de dispositivos de Hyper-V. Las VMs de VirtualBox se quedan
  con Vulkan por software: sirven para instalar, arrancar y ver la interfaz, no para decodificar
  por GPU.
- **WSL 2 sí comparte la GPU** (GPU-PV, `/dev/dxg`), pero no con los drivers de Linux: OpenGL y
  VA-API van por Mesa sobre Direct3D 12. Con `LIBVA_DRIVER_NAME=d3d12` decodifica H.264 y HEVC
  (Main y Main10) con la GPU de Windows; AMD desde las Radeon RX 5000 con Adrenalin 23.3.1
  ([anuncio de Microsoft](https://devblogs.microsoft.com/commandline/d3d12-gpu-video-acceleration-in-the-windows-subsystem-for-linux-now-available/)).
  Ahí se podría probar el decodificador VA-API de Axolot con la RX 9060 XT. La ventana de Axolot
  pide Vulkan, que en WSL sería `dzn` (Vulkan sobre Direct3D 12, de Mesa): no se encontró una
  fuente oficial que diga que alcanza para la interfaz ni para Vulkan Video, habría que
  probarlo. No hay DRM/KMS, ni RADV, ni FreeSync: no es el camino que usa una PC con Linux.

### Conclusión

1. GPU, capturadora con video fluido, mandos y consola: en la PC de verdad con CachyOS (abajo).
2. Instalación y arranque en muchas distros: las VMs de VirtualBox (arriba).
3. Enumeración de USB en Linux sin reiniciar: el xHCI de VirtualBox, sin instalar nada.
4. VA-API sobre Direct3D 12 sin reiniciar: WSL 2 con usbipd-win, si algún día vale la pena
   instalarlo.

## En una PC de verdad

Para la PC con CachyOS (arranque doble). Nada de esto se pudo probar en las VMs.

### 1. El informe automático

```
sh packaging/linux/probar-en-pc.sh
```

No cambia nada, no abre ventanas, no suena y no manda nada a la red. Deja
`axolot-informe-<fecha>.txt` (sin el nombre de usuario) con:

- las tarjetas gráficas y si tu usuario puede usar `/dev/dri/renderD*`;
- Vulkan: qué GPU ve, y si ofrece Vulkan Video (`VK_KHR_video_decode_h264` y `_h265`);
- VA-API en cada GPU: si decodifica H.264, HEVC y HEVC de 10 bits;
- las bibliotecas que Axolot carga (Vulkan, Wayland, Opus, libva, SDL3, FFmpeg 7.1);
- la capturadora: formatos y, leyendo 180 fotogramas de cada uno a 1080p, los fotogramas por
  segundo de verdad en YUYV y en MJPEG, y su tarjeta de sonido;
- los mandos por hidraw y si tu usuario puede abrirlos (si no, falta una regla de udev: el
  paquete `steam-devices` o `game-devices-udev`);
- el servidor de sonido, `net.core.rmem_max` y si hay un cortafuegos activo.

Con la capturadora enchufada y con señal de la consola, y el DualSense conectado. Herramientas
que usa si están: `vulkaninfo` (vulkan-tools), `vainfo` (libva-utils) y `v4l2-ctl` (v4l-utils).

### 2. Instalar

```
sh packaging/linux/instalar.sh --dependencias
```

Para todos los usuarios (`--todos`) pone además `/etc/sysctl.d/60-axolot.conf`, que sube el
búfer de red del video.

### 3. Lo que hay que mirar con los ojos

| Qué | Cómo | Qué anotar |
|---|---|---|
| Abre en Wayland | abrir Axolot desde el menú, en KDE o GNOME | si la ventana y la barra se ven bien, y el escalado en un monitor HiDPI |
| Gamescope | `gamescope -f -- axolot` | si abre a pantalla completa y responde al mando |
| Video de prueba por GPU | `CHIAKI_UI_FAKE_STREAM=1 axolot` | si se ve fluido, con el HUD encima; comparar con `AXOLOT_VIDEO=cpu` |
| Capturadora | Inicio → Jugar por capturadora, o `axolot --capturadora --sin-obs` | imagen a 1080p60, retraso a ojo, sonido, F4 (estadísticas: fotogramas por segundo y formato), F2 (colores), F5 (nitidez), Tab (menú) |
| Capturadora, sonido ocupado | si no suena: `axolot --capturadora --audio pipewire` | si así suena |
| DualSense por USB y Bluetooth | Ajustes → mandos, y dentro de un stream | botones, panel táctil, giroscopio, vibración, gatillos adaptativos |
| 8BitDo y otros | lo mismo | si lo reconoce (SDL3) |
| PS5 por la red local | iniciar sesión en PSN, vincular la consola, conectar | si la encuentra sola, 1080p60, qué decodificador usa (HUD: VA-API, Vulkan o software), HEVC y HDR si aplica |
| GPU integrada | Ajustes → Video → elegir la GPU de Intel | si decodifica con ella |
| Nitidez y ajustes de imagen | Extras → Imagen y rendimiento, en un stream | que se note y no baje los fotogramas |
| Grabar y clips | con OBS abierto, F9 | que el clip quede en Videos |
| Que la pantalla no se apague | jugar 15 minutos solo con el mando | |
| Cerrar | Ctrl+Q y cerrar la ventana | que no quede el proceso vivo (`pgrep axolot`) |

Las mejoras que dependen de los drivers de Windows (fluidez AMD, RTX Video) no existen en Linux;
la lista completa está en `CAPTURADORA-LINUX.md` y `VIDEO-GPU-LINUX.md`.

## Pendiente

- Hacer los artefactos de Linux en `release.yml` (`version.sh`), con el compilado sobre una
  glibc más vieja; hoy se arman a mano en la VM de Debian 13.
- El actualizador dentro de la app en Linux (hoy solo abre la página de la versión), el AppImage
  y los secretos en el llavero (Secret Service): sin empezar.
- Probar en una distro con musl, y `--todos` en una VM con escritorio.
- Todo lo de [En una PC de verdad](#en-una-pc-de-verdad).
