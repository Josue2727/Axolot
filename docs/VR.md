# Pantalla grande en VR

El video del juego en una pantalla virtual dentro de un visor de PC (PS VR2 con su adaptador,
Steam Frame, Quest con Link o Virtual Desktop, Index, Pimax…), como un cine en casa, y se juega
con el control de la consola. Este documento junta la investigación, cómo está hecho, las
decisiones y qué falta probar con un visor de verdad (en casa no hay ninguno conectado al PC: lo
de abajo se probó sin visor).

**Viene apagado.** Mientras no se encienda en Ajustes, no se carga nada de OpenXR ni se copia
ningún cuadro: lo único que corre es leer en el registro qué runtime de OpenXR está elegido
cuando se abre Ajustes › Imagen.

## Qué hay

| Parte | Dónde | Qué hace |
|---|---|---|
| Detección del runtime | `crates/chiaki-vr/src/runtime.rs` | Lo mismo que mira el loader de Khronos, sin cargar nada: `XR_RUNTIME_JSON`; en Windows `HKLM\SOFTWARE\Khronos\OpenXR\1` › `ActiveRuntime`; en Linux `~/.config/openxr/1/active_runtime.json`, `$XDG_CONFIG_DIRS` (o `/etc/xdg`) y `/etc/openxr/1/`. Lee el manifiesto (nombre y biblioteca) y dice «listo», «no hay» o «roto». |
| La cuenta del panel | `crates/chiaki-vr/src/panel.rs` | Ancho y distancia (1–10 m, de fábrica 3 m a 2,5 m ≈ 62° de ancho, unas 135 pulgadas en 16:9), alto según la forma del video, posición y orientación delante de quien mira (sistema de OpenXR: +Y arriba, −Z adelante). |
| Sesión de OpenXR | `crates/chiaki-vr/src/sesion.rs` (Windows, feature `openxr`) | Hilo `axolot-vr`: carga el runtime, sesión D3D11 en la GPU que pide el visor, espacio `LOCAL`, una capa *quad* con el video. Si el visor está apagado, reintenta cada 2 s mientras siga pedido. |
| Paso del cuadro | `chiaki_vr::entregar` (en `crates/chiaki-render/src/gpu_sink/sys.rs`, `draw_and_present`) | Después de dibujar el cuadro en la ventana y antes de presentarlo, copia la parte del video a una textura compartida con el hilo del visor. Son 8 líneas que no hacen nada si el visor no está pedido. |
| Empezar y parar | `crates/chiaki-ui/src/pages/stream/state.rs` | Al llegar a «Jugando» se abre el visor (si está encendido en Ajustes); al terminar la sesión por cualquier camino (`stop_threads`), se cierra. Si no se pudo, aviso: el juego sigue en el monitor. |
| Ajustes | Ajustes › Imagen › avanzadas › **Pantalla grande en VR** (`pages/settings/vr.rs`, `chiaki-settings/src/vr_ajustes.rs`) | Interruptor, qué runtime hay (o qué falta), cómo va el visor, ancho y distancia. Sin runtime el interruptor no aparece (salvo que ya esté encendido, para poder apagarlo). |
| Textos | `crates/chiaki-i18n/locales*/*/vr.toml` | 7 idiomas completos y los 23 borradores. |

Claves de `settings.ini`: `settings/vr_pantalla_grande` (bool, `false`), `settings/vr_ancho` y
`settings/vr_distancia` (metros, 1–10).

## Visores

Axolot no habla con ningún visor en particular: habla con **el runtime de OpenXR** que esté
elegido en Windows, y el runtime se encarga del visor.

| Visor | Cómo llega al PC | Runtime de OpenXR | Notas |
|---|---|---|---|
| **PS VR2** | Adaptador oficial para PC de Sony (desde el 7/8/2024, US$59,99): DisplayPort 1.4 directo a la gráfica (no por USB-C), USB directo y Bluetooth 4.0 (el del PC o un adaptador). | **SteamVR**, con la **PlayStation VR2 App** de Steam instalada (la necesita siempre, no solo al configurar). | En PC no hay HDR, ni seguimiento de ojos, ni vibración del visor, ni gatillos adaptativos (sí vibración en los Sense). No importa acá: Axolot usa el control de la consola. Requisitos mínimos de Sony: GTX 1650 / RX 5500 XT; recomendado RTX 3060 / RX 6600 XT. |
| **Steam Frame** (Valve) | Visor autónomo pensado ante todo para jugar por streaming desde el PC: un adaptador USB de Wi-Fi 6E (6 GHz) hace un enlace directo con el PC; «streaming foveado» con seguimiento de ojos. | **SteamVR** (Valve lo da como compatible con SteamVR y OpenXR). | Como todo visor por streaming, suma su propia latencia de codificación y radio (ver Latencia). |
| Quest 2/3/Pro | Link / Air Link | Meta (o SteamVR si se elige) | Con **Virtual Desktop**, su runtime VDXR. |
| Index, Vive, Pimax, Bigscreen Beyond… | Cable | SteamVR (o el del fabricante) | |
| Windows Mixed Reality | — | — | Microsoft lo quitó de Windows 11 24H2; no se consideró. |

Fuentes: [Sony: preparar el PS VR2 para PC](https://www.playstation.com/support/hardware/pc-prepare-ps-vr2/),
[PlayStation Blog: adaptador para PC](https://blog.playstation.com/?p=392612),
[PlayStation VR2 App en Steam](https://store.steampowered.com/app/2580190),
[Steamworks: Steam Frame](https://partner.steamgames.com/doc/steamhardware/steamframe),
[UploadVR: anuncio del Steam Frame](https://uploadvr.com/valve-steam-frame-official-announcement-features-details).

## Dependencia nueva: `openxr`

| | |
|---|---|
| Crates | [`openxr` 0.22.0](https://crates.io/crates/openxr) y su `openxr-sys` 0.14.0 (Cargo.lock no suma nada más: `libc` ya estaba). |
| Licencia | MIT OR Apache-2.0 (las dos; verificada en el `Cargo.toml` publicado). Compatible con la AGPL-3.0 de Axolot. |
| Repositorio | [github.com/Ralith/openxrs](https://github.com/Ralith/openxrs) (Benjamin Saunders), generado del registro XML de Khronos. |
| Mantenimiento | Activo: 0.19.0 (jul 2024), 0.20.0 (24/12/2025), 0.21.0 (4/1/2026), 0.21.1 (15/1/2026), 0.22.0 (17/9/2026). ~1 millón de descargas. |
| Documentación | [docs.rs/openxr](https://docs.rs/openxr) (el módulo `d3d` es solo de Windows y docs.rs no lo muestra: se leyó en el código del crate). |
| Cómo se usa | `default-features = false`: **sin** `loaded` (que cargaría `openxr_loader.dll` con `libloading`) y **sin** `static` (que compilaría el loader de C++). Axolot negocia directamente con el runtime (`xrNegotiateLoaderRuntimeInterface`, lo mismo que hace el loader) y le pasa su `xrGetInstanceProcAddr` a `Entry::from_get_instance_proc_addr`. Así no hay que repartir ninguna DLL ni compilar C++. Lo que se pierde: las capas de API de OpenXR (validación, etc.), que no hacen falta para esto. |

El feature `openxr` de `chiaki-vr` viene encendido (es solo código; no hace nada hasta que se
enciende en Ajustes). Para sacarlo del todo: `default = []` en `crates/chiaki-vr/Cargo.toml`; la
sección de Ajustes desaparece y `chiaki_vr::iniciar` responde que la compilación no trae VR.

## Cómo pasa el cuadro al visor

```
hilo del video (chiaki-render)                  hilo axolot-vr (chiaki-vr)
  decodifica (D3D11VA) → shaders (color,           xrWaitFrame / xrBeginFrame
  nitidez, AMD SR / RTX) → búfer de la ventana     ¿clave 1 libre? → copia a una imagen
  └─ copia la parte del video ──► textura ──────►     de la cadena de OpenXR (BGRA8 sRGB)
     (si la clave 0 está libre)   compartida          y la suelta con la clave 0
  Present() al monitor            (keyed mutex)    xrEndFrame con una capa quad
                                                   └─► el compositor del visor la pone en el
                                                       espacio y la corrige con la cabeza
```

- **Sin pasar por la CPU**: son dos copias dentro de la GPU (ventana → textura compartida →
  imagen del visor). Un cuadro de 1080p son 8 MB: decenas de microsegundos en la GPU. Una
  prueba headless (`el_cuadro_pasa_al_dispositivo_del_visor`) lo comprueba con dos
  dispositivos D3D11 reales.
- **Nadie espera a nadie**: la textura compartida tiene un *keyed mutex* y los dos lados lo piden
  sin espera. Si el visor la está leyendo, ese cuadro no va (el monitor no se frena); si no
  llega un cuadro nuevo, la capa repite la última imagen soltada (OpenXR lo hace solo).
- **¿Por qué no el mismo dispositivo D3D11?** Se podría dar a OpenXR el `ID3D11Device` del sink
  (`XR_KHR_D3D11_enable` lo permite) y dibujar directo en la imagen del visor, ahorrando una
  copia. Se descartó: el ritmo de OpenXR (`xrWaitFrame` bloquea hasta el próximo cuadro del
  visor) tendría que vivir en el hilo del video y lo frenaría a la frecuencia del visor, y el
  contexto inmediato de D3D11 no se puede usar desde dos hilos.
- **¿Por qué el búfer de la ventana y no el cuadro decodificado?** Así el visor recibe la imagen
  ya convertida y con todo lo de Ajustes › Imagen (brillo, contraste, nitidez, superresolución
  AMD, RTX Video) sin duplicar shaders. El precio: el visor recibe la resolución con la que se ve
  la ventana. **Con la ventana chica, la pantalla virtual se ve borrosa**: conviene jugar con la
  ventana grande o en pantalla completa. Mejora posible: dibujar también a una textura del
  tamaño del video.
- **Misma GPU**: el runtime dice en qué GPU quiere la sesión (LUID). Si el video sale por otra
  (equipos con dos gráficas), no se abre y queda en el registro; hay que elegir esa GPU.
- **Solo SDR**: con la ventana en HDR10 (RTX Video HDR o HDR de la consola) no se copia nada
  (el formato es otro y habría que convertir el PQ). El PS VR2 en PC tampoco tiene HDR.
- **Solo con la salida de video por GPU** (Ajustes › Imagen › Salida de video, de fábrica
  «auto», que en Windows ya va por GPU). Por CPU el sink no existe: Ajustes lo avisa y, al
  empezar el juego, sale el aviso de que no se pudo.
- La imagen va en BGRA8 **sRGB** si el runtime lo ofrece (lo normal): el búfer de la ventana ya
  está en sRGB y así el compositor no lo aclara de más.

## Latencia

Lo que se suma respecto al monitor (el monitor no cambia: la copia va antes del `Present` y no
espera):

- **Esperar el próximo cuadro del visor**: entre 0 y un cuadro, en promedio medio cuadro
  (90 Hz: ~5,5 ms; 120 Hz: ~4 ms).
- **El compositor del visor**: alrededor de un cuadro (90 Hz: ~11 ms; 120 Hz: ~8 ms).
- **Las dos copias**: despreciable (<0,1 ms).
- **Visores por streaming** (Steam Frame, Quest por Air Link o Virtual Desktop): su propia
  codificación y radio, típicamente 20–40 ms más.

En total, con cable, unos **10–20 ms** más que el monitor; por streaming, algo más. Como el
compositor corrige la capa con el movimiento de la cabeza, la pantalla virtual queda firme
aunque el juego vaya a 60 fps.

**Ritmo**: un juego a 60 fps en un visor a 90 Hz muestra cada cuadro 1 o 2 veces (no parejo);
a 120 Hz, exactamente 2. Con el PS VR2, conviene elegir 120 Hz en SteamVR para juegos a 60 fps.

## Controles

Se juega con **el control de la consola**, como siempre. El mando ya se lee en segundo plano
(`SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS=1` en `chiaki-input`), así que sigue andando aunque el
foco lo tenga SteamVR. Los controles del visor (Sense, Index…) no se usan.

## El menú de Axolot en el visor

En esta primera versión **no**: en el visor solo está el video. El menú de Axolot (HUD, menú
rápido, desconectar) sigue en la ventana del monitor. Mientras tanto, el escritorio de Windows
se puede ver desde el menú de SteamVR (o con Desktop+), y ahí está la ventana de Axolot.

Para después, de más simple a más trabajo:

1. Una segunda capa *quad* con la ventana de Axolot entera, capturada con
   Windows.Graphics.Capture (o con el búfer de la ventana de gpui), debajo o al costado del
   video. Los clics seguirían siendo con el mouse.
2. Un menú propio en el visor manejado con el control (abrir con una combinación, como el menú
   rápido): dibujar el menú rápido de gpui a una textura y mandarla como capa.
3. Una pantalla curva (`XR_KHR_composition_layer_cylinder`) en vez de plana.

## Decisiones

- **Apagado de fábrica y en «avanzadas»** de Ajustes › Imagen: todavía no se probó con un visor.
- **Capa *quad* y no dibujar en 3D**: el compositor del visor pone el rectángulo en el espacio, lo
  corrige con la cabeza y lo muestra con la mejor calidad que puede (sin pasar por el
  reescalado de una imagen por ojo). Axolot no necesita motor 3D, shaders ni matrices de vista.
- **Espacio `LOCAL`**: la pantalla queda delante de donde se miraba al abrir la sesión, a la
  altura de los ojos, y no sigue la cabeza. Para volver a centrarla, el «recentrar» del runtime
  (en SteamVR, desde su menú; en Quest, mantener el botón de Meta).
- **Sin loader de Khronos** (ver Dependencia nueva): menos piezas que repartir; Axolot hace solo
  la parte del loader que necesita (leer el manifiesto activo y negociar).
- **Hilo propio para el visor** y textura compartida con *keyed mutex* (ver arriba).
- **Sin red**: nada de esto abre sockets (ni en las pruebas).
- **Linux**: la detección del runtime ya busca donde busca el loader (Monado, SteamVR, WiVRn),
  pero la sesión no está hecha (necesitaría Vulkan u OpenGL y el sink de video de Linux). La
  sección de Ajustes no aparece en Linux.
- **Visor de capturadora** (`chiaki-captura`, PS3 y otras consolas por capturadora): no está
  conectado; se podría hacer igual llamando a `chiaki_vr::entregar` en su dibujo.

## Pruebas automáticas (sin visor)

- `chiaki-vr`: manifiestos (nombre, ruta relativa y absoluta, rotos), detección con archivos de
  prueba (el primero que existe, «no hay», «roto»), rutas de Linux en el orden del loader,
  cuenta del panel (tamaño, ángulo, pulgadas, límites, NaN), posición y orientación delante de
  quien mira, yaw de una orientación, recorte del video dentro de la ventana, y
  `el_cuadro_pasa_al_dispositivo_del_visor` (dos dispositivos D3D11 sin ventana: lo que copia el
  hilo del video llega al otro por la textura compartida, solo la parte del video, y el mutex
  vuelve al video). También compila y pasa sin el feature (`--no-default-features`).
- `chiaki-settings`: viene apagado, los metros se acotan (y NaN vuelve al de fábrica).
- `chiaki-ui`: `sin_runtime_no_se_enciende_y_dice_que_falta` (qué filas se ven según el runtime,
  el estado del visor y la salida de video).
- `chiaki-i18n`: las claves y marcadores de `vr.toml` coinciden en todos los idiomas.

Ninguna prueba llama a `chiaki_vr::iniciar` en Windows (en un PC con SteamVR abriría el visor).

## Qué probar con un visor

1. Sin ningún runtime: Ajustes › Imagen › avanzadas › Pantalla grande en VR dice que falta el
   runtime y no deja encenderlo.
2. Con SteamVR instalado y elegido como runtime de OpenXR: dice «SteamVR (OpenXR)»; encenderlo
   muestra ancho y distancia.
3. Empezar un juego con el visor puesto: el video aparece delante, a la altura de los ojos, del
   tamaño elegido, con los colores como en el monitor (ni lavados ni oscuros).
4. Empezar con el visor apagado o sin poner: «Esperando al visor»; al ponérselo, aparece.
5. Cambiar el tamaño de la ventana durante el juego: el panel se rehace sin cortes largos.
6. Mirar a los lados y moverse: la pantalla queda firme en su lugar; «recentrar» de SteamVR la
   trae al frente.
7. El control de la consola funciona con el foco en SteamVR.
8. Desconectar o terminar la sesión: el visor vuelve a SteamVR (Axolot sale de la lista de
   aplicaciones de OpenXR) y no queda nada abierto.
9. Comparar la latencia con el monitor (por ejemplo, filmando los dos con el celular a 240 fps):
   esperable 10–20 ms más con cable.
10. PS VR2 a 90 y a 120 Hz con un juego a 60 fps: a 120 Hz, movimiento más parejo.
11. Steam Frame por su adaptador de Wi-Fi: que se vea y cuánto suma.
12. Un PC con dos GPU (integrada y dedicada): si el video va por otra GPU que el visor, el aviso
    aparece y el registro lo explica.
13. Con HDR encendido (RTX Video HDR o HDR de la consola): el visor no muestra imagen (esperado);
    revisar que no se cuelgue nada.
