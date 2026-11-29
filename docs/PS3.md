# La PS3 en Axolot

Nota de investigación y plan (28/11/2026). Nada de esto se probó con una PS3 real: no hay una a
mano. No hubo tráfico de red hacia consolas ni PSN; de Sony solo se leyeron páginas públicas del
manual de la PS3.

## En corto

- **Lo que ya funciona: la PS3 por capturadora.** Con el cable de componentes o el cable AV y
  una capturadora que tenga esa entrada, la PS3 se ve en el visor de siempre (clips, grabación,
  transmisión). En «Qué conectas» hay una tarjeta «PS3» con la guía de los cables, y en Inicio
  y en Consolas aparece como «PS3». El visor la nombra en sus avisos y da el consejo que le toca
  (componentes o AV, nada de HDCP de la PS5).
- **Por HDMI no se puede.** La PS3 protege siempre su salida HDMI con HDCP, así que las
  capturadoras no la muestran. Este proyecto no documenta ni recomienda aparatos para quitar
  HDCP.
- **Remote Play de la PS3: por ahora, no.** El protocolo está bastante estudiado (Open-RP), pero
  para conectarse hace falta un registro que hoy solo se consigue con una PSP o una PS3
  modificadas, o con el programa de Sony para VAIO parcheado. Además, el cifrado usa claves
  sacadas del firmware de Sony, que no deben ir en un repositorio público. Más abajo están los
  detalles y un plan por fases por si algún día cambia.

## La PS3 por capturadora

### Cómo se usa

«Agregar» › **PS3** › Conexión › Dispositivo › Listo. La guía pide:

1. Cable de componentes (verde, azul y rojo) o cable AV (amarillo), conectado a una capturadora
   que tenga esa entrada.
2. El sonido por los conectores blanco y rojo, a la entrada de audio de la capturadora.
3. El cable HDMI desconectado de la PS3: si queda puesto, la consola puede no mandar imagen por
   los otros (Elgato lo advierte en su guía para la PS3).
4. En la PS3, Ajustes › Ajustes de pantalla › Ajustes de salida de vídeo: «Componente /
   D-Terminal» con 720p y 1080i marcados (con el cable AV, «Compuesto / S Vídeo»).

Si después de cambiar la salida no llega imagen, se apaga la PS3 y se enciende manteniendo el
botón de encendido unos cinco segundos: vuelve a la resolución estándar (manual de la PS3).

Qué resoluciones da cada cable, según el manual de la PS3:

| Cable | NTSC | PAL |
|---|---|---|
| Componentes / D-Terminal | 1080p, 1080i, 720p, 480p, 480i | 1080p, 1080i, 720p, 576p, 576i |
| AV MULTI / SCART | 480p, 480i | 576p, 576i |
| Compuesto (AV) / S Vídeo | 480i | 576i |

La guía recomienda 720p y 1080i porque son las que suelen aceptar las capturadoras con entrada
de componentes. La PS3 también ofrece 1080p por componentes; conviene marcar solo lo que diga
el manual de la capturadora. 720p es progresivo y evita el desentrelazado (ver Limitaciones).

### Cómo se guarda

- La capturadora elegida sigue en `plus/captura_dispositivo`, como antes.
- Nuevo: `plus/captura_consolas` dice qué llega por cada capturadora, como lista corta
  (`chiaki_settings::lista_ini`) de `nombre + fuente` (ver `chiaki_settings::captura`). Las
  fuentes son `ps3` (de esta tarjeta) y, desde «Agregar» › Capturadora › «Tu consola», `ps5`,
  `ps4`, `xbox`, `switch` u `otra`. Sin la clave, o sin esa capturadora en la lista, la consola no
  se sabe y todo sigue como antes. Así lo guardado antes se lee igual (lo prueban
  `captura::tests::sin_la_clave_no_se_sabe_como_antes` y
  `settings_tests::plus_captura_consolas_es_compatible_con_lo_guardado`), y una fuente que esta
  versión no conozca se lee como «no se sabe» sin borrarla.
- El visor (otro proceso) lee la misma clave y la confirma con la capturadora que abre de
  verdad (`chiaki_captura::consola`).
- Va por capturadora y no para todas: con dos capturadoras (una con la PS3 por componentes y
  otra por HDMI), elegir una en Ajustes › Capturadora muestra la que corresponde.
- En Inicio la capturadora conserva su id (`captura`), así que la principal, el orden y los
  recientes siguen igual. En «Recientes» la PS3 se guarda como `ps3`; una versión anterior de
  Axolot se salta esa entrada, como todo lo que no entiende.
- Es del equipo, no del perfil: no sale en la tarjeta de los perfiles y se copia al crear uno,
  como `plus/captura_dispositivo`.

### El perfil de invitado

El invitado solo ve lo que va por la capturadora, y también ve la PS3. Su límite es no tener
cuentas (PSN, Xbox) ni consolas vinculadas con sus claves; la PS3 por capturadora no usa
ninguna de las dos: es el mismo visor local, con otro nombre y otro dibujo en Inicio.

### Lo que el visor dice de la PS3

- Sin señal: «Sin señal de la PS3» y revisar el cable de componentes o AV. Imagen negra: que la
  PS3 no deja quitar el HDCP por HDMI y que va por componentes o AV.
- Las capturas van a `Imágenes\PS3` (`PS3 2026-….png`) y los clips sin juego se llaman «PS3 …».
  Lo de antes, sin consola elegida, sigue en `Imágenes\PS5`.
- Discord nombra la PS3 (por ejemplo «PS3 · Capturadora») y usa el juego fijo de Ajustes, si
  hay: no se busca nada en la red.
- No hay fila «Control de la PC → PS5»: ese control va por Remote Play de la PS5 o la PS4.

### Limitaciones

- **Sin desentrelazar.** El visor no desentrelaza. Si la capturadora entrega cuadros
  entrelazados (480i, 576i o 1080i sin procesar), se verán peines en los movimientos. Muchas
  capturadoras con entrada analógica desentrelazan solas; si no, conviene 720p. Quedó para la
  fase 1 (ver abajo por qué no entró todavía).
- **Señal analógica.** Por componentes la imagen es buena, pero no igual que por HDMI. Por AV es
  definición estándar.
- **Sin probar.** Ni la guía ni el visor se probaron con una PS3: hace falta una consola, el
  cable y una capturadora con esa entrada.

## Remote Play de la PS3

### Qué es y qué se puede jugar

Sony lo ofreció para PSP y PS Vita, para computadoras VAIO (desde el sistema 3.30 de la PS3,
en 2010) y para algunos teléfonos y tabletas Xperia. Desde el Remote Play se puede usar el XMB
(música, video, fotos y algunos ajustes; no discos Blu-ray ni DVD) y juegos de PlayStation 1
(desde fines de 2007, también los de disco). Juegos de PS3 hay pocos: el desarrollador tenía
que activarlo en cada juego, y casi nadie lo hizo. Entre los que sí: Lair, LEGO Batman, la
serie PixelJunk, Peggle y Zuma, y para PS Vita algunas remasterizaciones como God of War
Collection o Ico & Shadow of the Colossus Collection. Con firmware modificado se puede forzar en
más juegos; queda fuera de Axolot.

### El protocolo (PREMO), según Open-RP

Lo que sigue sale de leer el código de Open-RP (`orp.h`, `orp.cpp`, `orp-conf.h`), que
implementa el lado del cliente como si fuera una PSP. Las notas de PsOldRemotePlay coinciden y
agregan lo que vieron en el firmware 4.90.

- **Puerto:** 9293, TCP y UDP.
- **Descubrimiento:** difusión UDP con `SRCH` (4 bytes). La PS3 responde `RESP` (156 bytes):
  MAC (bytes 10–15), apodo (128 bytes) y un id `NPX` (12 bytes).
- **Encender:** paquete mágico de Wake-on-LAN a la MAC de la PS3.
- **Sesión:** HTTP. `GET /sce/premo/session` con cabeceras `PREMO-PSPID` (base64 de 16 bytes),
  `PREMO-Version: 0.3`, `PREMO-Mode: PREMO`, `PREMO-Platform-Info` (`PSP`, `Phone`, `PC` o
  `VITA`), `PREMO-UserName`, `PREMO-Trans: capable` y, por internet, `PREMO-SIGNIN-ID`. La PS3
  responde con `SessionID`, `PREMO-Nonce`, `PREMO-Exec-Mode` (`VSH`, `GAME` o `PS1`) y los
  códecs elegidos.
- **Autenticación:** con las claves del registro (una clave de 16 bytes, el id del dispositivo y
  su MAC). Clave AES = clave del registro XOR una clave estática; IV = nonce XOR otra clave
  estática. `PREMO-Auth` = base64 de AES-128-CBC de la MAC rellenada con ceros a 16 bytes. Para
  cambiar la tasa de bits o cerrar la sesión se usa la misma cuenta con los 4 primeros bytes de
  la clave alterados. Según PsOldRemotePlay, el nonce se arma distinto en cada plataforma (PSP,
  teléfono, PC, Vita), con otra clave estática para cada una.
- **Video y audio:** `GET /sce/premo/session/video` y `/audio`, flujos largos de paquetes con
  cabecera de 32 bytes (tipo, número de cuadro, reloj de 90 kHz, largo en big-endian…). Van
  cifrados con AES-128-CBC (IV reiniciado en cada paquete) los cuadros clave de video y el audio;
  el resto, en claro.
- **Códecs:** video H.264 (`AVC`) o MPEG-4 parte 2 (`M4V`), 480×272 a 30 cuadros por segundo
  para la PSP, de 256 a 1024 kbit/s. Audio ATRAC3 (`AT3`) o AAC (`M4A`), 48 kHz estéreo. No
  pude confirmar qué resoluciones pide la versión para PC o Vita.
- **Mando:** `POST /sce/premo/session/pad` con bloques de 128 bytes (hasta 60 por envío), con la
  asignación de botones del DualShock 3.

### El registro: lo que bloquea

La PS3 solo acepta dispositivos registrados desde sus ajustes de Remote Play («Register
Device» en inglés). Ningún proyecto abierto hace ese registro hoy:

- **Open-RP no registra.** Usaba una PSP ya registrada con firmware modificado y su homebrew
  «ORP Exporter», que copiaba de la PSP la clave, el id y la MAC.
- **PsOldRemotePlay** (2026) reprodujo la sesión, pero el registro (`POST /sce/premo/regist`)
  sigue fallando con el error 80029820 tras 22 intentos: falta un valor de 8 bytes del IV que
  no se sabe de dónde sale. Su alternativa es escribir el dispositivo a mano en el registro de
  la PS3 (`xRegistry.sys`) por FTP, lo que exige una PS3 con firmware modificado o HEN.
- **El programa para VAIO** («Remote Play with PlayStation 3») sí registra una PC, pero solo
  corre en VAIO. Desde 2012 circulan parches de la comunidad que cambian sus DLL y su ejecutable
  para usarlo en cualquier PC con Windows (PS3 con sistema 3.30 o más nuevo, adaptador Wi-Fi
  para emparejar). Son binarios de Sony modificados: no se pueden reutilizar ni redistribuir, y
  aquí no se recomiendan.

### Repositorios encontrados

Búsqueda en GitHub (repos, forks y código), GitLab y el archivo de Google Code. Codeberg no
respondió (conexión rechazada).

| Repositorio | Licencia | Último commit | Qué es | ¿Sirve? |
|---|---|---|---|---|
| [shoobyban/open-rp](https://github.com/shoobyban/open-rp) | GPL-2.0-or-later (cabeceras de los `.cpp`; el `LICENSE.md` es el texto de la GPL v2) | 01/01/2015 | Open Remote Play de Darryl Sokoloski («Dashhacker»), 2009–2014: cliente en C++ con SDL 1.2 y FFmpeg 0.7. El repo original (`dsokoloski/open-rp`) ya no existe; este conserva la historia. | Es la referencia del protocolo. La licencia es compatible, pero `keys/keys.cpp` trae las claves de Sony y el registro necesita una PSP modificada. |
| [code.google.com/archive/p/open-rp](https://code.google.com/archive/p/open-rp) | «gpl2» en la ficha | svn, hasta 2012 | El proyecto antes de pasar a GitHub. | Solo historia. |
| Forks de open-rp: [4cecoder/open-rp](https://github.com/4cecoder/open-rp), [fariouche/open-rp](https://github.com/fariouche/open-rp), [Marianoa213/open-rpe](https://github.com/Marianoa213/open-rpe) y otros 27 (copias sin cambios o con los mismos arreglos de 2016) | GPL-2.0-or-later | 05/10/2025, 12/04/2016 y 23/10/2026 | Compilación en macOS con Apple Silicon y FFmpeg nuevo; arreglos para FFmpeg y wxWidgets nuevos; solo CI. | Lo mismo que Open-RP; nada nuevo del protocolo. |
| [dsdmsa/PsOldRemotePlay](https://github.com/dsdmsa/PsOldRemotePlay) | Ninguna (todos los derechos reservados) | 06/04/2026 | Cliente en Kotlin Multiplatform y notas de ingeniería inversa del firmware 4.90. Registro bloqueado. | Solo para leer: sin licencia no se puede copiar código. |
| [Netoaltevir00/PsOldRemotePlay](https://github.com/Netoaltevir00/PsOldRemotePlay) | Ninguna | 14/11/2026 | Copia del anterior. | Igual. |
| [queenkjuul/open-remote-py](https://github.com/queenkjuul/open-remote-py) | GPL-3.0 | 15/11/2024 | Solo README y LICENSE. | No: está vacío. |
| [Blario94CreatorIG/DualLink-Remote](https://github.com/Blario94CreatorIG/DualLink-Remote) | Ninguna | 16/08/2026 | Plantilla de AI Studio, sin código. | No. |
| [TheRealFame/OpenRemotePlay](https://github.com/TheRealFame/OpenRemotePlay) | MIT | 30/10/2026 | Otro protocolo (WebRTC) con el mismo nombre. | No tiene que ver. |

Licencias, para Axolot (AGPL-3.0-only): el código GPL-2.0-or-later de Open-RP se puede usar
bajo la GPL v3, que permite combinarlo con código AGPL v3 (sección 13 de ambas), con sus
créditos. Lo que no tiene licencia no se puede copiar. Y las claves de Sony no son de Open-RP:
su licencia no las cubre.

### Por qué no se implementa ahora

Para hacer un crate de protocolo se pidió una referencia con licencia compatible y que lo
implementado se pudiera verificar sin consola. La licencia está, pero el resto no:

1. **No hay con qué conectarse.** Sin registro no hay sesión, y hoy registrar exige una PSP o
   una PS3 modificadas, o el programa de Sony parcheado. El proyecto no tiene una PS3 para
   probar, y Axolot no debería empujar a nadie a modificar su consola.
2. **Las claves estáticas son de Sony.** Salen del firmware. Ponerlas en un repositorio que va a
   ser público es un riesgo legal (leyes contra la elusión de protecciones, como la sección 1201
   de la DMCA; Sony demandó en 2011 por la publicación de claves de la PS3) y no es algo que la
   licencia de Open-RP pueda dar.
3. **No hay vectores de referencia.** Open-RP no tiene pruebas ni capturas de tráfico. Vectores
   hechos por nosotros (con claves de mentira) solo probarían que el código coincide consigo
   mismo, no con una PS3.
4. **Lo que se gana es poco.** 480×272 a menos de 1 Mbit/s, en el XMB, juegos de PS1 y unos
   pocos de PS3. Por componentes, la capturadora da 720p o 1080i en todos los juegos.

### Plan por fases

- **Fase 0 (hecha):** la PS3 por capturadora en «Qué conectas», Inicio y Consolas, el visor con
  los textos de cada consola, y este documento.
- **Fase 1 (capturadora, sin consola):** desentrelazado en el visor para 480i, 576i y 1080i, con
  pruebas sobre cuadros entrelazados sintéticos. Es lo que más mejora la PS3 por componentes o
  AV, y también sirve para otras consolas analógicas. No entró todavía porque no es un cambio
  chico: muchas capturadoras USB dicen que su imagen es progresiva aunque traiga los dos campos
  mezclados, así que hace falta un interruptor en el menú del visor (no basta con leer
  `MF_MT_INTERLACE_MODE` o el `field` de V4L2), un sombreador en los dos dibujantes (D3D11 en
  Windows y gpui en Linux) y probarlo con una capturadora que entregue cuadros entrelazados.
- **Fase 2 (Remote Play, solo si cambia algo):** empezar solo si aparece un registro abierto
  que no necesite hardware modificado, con licencia compatible. Las claves estáticas nunca irían
  en el repositorio: las pondría cada persona en un archivo propio. Entonces sí: crate
  `chiaki-ps3` detrás de un ajuste experimental apagado y oculto, marcado «en pruebas», con lo
  que se puede probar sin consola (leer `RESP`, armar las cabeceras `PREMO-*`, leer la cabecera
  de 32 bytes, AES-128-CBC con claves de mentira comparado con OpenSSL).
- **Fase 3:** decodificar (H.264 con lo que ya hay; MPEG-4 parte 2 y ATRAC3 necesitarían otro
  decodificador), escalar los 480×272 con la superresolución, y el mando con `chiaki-input`.
- **Fase 4:** probar con una PS3 real. Sin consola, no hay forma de cerrar esto.

## Fuentes

- Open-RP: [código](https://github.com/shoobyban/open-rp) (`README.md`, `AUTHORS`, `orp.h`,
  `orp.cpp`, `orp-conf.h`, `keys/keys.cpp`) y
  [ficha de Google Code](https://code.google.com/archive/p/open-rp).
- PsOldRemotePlay: [README y RESEARCH_STATUS.md](https://github.com/dsdmsa/PsOldRemotePlay).
- Manual de la PS3: [Remote Play](https://manuals.playstation.net/document/en/ps3/current/remoteplay/remoteplay.html)
  y [ajustes de salida de video](https://manuals.playstation.net/document/en/ps3/current/settings/videooutput.html)
  (también en español, alemán, francés, japonés y portugués).
- Elgato: [la PS3 y las capturadoras actuales](https://help.elgato.com/hc/en-us/articles/33789257509649-PlayStation-3-PS3-is-not-supported-by-modern-Elgato-Capture-Cards)
  y [la PS3 con Game Capture HD](https://help.elgato.com/hc/en-us/articles/360028242471-PlayStation-3-PS3-and-Elgato-Game-Capture-HD-setup).
- Wikipedia: [Remote Play](https://en.wikipedia.org/wiki/Remote_Play) (dispositivos, juegos de
  PS1 y lista de juegos de PS3).
- Las guías de los parches para el programa de VAIO (2012 y 2015) no se enlazan: reparten
  binarios de Sony modificados.
