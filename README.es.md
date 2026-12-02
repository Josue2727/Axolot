<p align="center">
  <img src="docs/marca/banner-es-1280x640.png" alt="Axolot: Remote Play de PS5 y PS4, con visor de capturadora. Windows, código abierto, hecho en Rust" width="100%">
</p>

<p align="center">
  <img alt="Versión 1.2.0 beta" src="https://img.shields.io/badge/versi%C3%B3n-1.2.0%20beta-FF4F9A">
  <img alt="Windows 10/11 x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-8B5CF6">
  <img alt="Linux beta" src="https://img.shields.io/badge/Linux-beta-8B5CF6">
  <img alt="Hecho en Rust" src="https://img.shields.io/badge/Rust-estable-FF9F45">
  <img alt="Licencia AGPL-3.0" src="https://img.shields.io/badge/licencia-AGPL--3.0-22D3EE">
</p>

> [!IMPORTANT]
> **Axolot es gratis.** Descárgalo solo de su [página oficial](https://github.com/Josue2727/Axolot/releases). Si pagaste por él, te estafaron.

<p align="center"><a href="README.md">English</a> · <b>Español (Latinoamérica)</b></p>

# Axolot

**Axolot** te deja jugar tus consolas en tu PC, y grabar, sacar clips y transmitir con **OBS**:

| Consola | Cómo |
| --- | --- |
| **PS5** y **PS4** | Remote Play, en casa o por internet |
| **Xbox One** y **Xbox Series X\|S** | Remote Play de Xbox, en la red de tu casa |
| **PS3** | una capturadora con entrada de componentes o AV |
| Cualquier otra consola (Switch, retro…) | una capturadora HDMI o analógica barata |

Funciona en Windows, y en Linux en beta. Nació sobre todo para un juego: **GTA VI** en PS5.

Es un proyecto de hobby, hecho para disfrutar más nuestros juegos. No es un producto ni una app
oficial (ver [Aviso legal](#aviso-legal)).

https://github.com/user-attachments/assets/2f7072cb-4697-4e08-9e31-4da965dca9d9

<p align="center"><sub>El video en cada idioma (1080p, 60 fps): <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase.mp4">English</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-es.mp4">Español</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-de.mp4">Deutsch</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-fr.mp4">Français</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-ja.mp4">日本語</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-pt-BR.mp4">Português</a> · <a href="https://github.com/Josue2727/Axolot/releases/download/showcase/showcase-zh-CN.mp4">简体中文</a></sub></p>

## Contenido

- [Qué hace Axolot](#qué-hace-axolot)
- [Hecho para GTA VI](#hecho-para-gta-vi)
- [Cómo se adapta a OBS](#cómo-se-adapta-a-obs)
- [Controles](#controles)
- [Capturadoras: cuál comprar](#capturadoras-cuál-comprar)
- [Guías y consejos](#guías-y-consejos)
- [Temas e idiomas](#temas-e-idiomas)
- [Instalar y compilar](#instalar-y-compilar)
- [Paciencia, por favor](#paciencia-por-favor)
- [Rendimiento medido](#rendimiento-medido)
- [Créditos](#créditos)
- [Aviso legal](#aviso-legal)
- [Hecho con IA](#hecho-con-ia)
- [Historial de estrellas](#historial-de-estrellas)

## Qué hace Axolot

| | |
|---|---|
| **Visor de capturadora** | Muestra una capturadora HDMI por USB en una ventana con muy poco retraso, con menú rápido (Tab, o Select + RB en el control), que se puede arrastrar a otro lugar de la ventana (o moverlo con Ctrl + flechas). El menú, los avisos y las estadísticas solo los ves tú: nunca salen en OBS ni en Discord. |
| **Fluidez AMD (F6)** | Con tarjetas AMD Radeon, AMD FRC agrega imágenes intermedias en Remote Play y en el visor de capturadora: los juegos a 30 fps se ven como a 60, y los de 60 como a 120 si tu monitor llega a 120 Hz. Cuesta medio fotograma de retraso, no funciona con HDR y viene apagada. |
| **Imagen más nítida y fiel** | En una pantalla 1440p o 4K, las Radeon pueden ampliar el stream con AMD VideoSR, y las GeForce RTX pueden ampliar Remote Play y la capturadora con **NVIDIA RTX Video Super Resolution** (F7 en el visor) y pasarlos a HDR con **RTX Video HDR** (F8), solo con el driver. El visor de capturadora tiene nitidez AMD FidelityFX CAS (F5). Los dos visores ubican bien el color y escalan suave. Ver [docs/NVIDIA.es.md](docs/NVIDIA.es.md). |
| **Ajustado a tu PC** | La primera vez que se abre, mira lo que puede hacer tu PC (el decodificador de tu tarjeta gráfica, el procesador, la memoria, la pantalla y si vas por cable o por Wi-Fi) y elige resolución, fps, códec y superresolución, desde un PC de 2012 hasta uno de ahora. No toca lo que ya cambiaste; Ajustes → Stream → «Ajustar para este PC» lo vuelve a hacer. |
| **Modo control** | Mientras ves la capturadora, el control de tu PC llega a la consola por Remote Play con el video apagado. |
| **Clips y grabación** | F9 guarda los últimos 15 s a 5 min, y puedes grabar la partida entera. Cada clip y cada reacción marcan un capítulo en la grabación. Todo esto es opcional y necesita OBS. |
| **Versiones para redes** | Cada clip puede salir también en vertical 1080×1920 para TikTok, Reels y Shorts, en versión para YouTube y con subtítulos locales con whisper.cpp (en la tarjeta gráfica si tu whisper.cpp la trae, si no en el procesador). Viene apagado. |
| **Transmitir en directo** | «Transmitir en directo» desde el menú: Twitch, YouTube, Kick o TikTok por OBS, con el codificador de tu tarjeta gráfica. |
| **Discord** | Rich Presence con el juego que estás jugando. |
| **Inicio, perfiles y modo TV** | Inicio te muestra lo último que jugaste: una portada con un cuadro de tu último clip en esa consola, tus consolas en una fila y los clips recientes. Cada persona de la casa tiene su perfil (con sus ajustes, sus cuentas de PSN y Xbox y su idioma), y el modo TV pone todo a pantalla completa para jugar con el control desde el sillón. |
| **Temas e idiomas** | Quince temas de color, seis fondos de Inicio, y siete idiomas (español, inglés, alemán, francés, japonés, portugués de Brasil y chino simplificado); todo se cambia al momento. El menú de la capturadora también sigue el tema. Cualquiera puede agregar un idioma. |
| **Estabilidad** | Los arreglos recientes del stream de chiaki-ng, y algunos propios. |
| **Rendimiento** | Arranque más rápido (precarga las imágenes de la primera pantalla y lee solo el idioma en uso) y menos CPU por paquete en el cifrado del stream. |

También tiene:
- detectar y registrar consolas;
- Remote Play en tu red o por internet (PSN);
- vibración y gatillos adaptativos del DualSense;
- micrófono;
- NVIDIA VSR;
- cámara virtual de OBS.

### Xbox, PS3 y Linux

- **Remote Play de Xbox**, basado en [Greenlight](https://github.com/unknownskl/greenlight).
  Inicias sesión con tu cuenta Microsoft en Ajustes → Cuentas y tus consolas aparecen en Inicio;
  con un clic abres el stream de tu Xbox en la misma red: video, audio, tu control (con
  vibración) y el micrófono, con las mismas mejoras de imagen, el HUD y las grabaciones que la
  PS5. También la enciendes desde Inicio (el reposo a distancia a veces la Xbox One lo ignora: si
  sigue encendida, apágala con el control). Probado en una Xbox One; las Xbox Series X|S usan el
  mismo Remote Play, pero todavía no se probaron.
- **PS3** por capturadora, con el cable de componentes o el AV: su salida HDMI siempre lleva
  HDCP, así que las capturadoras no la muestran. Elige **PS3** en **Agregar consola** para ver la
  guía de los cables.
- **Linux** (beta). La misma app para CachyOS y Arch, Debian y Ubuntu, Fedora y la Steam Deck:
  Remote Play, Xbox y el visor de capturadora. RTX Video y las mejoras de imagen de AMD siguen
  siendo solo de Windows. Todavía no hay descargas para Linux: compílalo e instálalo desde el
  código con `packaging/linux/instalar.sh` (ver [Instalar y compilar](#instalar-y-compilar)).
  Cada distribución se compila y se prueba en el CI, pero todavía no se probó en una PC con Linux
  de verdad.

## Hecho para GTA VI

Axolot nació para jugar, recortar y compartir partidas de **Grand Theft Auto VI** desde una PS5:

- **Discord** muestra *Grand Theft Auto VI* mientras juegas. El nombre se cambia en Ajustes →
  Clips y OBS → Discord.
- **F9** guarda la persecución de la que acabas de salir vivo, hasta los últimos 5 minutos, y
  puede hacer al momento la versión vertical para TikTok.
- La **fluidez AMD** hace que los modos a 30 fps se vean más suaves en un monitor de PC de alta
  frecuencia.
- El **visor de capturadora** da el menor retraso cuando estás junto a la consola, y
  **Remote Play** sirve para el resto de la casa o para otra ciudad.

Funciona con cualquier juego de PS5 o PS4; GTA VI es simplemente el que probamos primero.

## Cómo se adapta a OBS

OBS Studio es gratis y hace el trabajo pesado: grabar, guardar los clips y transmitir. Axolot
solo le dice qué hacer. **OBS es opcional:** sin él, Axolot se juega normal, y las opciones de
grabar no aparecen; en su lugar sale un botón «Descargar OBS».

1. **Escenas listas.** La primera vez, Axolot agrega una escena a la colección que tengas abierta
   en OBS, con una **Captura de juego** de `axolot.exe` y su audio. Usa tu perfil y tu colección
   activos, no toca tus otras escenas y te avisa si no pudo añadir la escena de Axolot a OBS. El
   menú y los avisos van en una ventana aparte que no se captura, así que en la grabación y en el
   directo solo sale el juego.
2. **Control remoto.** Axolot maneja OBS por **obs-websocket**, que viene incluido desde OBS 28.
   Lo activa por ti y guarda la contraseña en la configuración del propio OBS.
3. **Clips.** F9 guarda el búfer de repetición de OBS: Axolot lo enciende en tu perfil activo y
   guarda los últimos 5 minutos en memoria, no en disco. Luego Axolot recorta lo que elegiste.
4. **Capítulos.** Cada clip y cada reacción automática agregan un capítulo a la grabación (con
   OBS 30.2 o más nuevo y Hybrid MP4).
   Las reacciones automáticas vienen apagadas hasta que las enciendas (la bienvenida pregunta).
   Encendidas, un modelo de sonidos en tu PC reconoce risas y gritos en tu micrófono, y no
   cuentan hablar normal, la música ni el juego que sale de tus parlantes. El audio no se graba
   ni se envía. El modelo (7,5 MB) se baja una sola vez.
5. **Tus carpetas.** Las grabaciones y los clips van donde diga tu perfil de OBS (de entrada,
   tu carpeta Videos), con los nombres y el formato de OBS. Para los clips puedes elegir otra
   carpeta en Ajustes. Las versiones para TikTok y YouTube van a carpetas al lado.
6. **Directo.** La plataforma y la clave de transmisión se configuran en OBS; Axolot nunca ve tu
   clave.
7. **Stream Deck y scripts.** Con **Ajustes › Clips y OBS › Control local (HTTP)**, Stream Deck,
   Bitfocus Companion o un script hacen capturas, graban y guardan clips por `127.0.0.1`, con un
   token. Ver [docs/CONTROL-LOCAL.md](docs/CONTROL-LOCAL.md).

> Revisamos hacer un plugin nativo de OBS. Por ahora obs-websocket hace todo lo que haría un
> plugin, sin romperse con cada actualización de OBS. Si tienes ideas, abre un issue.

## Controles

**No necesitas un control de PlayStation.**
- **DualSense y DualShock 4** funcionan por USB o Bluetooth, con vibración y gatillos
  adaptativos en Remote Play.
- **Xbox, 8BitDo y la mayoría de los genéricos** funcionan por SDL. Axolot los traduce al
  esquema del DualSense, y con combinaciones de Select tienes el botón PS, Create y el touchpad.
- Un **arreglo de sticks** opcional endereza los sticks gastados que se van de lado.
- Las palancas llegan a fondo en todas las direcciones (antes, a fondo a la izquierda o arriba se
  leía como centro).
- **Configurar controles…** (Ajustes › Control) te deja reasignar controles y el teclado desde un
  dibujo del control (toca una parte o elige una fila y presiona lo que quieres asignar, con
  vista en vivo), guardar **perfiles** por control o teclado, y ajustar una **zona muerta radial**
  y el **recorrido** (rango) de cada palanca.
- En Ajustes › Control también tienes **Botones por posición** (sigue la posición física con las
  etiquetas del control, para controles con la A a la derecha) y **Control en segundo plano**
  (sigue mandando el control mientras la ventana está detrás de otra). Ver
  [docs/CONTROLES.md](docs/CONTROLES.md).
- **Teclado y mouse** también funcionan en Remote Play, y el teclado también sirve para jugar con
  la capturadora (Ajustes → Control → Control (Xbox / 8BitDo) → **Teclado con la capturadora**). Las teclas son
  las mismas en los dos.

Con capturadora, el control de tu PC también puede manejar la consola: menú rápido → **Más
ajustes** → **Control de la PC → PS5**.

### Steam y Steam Input

Ajustes → Stream → Opciones avanzadas → Steam agrega **Axolot** y **Axolot · Capturadora** a
tu biblioteca de Steam, con sus propias imágenes, y te dice si ya están. Steam solo lee su
biblioteca al abrirse, así que en Windows Axolot ofrece cerrarlo un momento y volver a abrirlo
en la bandeja. **Quitar de Steam** saca los accesos.

- Después de configurarlo, Axolot pregunta una vez si lo agrega a Steam. **Ofrecer un acceso
  directo en Steam**, en Ajustes, lo apaga.
- **DualSense:** si agregas los accesos con un control de PlayStation conectado, Axolot les
  apaga Steam Input; también está el interruptor **Apagar Steam Input para Axolot**. Con Steam
  Input activo, Steam se queda con el control y pierdes la vibración HD, los gatillos
  adaptativos, el giroscopio y el panel táctil.
- **Xbox y 8BitDo:** funcionan con Steam Input activo o no. Steam se queda con el botón Guía,
  así que usa **Select + Start** para el botón PS.
- **Big Picture y Steam Deck:** si lo abres desde Big Picture (o desde una Steam Deck en modo
  juego), Axolot empieza en el Modo TV. **Modo TV desde Big Picture** lo apaga.
- Si mueves la carpeta de Axolot, la sección te avisa: presiona **Actualizar**.
- En Linux, cierra Steam tú antes de cambiar esto.

## Capturadoras: cuál comprar

No hace falta una capturadora cara. Para la PS5 a 1080p60, lo ideal es una **capturadora USB 3.0
UVC con chip MacroSilicon MS2130 o MS2131**; es la que usamos. Suelen costar unos
**15–30 USD** y tienen:
- 1080p60 sin comprimir (YUY2/NV12) por USB 3.0, es decir, poco retraso;
- paso de 4K HDR, para que tu tele o monitor siga recibiendo la imagen completa;
- nada de drivers: Windows la ve como una webcam.

> ⚠️ **No te confundas al comprar:**
> - **Un splitter HDMI no es una capturadora.** El splitter solo copia la señal a dos pantallas y
>   no se conecta a tu PC; en las tiendas se confunden todo el tiempo. Busca «capturadora USB» y
>   «UVC».
> - **Las «USB 2.0» muy baratas con chip MS2109** solo mandan video comprimido (MJPEG) y muchas
>   no pasan de 1080p30, con más retraso.
> - **No** necesitas un splitter «que quita el HDCP»: la PS5 lo apaga sola en **Configuración →
>   Sistema → HDMI → Habilitar HDCP → desactivado**. Con el HDCP apagado, apps de video como
>   Netflix no reproducen en la PS5; vuelve a encenderlo para ver películas.

Conecta la capturadora a un **puerto USB 3 de atrás de la PC** (casi siempre azul o rojo), no a
un hub ni a los puertos del frente.

## Guías y consejos

**Primeros pasos**
1. En la PS5: **Configuración → Sistema → Uso a distancia → Activar el Uso a distancia**, y luego
   **Emparejar dispositivo** para ver el PIN. (Los nombres pueden variar un poco según el idioma
   de la consola.)
2. En Axolot: **Consolas → Agregar**, y escribe el PIN.
3. Para prenderla desde el modo de reposo: **Configuración → Sistema → Ahorro de energía → Funciones
   disponibles en modo de reposo** → *Mantenerse conectado a Internet* y *Activar el
   encendido de tu PS5 desde la red*.

**Mejor Remote Play**
- Usa **cable de red** en la PS5, en la PC o en las dos. Si es por Wi-Fi, que sea de 5 GHz y
  cerca del router.
- Empieza con **1080p, 60 fps, HEVC**. Si la imagen se rompe, baja primero la tasa de bits y
  después la resolución.
- «Nitidez del video (estilo FSR)», en Ajustes → Imagen, casi no gasta tarjeta gráfica.
- ¿Tienes una Radeon RX 9000? En el visor de capturadora, **Ajustes → Extras → Visor de
  capturadora → Fluidez con IA** (o **F6**, o Enter en el botón de la fluidez del menú rápido) pasa
  de 60 a 120 fps con AMD FSR Frame Generation 4. Axolot no la incluye: al abrir el visor con una
  RX 9000 baja sola unos 30 MB de DLL firmadas por AMD de su GitHub oficial. Suma unos 13 ms de
  retraso a 60 fps. Detalles y
  medidas en [docs/ESCALADO.md](docs/ESCALADO.md).
- **F7** amplía la imagen de la capturadora al tamaño de la ventana con IA: AMD FSR 4 en una RX
  9000 y, en otras tarjetas (Intel Arc, Radeon anteriores), **Intel XeSS**. Se elige en **Ajustes →
  Extras → Visor de capturadora → Ampliación (F7)**. XeSS no viene con Axolot: la primera vez baja
  unos 78 MB firmados por Intel de su GitHub oficial.
- ¿Tu capturadora da HDR? En **Ajustes → Capturadora → HDR de la capturadora** (o en «Más
  ajustes» del menú rápido del visor) elige **HDR de 10 bits** para pedirle P010/Y210, o fuerza
  **HDR10 (PQ)** o **HLG** si deja pasar HDR sin avisar. Con el monitor en HDR se ve en HDR; si
  no, los tonos se adaptan a SDR (BT.2390). Las capturas F12 se guardan en SDR, y la fluidez AMD,
  RTX Video y FSR se pausan mientras llega HDR. Por ahora solo en Windows.
- ¿Juegas con mouse y teclado? En **Ajustes → Control → Mouse como mando** elige **A pie** (el
  mouse mueve la cámara) o **Conducir** (el mouse es el volante), con sensibilidad y suavizado.
  Sirve en Remote Play y en el visor de capturadora (con «Teclado con la capturadora»);
  **Ctrl+Alt+M** suelta el mouse y un clic en la imagen lo vuelve a tomar. Por ahora solo en
  Windows.
- ¿Va a tirones? En el menú rápido, **Informe de rendimiento** mide 3, 5 o 10 minutos (**F10**
  pone una marca en el momento del problema) y guarda una página HTML con los FPS, el 1 % y el
  0,1 % más lentos, los tirones, la espera hasta mostrarse y dos gráficos. Queda en la carpeta
  `Informes`, al lado de TikTok y YouTube, y no sale de tu PC. En el visor de capturadora está
  en **Más ajustes**.
- En **Ajustes → Imagen** también están la saturación, la temperatura, una **LUT de color
  (.cube)** de DaVinci Resolve, Photoshop u OBS (en Windows) y **Suavizar bordes (FXAA)**. Valen
  para Remote Play y el visor de capturadora; las capturas quedan como llegan.
- ¿Juegas a 1080p en una pantalla más grande? La PS5 transmite como mucho a 1080p, así que se amplía
  en la PC: con una Radeon, **Ajustes → Imagen → AMD VideoSR**; con una GeForce RTX, **Ajustes →
  Imagen → NVIDIA RTX Video Super Resolution** (y RTX Video HDR en una pantalla HDR). Ver
  [docs/NVIDIA.es.md](docs/NVIDIA.es.md).
- ¿Un juego a 30 fps? Con una Radeon, **F6** durante el stream (o **Ajustes → Imagen → Fluidez
  AMD**) agrega imágenes intermedias para que se vea como a 60. Suma unos 17 ms de retraso:
  apágala en partidas competitivas.
- Durante el stream, **H** (o Select + RB en el control, o el botón ⚙) abre el menú rápido:
  botón PS, panel táctil, micrófono, escala, pantalla completa, estadísticas, refrescar la imagen,
  las mejoras de imagen de AMD o NVIDIA (**F7**/**F8** para RTX Video), clips y reposo. Se maneja
  con las flechas, Enter y Esc, o con la cruceta, ✕ y ○.

**Teclas del visor de capturadora**

| Tecla | Qué hace | Tecla | Qué hace |
|---|---|---|---|
| Tab / Select + RB | Menú rápido | F6 | Fluidez AMD |
| F1 | Ayuda | F9 | Guardar clip (eliges cuánto) |
| F2 | Colores (BT.709/601) | F11 | Pantalla completa |
| F3 | Modo limpio (sin avisos) | F12 / Select + LB | Captura de pantalla, copiada para Discord |
| F4 | Estadísticas privadas | M, + / − | Silenciar, volumen |
| F5 | Nitidez AMD CAS | Ctrl + Q | Salir |
| F7 | NVIDIA RTX Video (ampliar) | F8 | NVIDIA RTX Video HDR |

**Grabar sin llenar el disco**
- De entrada solo se guardan clips, que viven en memoria hasta que presionas F9.
- «Grabar siempre que juegue» guarda la partida entera con tus ajustes de OBS (varios GB por
  hora). Axolot puede recomprimirla al terminar con la tarjeta gráfica (en AV1 o, si no puede,
  en HEVC) y borrar las partidas viejas después de los días que elijas.

## Temas e idiomas

En **Ajustes → Apariencia**, con una vista previa de Inicio:
- **Tema de color:** *Vice* (atardecer, el de por defecto), *Azulejo* (el azul original),
  *Xochimilco* (jade), *Neón* (violeta), *Grafito* (naranja) y diez más: *Azul clásico*,
  *Verde consola*, *Rojo portátil*, *Retro 8 bits*, *Ciudad nocturna*, *Reino nórdico*,
  *Espartano*, *Velocidad*, *Tierras doradas* y *Espíritu del bosque*. Se cambian al momento.
- **Fondo de Inicio:** las ondas suaves, seis escenas (atardecer, Xochimilco de noche, ciudad
  neón, olas, pantano, azulejos), ninguno o **Tu imagen…** (una PNG o JPG de tu PC, con los
  mismos límites que el fondo de un tema de la comunidad).
- El orden de las tarjetas de Inicio (y cuál va primero), qué se ve en Inicio y el tamaño de
  las tarjetas.

También en **Ajustes → Apariencia**:
- **Idioma:** automático (sigue al de Windows), English, Español (Latinoamérica), Deutsch,
  Français, 日本語, Português (Brasil) o 简体中文.

La primera vez que abres Axolot, una bienvenida corta te pide el idioma, el estilo, cómo juegas
y si guardar un clip cuando te ríes o gritas (**Ajustes → Apariencia → Bienvenida** la muestra
otra vez).

Las traducciones son archivos de texto en
[`crates/chiaki-i18n/locales`](crates/chiaki-i18n/locales). ¿Quieres Axolot en tu idioma? Mira
[docs/TRADUCIR.md](docs/TRADUCIR.md); no hace falta saber Rust.

## Instalar y compilar

**Instalar:** baja `axolot-setup-<versión>.exe` de Releases y ábrelo. Te pregunta para quién es:

- **Solo para mí**: en `%LOCALAPPDATA%\Axolot`, sin permisos de administrador;
- **Todos los usuarios de esta computadora**: en `Archivos de programa` (Windows pide permiso una
  vez). Cada usuario tiene sus propios ajustes, consolas y grabaciones en `%APPDATA%\Axolot`.

Lo pone en el menú Inicio (y en el escritorio si quieres) y en **Aplicaciones instaladas**, desde
donde se desinstala. Al actualizar conserva tus ajustes, consolas y grabaciones, y sigue en el
mismo modo y carpeta. Si no tienes OBS Studio, ofrece instalarlo también (el paquete oficial
`OBSProject.OBSStudio` con winget; Windows pide permiso). Con un lector de pantalla encendido (o
con `--classic`) usa los diálogos normales de Windows.

**Windows Installer (.msi):** `axolot-setup-<versión>.msi` trae los mismos archivos, para Intune,
directivas de grupo o `msiexec`. Por defecto es para tu usuario (`%LOCALAPPDATA%\Programs\Axolot`);
en su ventana también se puede elegir para todos. Usa uno de los dos instaladores: el .msi no se
instala encima del .exe, y el .exe reemplaza una instalación del .msi conservando su carpeta y tus
datos.

Instalación sin preguntas:

| | `axolot-setup-<versión>.exe` | `msiexec /i axolot-setup-<versión>.msi` |
| --- | --- | --- |
| Solo para mí, sin preguntas | `--silent` | `/qn` |
| Para todos (como administrador) | `--silent --all-users` | `/qn MSIINSTALLPERUSER=""` |
| Acceso en el escritorio | `--desktop` / `--no-desktop` | `DESKTOP_SHORTCUT=1` / `DESKTOP_SHORTCUT=0` |
| Sin ningún acceso directo | `--no-shortcuts` | `SIN_ACCESOS=1` |
| Actualizar automáticamente al abrir | `--auto-update` / `--no-auto-update` | `ACTUALIZAR_SOLO=1` |
| Otra carpeta | `--dir <carpeta>` | `INSTALLDIR=<carpeta>` |
| También OBS Studio | `--with-obs` | |
| Desinstalar | **Aplicaciones instaladas**, o su orden para desinstalar sin preguntas | `msiexec /x axolot-setup-<versión>.msi /qn` |

Las opciones del .exe también van en español (`--silencioso`, `--todos`, `--sin-escritorio`…).
Desinstalar conserva tus ajustes, consolas y grabaciones; el desinstalador del .exe también los
borra con `--borrar-datos` (en una instalación solo para ti).

**Portable:** baja `axolot-win64-portable-<versión>.zip`, descomprímelo donde puedas escribir y abre
`axolot.exe`. Los ajustes y datos quedan en la carpeta `data` de al lado.

**Linux (beta, desde el código):** `packaging/linux/instalar.sh` compila Axolot (hace falta
Rust de [rustup](https://rustup.rs); `--dependencias` instala los paquetes para compilar con sudo)
y lo instala para tu usuario en `~/.local`, sin contraseña, o con `--todos` en `/usr/local` (sudo
solo para copiar). Lo agrega al menú de aplicaciones, lleva FFmpeg 7.1 si tu distro no lo trae y
te dice qué bibliotecas faltan. Correrlo otra vez lo actualiza; `--desinstalar` lo quita (tus
ajustes se quedan en `~/.local/share/axolot` salvo con `--borrar-datos`). `--help` muestra el
resto. El mismo script sirve sin clonar nada, por una tubería (`curl -fsSL <URL>/instalar.sh | sh`):
baja la versión, comprueba su SHA-256, pregunta antes de instalar paquetes o Rust y, al correrlo
otra vez, actualiza. En NixOS instala el paquete de Nix (`packaging/linux/nix`, o el `flake.nix`)
y en Fedora Atomic o Bazzite compila dentro de un contenedor de toolbox. Las distros probadas y
cómo se probaron están en [docs/PRUEBAS-LINUX.md](docs/PRUEBAS-LINUX.md).

Necesitas:
- Windows 10/11 x64 y una tarjeta gráfica con DirectX 11;
- una PS5 o PS4 y una cuenta de PSN que pueda usar Remote Play;
- opcional: [OBS Studio](https://obsproject.com/) 30 o más nuevo, y una capturadora UVC.

**Compilar:**

```
cargo build --release
cargo test --workspace
```

FFmpeg 7.1 (compilación shared win64) y Opus se cargan al ejecutar, desde junto al exe; las
variables `CHIAKI_FFMPEG_DIR` y `CHIAKI_OPUS_DIR` se los indican a las pruebas.
`scripts/build-portable-zip.ps1` arma el zip portable.

## Paciencia, por favor

Axolot es un **hobby**: una sola persona, en su tiempo libre, sin fechas. Los issues y pull
requests son bienvenidos y se leen, pero las respuestas pueden tardar. Si reportas un error, el
log de `data\log` ayuda muchísimo. ¡Gracias por probarlo!

## Rendimiento medido

Medimos Axolot junto a otros clientes de Remote Play en una PC, una PS5 y una Xbox One S en la
red de la casa, con programas de prueba que reciben y decodifican el stream durante 60 s sin
dibujarlo. En la PS5, con ASTRO BOT en movimiento a 1080p60, Axolot y chiaki-ng 1.10.1 usaron
unos 34 ms de CPU por segundo cada uno y chiaki-rust 7b95e82, 154; cuando copia cada cuadro a
la memoria del sistema, Axolot usa más CPU que chiaki-ng. En el Inicio de la Xbox, Axolot mostró
el primer cuadro en 3,2 s y Greenlight 2.4.2 en 5,7 s, con 61 y 199 ms/s de CPU. Son los números
de un solo equipo: las tablas, cómo medimos y los límites están en
[Acerca de › Rendimiento medido](https://docs.mjosue.me/es/about/performance/).

## Créditos

Axolot se apoya en el trabajo de otros, que hicieron lo difícil:
- [**chiaki-rust**](https://github.com/muentzee/chiaki-rust), de muentzee: el port a Rust del
  que Axolot es fork (commit `7b95e82`). Su README original, con la arquitectura, está en
  [docs/UPSTREAM-README.md](docs/UPSTREAM-README.md) (en inglés).
- [**chiaki-ng**](https://github.com/chiaki-ng/chiaki-ng) y el
  [**Chiaki**](https://github.com/thestr4ng3r/chiaki) original, de Florian Märkl y colaboradores:
  todo el trabajo del protocolo de Remote Play.
- [**Veyra-NRVideo**](https://github.com/Likely7/Veyra-NRVideo), de Likely7 (GPL-3.0): de ahí
  salieron las ideas de varias mejoras de imagen, que aquí se reescribieron, no se copiaron:
  - la fluidez con AMD FRC, que quita imágenes repetidas y muestra a medio fotograma;
  - el escalado con AMD VideoSR en Remote Play;
  - el arreglo de la ubicación del color;
  - el uso de AMD AMF.
- [**Greenlight**](https://github.com/unknownskl/greenlight), xal-node y xbox-xcloud-player, de
  UnknownSKL (MIT): de ahí sale el inicio de sesión y la API de Remote Play de la sección Xbox.
  La licencia está en `crates/chiaki-xbox/LICENSE-greenlight`.
- [**SoundCraft**](https://github.com/storytold/soundcraft) (MIT o Apache-2.0): con su
  sintetizador y su reverb de placa se hicieron los sonidos de «clip guardado». Las sesiones y
  el script están en `crates/chiaki-plus/assets/sonidos`.
- [**YAMNet**](https://github.com/tensorflow/models/tree/master/research/audioset/yamnet), de
  Google (Apache-2.0), en la conversión a ONNX de [audiojs/yamnet](https://huggingface.co/audiojs/yamnet):
  el modelo de sonidos que reconoce risas y gritos para las reacciones automáticas. Corre con un
  motor propio en Rust y se baja una vez; no viene incluido.
- **AMD**: FidelityFX CAS (MIT, con su aviso en los shaders) y el runtime AMF del driver
  Adrenalin (cabeceras MIT).
- **NVIDIA**: RTX Video Super Resolution y RTX Video HDR con el driver (la extensión del
  procesador de video de Direct3D 11 que también usan VLC, mpv y Chrome); NVIDIA VSR con Maxine.
- [OBS Studio](https://obsproject.com/) y obs-websocket, [FFmpeg](https://ffmpeg.org/),
  [SDL](https://libsdl.org/), [Opus](https://opus-codec.org/) y
  [whisper.cpp](https://github.com/ggml-org/whisper.cpp) (no se incluye).
- Las tipografías [Inter](https://github.com/rsms/inter) y
  [Rubik](https://github.com/googlefonts/rubik) (SIL Open Font License 1.1, en
  `crates/chiaki-ui/assets/fonts`).

**Licencia:** GNU AGPL v3 (ver [LICENSE](LICENSE)). El código
portado de chiaki-ng conserva su aviso `AGPL-3.0-only-OpenSSL`. Axolot es una versión modificada
de chiaki-rust, cambiada por quienes colaboran en Axolot desde noviembre de 2026; el historial de
git registra cada cambio.

Cualquiera puede compartir o incluso vender copias, pero solo con esta misma licencia y con el código fuente completo, que quien lo compre puede compartir gratis. Las versiones oficiales siempre son gratis.

## Aviso legal

Axolot es un proyecto no oficial, hecho **solo para disfrutar** más nuestros juegos.
- **No tiene relación con Sony Interactive Entertainment**, que no lo respalda ni lo patrocina.
  PlayStation, PS4, PS5, DualShock y DualSense son marcas de Sony Interactive Entertainment Inc.
- **No tiene relación con Microsoft ni con Nintendo**, que no lo respaldan ni lo patrocinan. Xbox,
  Xbox One y Xbox Series X|S son marcas de Microsoft Corporation; Nintendo Switch es una marca de
  Nintendo.
- **No tiene relación con Rockstar Games ni con Take-Two Interactive.** Grand Theft Auto y GTA VI
  son marcas suyas; solo mencionamos el juego que jugamos.
- AMD, Radeon, FidelityFX, NVIDIA, RTX, OBS y Discord son marcas de sus dueños.
- Necesitas tu propia consola y una cuenta legítima. Axolot no se salta ninguna autenticación,
  DRM ni protección anticopia.

## Hecho con IA

<p align="center">
  <img src="docs/marca/ia-es-1280x320.png" alt="Hecho con ayuda de IA: código y textos escritos con Claude Code (Anthropic), dirigido por una persona y probado en hardware real" width="100%">
</p>

Casi todo el código nuevo de Axolot y esta documentación se hicieron **con ayuda de IA**, con
[Claude Code](https://claude.com/claude-code) (Anthropic). Una persona decidió qué hacer, lo
probó en hardware real y responde por ello. Cada cambio está en el historial de git.

## Historial de estrellas

<a href="https://star-history.com/#Josue2727/Axolot&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=Josue2727/Axolot&type=Date&theme=dark">
    <img alt="Gráfica del historial de estrellas de Axolot" src="https://api.star-history.com/svg?repos=Josue2727/Axolot&type=Date">
  </picture>
</a>
