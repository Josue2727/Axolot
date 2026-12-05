<p align="center">
  <img src="docs/marca/banner-es-1280x640.png" alt="Axolot: Remote Play de PS5, PS4 y Xbox, y cualquier consola por capturadora. Windows, Linux (beta), código abierto, hecho en Rust. El ajolote con gorrito de hélice sostiene un mando frente a un atardecer." width="100%">
</p>

<p align="center">
  <img alt="Versión 1.0.3 beta" src="https://img.shields.io/badge/versi%C3%B3n-1.0.3%20beta-FF4F9A">
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-8B5CF6">
  <img alt="Linux beta" src="https://img.shields.io/badge/Linux-beta-8B5CF6">
  <img alt="Hecho en Rust" src="https://img.shields.io/badge/Rust-estable-FF9F45">
  <img alt="Licencia AGPL-3.0" src="https://img.shields.io/badge/licencia-AGPL--3.0-22D3EE">
</p>

> [!IMPORTANT]
> **Axolot es gratis.** Descárgalo solo de su [página oficial](https://github.com/Josue2727/Axolot/releases). Si pagaste por él, te estafaron.

<p align="center"><a href="README.md">English</a> · <b>Español (Latinoamérica)</b> · <a href="https://docs.mjosue.me/es/">Documentación</a></p>

# Axolot

**Axolot te deja jugar tus consolas en tu PC**, y sacar clips, grabar y transmitir con **OBS**.
Funciona en Windows, y en Linux en beta.

| Consola | Cómo |
| --- | --- |
| **PS5** y **PS4** | Remote Play, en casa o por internet |
| **Xbox One** y **Xbox Series X\|S** | Remote Play de Xbox en la red de tu casa (beta) |
| **PS3** | una capturadora con el cable de componentes o AV |
| Cualquier otra (Switch, retro…) | una capturadora HDMI USB barata |

Es un proyecto de hobby, hecho por diversión, para disfrutar un poco más nuestros juegos. No es
un producto ni una app oficial (ver [Aviso legal](#aviso-legal)). Nació sobre todo para un juego:
**GTA VI** en PS5.

<p align="center">
  <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-es.mp4"><img src="docs/video/showcase-es.webp" width="100%" alt="Axolot en 30 segundos: tus consolas en tu PC, Remote Play en casa o por internet, F9 guarda el momento. Haz clic para ver el video completo con sonido."></a>
</p>

<p align="center"><sub>▶ <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-es.mp4"><b>Ver el video completo con sonido</b></a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-es-vertical.mp4">Vertical</a> · Otros idiomas: <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase.mp4">English</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-pt-BR.mp4">Português (Brasil)</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-fr.mp4">Français</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-de.mp4">Deutsch</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-ja.mp4">日本語</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/video-1.0.3/showcase-zh-CN.mp4">简体中文</a> · <a href="https://github.com/Josue2727/Axolot/releases/tag/video-1.0.3">Todos los videos</a></sub></p>

<p align="center">
  <a href="https://github.com/Josue2727/Axolot/releases/latest"><img alt="Descargar para Windows" src="https://img.shields.io/badge/Descargar-Windows-FF4F9A?style=for-the-badge"></a>
  <a href="#descargar"><img alt="Instalar en Linux" src="https://img.shields.io/badge/Instalar-Linux%20beta-8B5CF6?style=for-the-badge"></a>
  <a href="https://docs.mjosue.me/es/"><img alt="Leer las guías" src="https://img.shields.io/badge/Leer-las%20gu%C3%ADas-22D3EE?style=for-the-badge"></a>
</p>

<p align="center">
  <img src="docs/capturas/es/inicio.webp" width="49%" alt="Inicio de Axolot: la PS5 lista para jugar con un botón Jugar grande, tus consolas en una fila y tus clips recientes">
  <img src="docs/capturas/es/modo-tv.webp" width="49%" alt="Modo TV: pantalla completa con tarjetas grandes de las consolas, para usar con el control desde el sillón">
</p>

## Contenido

- [Descargar](#descargar)
- [Qué hace](#qué-hace)
- [Primeros pasos](#primeros-pasos)
- [Capturadoras: cuál comprar](#capturadoras-cuál-comprar)
- [Teclas](#teclas)
- [Opciones de instalación y compilar](#opciones-de-instalación-y-compilar)
- [Preguntas](#preguntas)
- [Rendimiento medido](#rendimiento-medido)
- [Paciencia, por favor](#paciencia-por-favor)
- [Créditos](#créditos)
- [Licencia](#licencia)
- [Aviso legal](#aviso-legal)
- [Hecho con IA](#hecho-con-ia)

## Descargar

**Windows 10/11 (x64 o Arm):** baja **`axolot-setup-1.0.3.exe`** de la
[última versión](https://github.com/Josue2727/Axolot/releases/latest) y ábrelo; en una PC con Snapdragon, **`axolot-arm64-setup-1.0.3.exe`**.
Instala solo para ti sin permisos de administrador, o para todos en el PC, y también puede
instalar OBS Studio. Además hay un `.msi` para `msiexec`, Intune o directivas de grupo, y un
`.zip` portátil. Compruébalos con `SHA256SUMS.txt`. No hace falta nada más: Visual C++ ya viene
adentro.

Con [Scoop](https://scoop.sh/), que después lo actualiza con `scoop update axolot`:

```powershell
scoop bucket add axolot https://github.com/Josue2727/scoop-axolot
scoop install axolot/axolot
```

Hay un [paquete de winget](https://github.com/microsoft/winget-pkgs/pull/495036) esperando revisión.

**Linux (beta)**, en cualquier distribución, con un comando:

```sh
curl -fsSL https://raw.githubusercontent.com/Josue2727/Axolot/main/packaging/linux/instalar.sh | sh
```

Baja la última versión, comprueba su SHA-256, pregunta antes de instalar paquetes o Rust, e
instala para tu usuario en `~/.local`. Si lo corres otra vez, actualiza; `--uninstall` lo quita.
En NixOS instala un paquete de Nix, y en Fedora Atomic o Bazzite compila dentro de un toolbox. Se
probó en máquinas virtuales con Debian 13, Ubuntu 26.04, Fedora 45, Arch, CachyOS, openSUSE
Tumbleweed, NixOS 26.11, Linux Mint 22.3 y Fedora CoreOS ([cómo](docs/LINUX-TESTING.md)), todavía
no en un PC con Linux y su propia tarjeta gráfica.

O toma un paquete de la [última versión](https://github.com/Josue2727/Axolot/releases/latest), para x86_64 o aarch64: `.deb` para Debian,
Ubuntu y Mint, `.rpm` para Fedora y openSUSE, Flatpak o AppImage. Antes de cada versión, cada uno
se instala y se abre en Debian 13, Ubuntu 22.04 y 24.04, Fedora, openSUSE Tumbleweed y Arch.

```sh
sudo apt install ./axolot_1.0.3_amd64.deb        # Debian, Ubuntu, Mint
sudo dnf install ./axolot-1.0.3-1.x86_64.rpm     # Fedora
```

**Arch Linux, CachyOS, EndeavourOS o Manjaro:** agrega
[el repositorio de pacman de Axolot](https://github.com/Josue2727/pacman-axolot), con paquetes
firmados, y `sudo pacman -Syu` mantiene Axolot al día junto con el resto del sistema:

```sh
curl -fsSLO https://raw.githubusercontent.com/Josue2727/pacman-axolot/main/axolot.asc
sudo pacman-key --add axolot.asc
sudo pacman-key --lsign-key 0D6D7C8796192282E39EAF796FCA5EC3FBA1959F
printf '\n[axolot]\nServer = https://github.com/Josue2727/pacman-axolot/releases/download/x86_64\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Syu axolot-bin
```

Necesitas una PS5 o PS4 con una cuenta de PSN que pueda usar Remote Play, una Xbox con una
cuenta de Microsoft, o una capturadora. [OBS Studio](https://obsproject.com/) 30+ es opcional: sin
él Axolot juega normal y solo se esconden las opciones de grabación.

Guías paso a paso: [Windows](https://docs.mjosue.me/es/install/windows/) ·
[Linux](https://docs.mjosue.me/es/install/linux/).

## Qué hace

### Jugar

- **Remote Play de PS5 y PS4**, en tu red o por internet, con la vibración y los gatillos
  adaptativos del DualSense, el micrófono, HDR (HEVC Main10) y ajustes del stream elegidos para tu
  PC la primera vez que se abre, desde un PC de 2012 hasta uno nuevo.
- **Remote Play de Xbox** (beta), basado en [Greenlight](https://github.com/unknownskl/greenlight):
  entras con tu cuenta de Microsoft y tus consolas aparecen en Inicio; video, audio, tu control con
  vibración y el micrófono. Probado en una Xbox One; las Series X|S usan el mismo Remote Play pero
  no se han probado.
- **Visor de capturadora** para cualquier consola: una ventana con muy poco retraso y un menú
  rápido (Tab, o Select + RB) que solo ves tú. Los menús, avisos y estadísticas nunca salen en OBS
  ni en Discord. Mientras ves la capturadora, el control de tu PC puede jugar la PS5 por Remote Play
  con el video apagado.
- **Inicio, perfiles y Modo TV:** lo último que jugaste con una portada de tu último clip, un perfil
  por persona (ajustes, cuentas e idioma) y un Modo TV a pantalla completa para el sillón. Si lo
  abres desde Big Picture de Steam o una Steam Deck, empieza en Modo TV.

### Imagen

- **Ampliación (F7):** AMD FSR 4 en una Radeon RX 9000, Intel XeSS en otras tarjetas (Intel Arc,
  Radeon más viejas), NVIDIA RTX Video Super Resolution en una GeForce RTX, y AMD VideoSR en
  Remote Play.
- **Fluidez (F6):** imágenes intermedias para que 30 fps se vean como 60, o 60 como 120 en un
  monitor rápido. En una Radeon RX 9000 usa IA (AMD FSR Frame Generation 4); en otras Radeon, AMD
  FRC. Con **FreeSync** encendido, cada imagen sale a su hora, el HUD queda quieto y hay un modo para
  juegos fijos a 30. Cuesta un poco de retraso: apágala en partidas competitivas.
- **HDR:** RTX Video HDR (F8) pasa el SDR a HDR; las capturadoras que dejan pasar HDR se pueden leer
  en 10 bits (HDR10 o HLG) y mostrarse en HDR, o convertirse para una pantalla SDR.
- **A tu gusto:** nitidez (AMD CAS), brillo, contraste, gamma, saturación, temperatura, una LUT de
  color (`.cube`) y suavizado de bordes (FXAA). Las capturas de pantalla quedan como las mandó la
  consola.

FSR Frame Generation y XeSS no vienen incluidos: la primera vez, Axolot baja los archivos firmados
por AMD (unos 30 MB) o por Intel (unos 78 MB) de su GitHub oficial. RTX Video solo necesita el
driver de NVIDIA. La ampliación, la fluidez y el HDR de la capturadora son solo de Windows por
ahora. Detalles: [guía de video y GPU](https://docs.mjosue.me/es/guides/video-gpu/) y
[docs/ESCALADO.md](docs/ESCALADO.md) (medidas).

### Clips y compartir

- **F9 guarda los últimos 15 s a 5 min** con el búfer de repetición de OBS, en memoria y no en el
  disco. Cada clip puede salir también en vertical 1080×1920 para TikTok, Reels y Shorts, en
  versión para YouTube y con subtítulos locales con whisper.cpp.
- **Reacciones automáticas** (vienen apagadas): un modelo de sonido pequeño en tu PC escucha risas
  y gritos en tu micrófono y guarda un clip. El audio nunca se graba ni se envía.
- **Grabación** de la partida entera, con marcas de capítulo en cada clip, recomprimida con tu
  tarjeta gráfica si quieres, y las sesiones viejas se borran tras los días que elijas.
- **Transmitir en directo** en Twitch, YouTube, Kick o TikTok por OBS. Axolot nunca ve tu clave de
  transmisión.
- **Discord** muestra lo que estás jugando. **Stream Deck**, Bitfocus Companion o un script pueden
  sacar capturas, grabar y guardar clips por `127.0.0.1` ([control local](docs/CONTROL-LOCAL.md)).
- **Informe de rendimiento:** mide 3, 5 o 10 minutos (F10 marca el momento en que pasa algo) y
  guarda una página HTML con los FPS, los mínimos del 1 % y 0,1 %, los tirones y gráficas. Nunca
  sale de tu PC.

La primera vez, Axolot agrega una escena con una Captura de juego de `axolot.exe` a la colección de
escenas que tengas abierta en OBS, y enciende obs-websocket (viene en OBS 28+). No toca tus otras
escenas. Más en la [guía de clips](https://docs.mjosue.me/es/guides/clips/).

### A tu manera

- **Cualquier control:** DualSense y DualShock 4 por USB o Bluetooth, y Xbox, 8BitDo y la mayoría
  de los genéricos por SDL, con la distribución de un DualSense (las combinaciones con Select dan
  el botón PS, Create y el panel táctil). Reasigna botones y teclas sobre un dibujo del control,
  guarda perfiles, ajusta zonas muertas y rangos, y corrige palancas gastadas. También funcionan
  el teclado y el mouse, y en Windows el mouse puede mover la palanca derecha (a pie o manejando).
  Ver la [guía de controles](https://docs.mjosue.me/es/guides/controls/).
- **40 idiomas**, se cambian al momento: español (Latinoamérica), inglés, alemán, francés,
  japonés, portugués de Brasil y chino simplificado, más 33 traducidos con IA y marcados así hasta
  que un hablante nativo los revise. [Ayuda a traducir](docs/TRADUCIR.md); no necesitas saber Rust.
- **15 temas de color** y un editor de colores, seis fondos de Inicio o tu propia imagen, y temas
  de la comunidad en archivos `.toml` ([temas](docs/TEMAS.md)).
- **Extensiones:** paquetes ZIP con temas, fondos y pequeños programas aislados (WebAssembly)
  que pueden agregar comandos al menú del stream y valores al HUD, sin acceso a tus cuentas, tus
  archivos ni la red ([guía](docs/EXTENSIONES-GUIA.md)).
- **Steam:** agrega Axolot y el visor de capturadora a tu biblioteca con sus imágenes, y se encarga
  de Steam Input para el DualSense.
- **Actualizaciones:** Axolot se puede actualizar solo al abrirse, sin perder tus ajustes ni tus
  grabaciones.

<p align="center">
  <img src="docs/capturas/es/temas.webp" width="80%" alt="Ajustes › Apariencia: una vista previa de Inicio, 15 temas de color y los fondos de Inicio">
</p>

## Primeros pasos

**PS5 o PS4**
1. En la consola: **Configuración → Sistema → Uso a distancia → Activar el Uso a distancia**, y
   luego **Emparejar dispositivo** para ver el PIN (los nombres pueden variar un poco según el
   idioma de la consola).
2. En Axolot: **Agregar consola**, elígela y escribe el PIN.
3. Para prenderla desde el modo de reposo: **Configuración → Sistema → Ahorro de energía →
   Funciones disponibles en modo de reposo** → *Mantenerse conectado a Internet* y *Activar el
   encendido de tu PS5 desde la red*.

Usa cable de red en la consola, en el PC o en los dos; por Wi-Fi, 5 GHz y cerca del router. Si la
imagen se rompe, baja la tasa de bits antes que la resolución.
[PS5](https://docs.mjosue.me/es/consoles/ps5/) · [PS4](https://docs.mjosue.me/es/consoles/ps4/)

**Xbox:** entra en **Ajustes → Cuentas**; tus consolas aparecen en Inicio.
[Guía de Xbox](https://docs.mjosue.me/es/consoles/xbox/)

**Capturadora:** conéctala y elige **Jugar con la capturadora** en Inicio. Para la PS3 elige **PS3**
en **Agregar consola** y verás qué cable usar (su HDMI siempre lleva HDCP).
[Capturadora](https://docs.mjosue.me/es/consoles/capture-card/) ·
[PS3](https://docs.mjosue.me/es/consoles/ps3/)

¿Algo falla? [Solución de problemas](https://docs.mjosue.me/es/help/troubleshooting/).

## Capturadoras: cuál comprar

No necesitas una capturadora cara. Para 1080p60, una **UVC USB 3.0 con chip MacroSilicon MS2130 o
MS2131** (unos US$15–30) es la mejor relación, y es la que usamos: 1080p60 sin comprimir por USB 3,
paso de 4K HDR a tu tele y sin drivers (Windows la ve como una webcam).

> [!WARNING]
> - **Un divisor HDMI (splitter) no es una capturadora.** Solo copia la señal a dos pantallas.
>   Busca «capturadora USB» y «UVC».
> - **Las «USB 2.0» muy baratas (chip MS2109)** solo mandan video comprimido, muchas veces a
>   1080p30, con más retraso.
> - **No** necesitas un «quitador de HDCP». La PS5 apaga el HDCP sola: **Configuración → Sistema →
>   HDMI → Habilitar HDCP → desactivado** (vuelve a encenderlo para Netflix y otras apps de video).

Conecta la capturadora a un **puerto USB 3 de atrás del PC**, no a un hub ni a un puerto frontal.

## Teclas

<details>
<summary>Teclas del visor de capturadora y de Remote Play</summary>

| Tecla | Acción | Tecla | Acción |
|---|---|---|---|
| Tab / Select + RB | Menú rápido (H en Remote Play) | F7 | Ampliación (FSR 4, XeSS o RTX Video) |
| F1 | Ayuda | F8 | NVIDIA RTX Video HDR |
| F2 | Colores (BT.709 / 601) | F9 | Guardar un clip (eliges la duración) |
| F3 | Modo limpio (sin avisos) | F10 | Marcar un momento en el informe de rendimiento |
| F4 | Estadísticas privadas | F11 | Pantalla completa |
| F5 | Nitidez AMD CAS | F12 / Select + LB | Captura, también copiada para Discord |
| F6 | Fluidez (IA o AMD FRC) | M, + / − | Silenciar, volumen |
| Ctrl + Alt + M | Soltar el mouse | Ctrl + Q | Salir |

El menú rápido se usa con las flechas, Enter y Esc, o con la cruceta, ✕ y ○. Puedes arrastrarlo a
cualquier lugar de la ventana, o moverlo con Ctrl + flechas.

</details>

## Opciones de instalación y compilar

<details>
<summary>Instaladores de Windows: para quién, instalación sin preguntas y desinstalar</summary>

El `.exe` pregunta para quién es:

- **Solo para mí:** en `%LOCALAPPDATA%\Axolot`, sin permisos de administrador;
- **Todos los usuarios de este equipo:** en `Program Files` (Windows pide permiso una vez). Cada
  usuario guarda sus ajustes, consolas y grabaciones en `%APPDATA%\Axolot`.

El `.msi` trae los mismos archivos: por usuario de entrada (`%LOCALAPPDATA%\Programs\Axolot`), o
para todos. Usa uno de los dos: el `.msi` no se instala encima del `.exe`, y el `.exe` reemplaza
una instalación del `.msi`, con su carpeta y tus datos. Con un lector de pantalla encendido (o
`--classic`) el `.exe` usa los diálogos normales de Windows.

| | `axolot-setup-<versión>.exe` | `msiexec /i axolot-setup-<versión>.msi` |
| --- | --- | --- |
| Solo para mí, sin preguntas | `--silent` | `/qn` |
| Todos los usuarios (como administrador) | `--silent --all-users` | `/qn MSIINSTALLPERUSER=""` |
| Acceso en el escritorio | `--desktop` / `--no-desktop` | `DESKTOP_SHORTCUT=1` / `DESKTOP_SHORTCUT=0` |
| Sin accesos directos | `--no-shortcuts` | `SIN_ACCESOS=1` |
| Actualizar solo al abrir | `--auto-update` / `--no-auto-update` | `ACTUALIZAR_SOLO=1` |
| Otra carpeta | `--dir <carpeta>` | `INSTALLDIR=<carpeta>` |
| También OBS Studio | `--with-obs` | |
| Desinstalar | **Aplicaciones instaladas**, o su comando de desinstalación silenciosa | `msiexec /x axolot-setup-<versión>.msi /qn` |

Desinstalar conserva tus ajustes, consolas y grabaciones; el desinstalador del `.exe` también los
borra con `--delete-data` (en una instalación Solo para mí).

**Portátil:** descomprime `axolot-win64-portable-<versión>.zip` donde puedas escribir y abre
`axolot.exe`. Todo queda en la carpeta `data` de al lado.

</details>

<details>
<summary>Linux: opciones del script de instalación</summary>

`instalar.sh` instala para tu usuario en `~/.local`, o con `--all-users` en `/usr/local` (sudo solo
para copiar). Agrega la entrada del menú de apps y una regla de udev para que el DualSense funcione
sin root (`--all-users`), trae FFmpeg 7.1 si tu distribución no lo tiene y te dice qué bibliotecas
faltan. `--yes` no pregunta, `--build` compila desde el código, `--uninstall` lo quita (tus ajustes
quedan en `~/.local/share/axolot` salvo que agregues `--delete-data`) y `--help` muestra el resto.
Desde un clon de este repositorio, `packaging/linux/instalar.sh` compila lo que tengas. En Linux
funcionan Remote Play, Xbox y el visor de capturadora; RTX Video, las mejoras de imagen de AMD y el
HDR de la capturadora son solo de Windows por ahora.

</details>

**Compilar desde el código:**

```
cargo build --release
cargo test --workspace
```

FFmpeg 7.1 (compilación compartida) y Opus se cargan al abrir desde junto al ejecutable; las
variables `CHIAKI_FFMPEG_DIR` y `CHIAKI_OPUS_DIR` se los indican a las pruebas.
`scripts/build-portable-zip.ps1` arma el zip portátil.

## Preguntas

**¿Necesito PlayStation Plus o Game Pass?** No. El Remote Play de tu propia PS5, PS4 o Xbox no
necesita suscripción.

**¿Puedo jugar fuera de casa?** Con una PS5 o PS4, sí, por internet: **Ajustes › Stream › Jugar
fuera de casa** prueba tu red antes. El Remote Play de Xbox en Axolot funciona en la red de tu casa
por ahora.

**¿Mac, Android o iPhone?** Todavía no: Axolot funciona en Windows 10/11 y, en beta, en Linux.

**La imagen se traba o se rompe.** Usa cable de red en la consola o en el PC, baja la tasa de bits
antes que la resolución, y mira [Solución de problemas](https://docs.mjosue.me/es/help/troubleshooting/).

**¿Dónde están mis ajustes y los logs?** En Windows, en la carpeta `data` junto a `axolot.exe`
(`%LOCALAPPDATA%\Axolot\data` en una instalación Solo para mí), o en `%APPDATA%\Axolot` si Axolot
está instalado para todos los usuarios. En Linux, en `~/.local/share/axolot`. Desinstalar los
conserva.

## Rendimiento medido

Medimos Axolot junto a otros clientes de Remote Play en un PC, una PS5 y una Xbox One S en la red
de una casa, con pequeños programas de prueba que reciben y decodifican el stream durante 60 s sin
dibujarlo. En la PS5, con ASTRO BOT en movimiento a 1080p60, Axolot y chiaki-ng 1.10.1 usaron unos
34 ms de CPU por segundo cada uno y chiaki-rust 7b95e82 usó 154; cuando copia cada imagen a la
memoria del sistema, Axolot usa más CPU que chiaki-ng. En la pantalla de Inicio de la Xbox, Axolot
mostró la primera imagen en 3,2 s y Greenlight 2.4.2 en 5,7 s, con 61 y 199 ms/s de CPU. Son números
de una sola máquina: las tablas, el método y los límites están en
[Acerca de › Rendimiento medido](https://docs.mjosue.me/es/about/performance/).

## Paciencia, por favor

Axolot es un **hobby**: una persona, en su tiempo libre, sin horarios. Los issues y pull requests
son bienvenidos y se van a leer, pero las respuestas pueden tardar. Un reporte de error con el log
de la carpeta `data\log` ayuda mucho (nunca pegues tus tokens de PSN, tu PIN ni tu cuenta de
Microsoft). ¡Gracias por probarlo!

## Créditos

Axolot está hecho sobre el trabajo de otros, que hicieron toda la parte difícil:

- [**chiaki-rust**](https://github.com/muentzee/chiaki-rust) de muentzee: el port a Rust del que
  Axolot es un fork (commit de upstream `7b95e82`). Su README original, con la arquitectura, está
  en [docs/UPSTREAM-README.md](docs/UPSTREAM-README.md).
- [**chiaki-ng**](https://github.com/chiaki-ng/chiaki-ng) y el
  [**Chiaki**](https://github.com/thestr4ng3r/chiaki) original de Florian Märkl y colaboradores: el
  trabajo sobre el protocolo de Remote Play sobre el que está hecho todo.
- [**Greenlight**](https://github.com/unknownskl/greenlight), xal-node y xbox-xcloud-player de
  UnknownSKL (MIT): la entrada a Xbox y la API de Remote Play de las que se portó la parte de Xbox.
  La licencia está en `crates/chiaki-xbox/LICENSE-greenlight`.
- [**Veyra-NRVideo**](https://github.com/Likely7/Veyra-NRVideo) de Likely7 y
  [**PushFPS**](https://github.com/DosukaSOL/PushFPS) de DosukaSOL (los dos GPL-3.0): las ideas
  detrás de varias funciones de imagen (la fluidez AMD FRC sin imágenes repetidas y a su ritmo, AMD
  VideoSR en Remote Play, la ubicación del color, el ritmo por una recta ajustada, el HUD quieto y
  el modo para juegos fijos a 30). Se reimplementaron aquí, no se copiaron.
- **AMD**: FidelityFX CAS (MIT, con su aviso en los shaders), FSR 4 y FSR Frame Generation 4 del
  FidelityFX SDK (se bajan de AMD, no vienen incluidos) y el runtime AMF del driver Adrenalin
  (cabeceras MIT).
- **Intel**: XeSS (Intel Simplified Software License; se baja de Intel, no viene incluido).
- **NVIDIA**: RTX Video Super Resolution y RTX Video HDR por el driver (la extensión del procesador
  de video de Direct3D 11 que también usan VLC, mpv y Chrome); NVIDIA VSR con Maxine.
- [**Kenney**](https://kenney.nl/assets/interface-sounds): los sonidos de clip guardado son de su
  paquete Interface Sounds (CC0; los archivos y su licencia están en
  `crates/chiaki-plus/assets/sonidos`).
- [**YAMNet**](https://github.com/tensorflow/models/tree/master/research/audioset/yamnet) de
  Google (Apache-2.0), en la conversión a ONNX de [audiojs/yamnet](https://huggingface.co/audiojs/yamnet):
  el modelo de sonido de las reacciones automáticas, que corre en el motor propio de Axolot en Rust
  y se baja una vez.
- [OBS Studio](https://obsproject.com/) y obs-websocket, [FFmpeg](https://ffmpeg.org/),
  [SDL](https://libsdl.org/), [Opus](https://opus-codec.org/) y
  [whisper.cpp](https://github.com/ggml-org/whisper.cpp) (no viene incluido).
- Las tipografías [Inter](https://github.com/rsms/inter) y [Rubik](https://github.com/googlefonts/rubik)
  (SIL Open Font License 1.1, en `crates/chiaki-ui/assets/fonts`).

## Licencia

**GNU AGPL v3** (ver [LICENSE](LICENSE)). El código portado de chiaki-ng conserva su aviso
`AGPL-3.0-only-OpenSSL`. Axolot es una versión modificada de chiaki-rust, cambiada por los
colaboradores de Axolot desde noviembre de 2026; el historial de git registra cada cambio. El texto
y las capturas del sitio de documentación, y las capturas de `docs/capturas`, son CC BY-NC-SA 4.0.

Cualquiera puede compartir o incluso vender copias, pero solo con esta misma licencia y con todo el
código fuente, que quien compra puede compartir gratis. Las versiones oficiales siempre son gratis.

## Aviso legal

Axolot es un proyecto de fans no oficial, hecho **solo por diversión**, para disfrutar más nuestros
juegos.

- **No está afiliado, respaldado ni patrocinado por Sony Interactive Entertainment**. PlayStation,
  PS3, PS4, PS5, DualShock y DualSense son marcas de Sony Interactive Entertainment Inc.
- **No está afiliado, respaldado ni patrocinado por Microsoft ni Nintendo**. Xbox, Xbox One y Xbox
  Series X|S son marcas de Microsoft Corporation; Nintendo Switch es una marca de Nintendo.
- **No está afiliado a Rockstar Games ni a Take-Two Interactive**. Grand Theft Auto y GTA VI son
  sus marcas; solo mencionamos el juego que jugamos.
- AMD, Radeon, FidelityFX, FreeSync, Intel, XeSS, NVIDIA, RTX, Steam, OBS y Discord son marcas de
  sus dueños.
- Necesitas tu propia consola y una cuenta legítima. Axolot no se salta ninguna autenticación, DRM
  ni protección anticopia.

## Hecho con IA

<p align="center">
  <img src="docs/marca/ia-es-1280x320.png" alt="«Potenciarnos, no reemplazarnos», Fei-Fei Li sobre la IA centrada en las personas, The New York Times, 2018. Escrito con IA: Claude Code (Anthropic). Dirigido por una persona y probado en hardware real." width="100%">
</p>

La mayor parte del código nuevo de Axolot y de estos textos se escribió **con ayuda de IA**, usando
[Claude Code](https://claude.com/claude-code) (Anthropic). Una persona decidió qué hacer, lo probó
en hardware real y es responsable de ello. Cada cambio se ve en el historial de git. La mascota y
el ícono se dibujaron con un modelo de imágenes (Gemini) y después se limpiaron y se pasaron a
vectores ([cómo](docs/marca/mascota)).

La cita es del ensayo de Fei-Fei Li
[«How to Make A.I. That's Good for People»](https://www.nytimes.com/2018/03/07/opinion/artificial-intelligence-human.html)
(The New York Times, marzo de 2018), sobre una IA que potencie a las personas en vez de reemplazarlas.
La frase del banner está traducida; en el original dice «Enhancing us, not replacing us».

<a href="https://star-history.com/#Josue2727/Axolot&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=Josue2727/Axolot&type=Date&theme=dark">
    <img alt="Gráfica del historial de estrellas de Axolot" src="https://api.star-history.com/svg?repos=Josue2727/Axolot&type=Date">
  </picture>
</a>
