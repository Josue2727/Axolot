# Axolot en NVIDIA GeForce RTX

[English](NVIDIA.md) · **Español**

Todo lo de aquí usa solo el driver de NVIDIA: no hace falta ningún SDK, ninguna DLL extra ni
descargar nada. **Axolot se configura solo:** la primera vez que se abre en una PC cuya tarjeta
tiene RTX Video, enciende la superresolución y el HDR (en Remote Play y en el visor). Después se
queda lo que elijas en Ajustes o con F7/F8. Sin una tarjeta NVIDIA (o con un driver viejo) queda
apagado y Ajustes dice por qué.

## Lo que usa Axolot

| Función | Dónde | Cómo se enciende |
|---|---|---|
| **RTX Video Super Resolution** | Remote Play y el visor de capturadora | Remote Play: **Ajustes → Video → NVIDIA RTX Video Super Resolution**. Visor: **F7** o el menú rápido |
| **RTX Video HDR** (SDR → HDR) | Remote Play y el visor de capturadora, en una pantalla con el HDR de Windows encendido | Remote Play: **Ajustes → Video → NVIDIA RTX Video HDR**. Visor: **F8** o el menú rápido |

Son las mismas funciones que usan VLC, mpv y Chrome: la extensión de NVIDIA del procesador de
video de Direct3D 11. En Remote Play el video ahora se queda en la tarjeta gráfica (se decodifica
con D3D11VA, sin copiarlo a la RAM). Con NVIDIA VSR y Maxine no era así: se forzaba el
decodificador CUDA y hacía falta el Video Effects SDK. Maxine sigue ahí de respaldo.

**Requisitos:** una GeForce RTX y el driver 530 o más nuevo para la superresolución, 545 o más
nuevo para el HDR. El HDR también necesita el **HDR de Windows** encendido en esa pantalla.

**Ajustes de la NVIDIA App.** El driver decide la calidad y ahí se puede apagar:
**NVIDIA App → Sistema → Video → RTX Video Enhancement** (en inglés: *System → Video*):
*Super Resolution* (calidad Automática o 1–4) y *High Dynamic Range*. NVIDIA no deja que una app
lea ni cambie esos ajustes. Axolot comprueba al abrirse si la superresolución de verdad cambia la
imagen, y si está apagada en la NVIDIA App, **Ajustes → Video** lo dice y explica dónde
encenderla.

**Cuándo actúa**
- La superresolución solo cuando la ventana es más grande que el video, por ejemplo 1080p en una
  pantalla 1440p o 4K. Al mismo tamaño no hace nada.
- El HDR solo mientras la ventana está en una pantalla con el HDR de Windows encendido. Si mueves
  la ventana a una pantalla SDR, vuelve a SDR solo.
- En Remote Play, la insignia dice «RTX VSR», «RTX HDR» o «RTX VSR · HDR» mientras actúa. En el
  visor, el menú rápido dice «Activa», «Pantalla sin HDR», «Solo NVIDIA RTX», etc.

**Medido en una RTX 5070 Ti (driver 621.40)**

| | Tiempo de GPU por cuadro |
|---|---|
| 720p → 1440p con superresolución | unos 0,8–2 ms (0,1 ms sin ella) |
| 1080p → 4K con superresolución | unos 1–2 ms; el driver trabaja en paralelo, así que el tiempo varía |
| 1080p SDR → HDR10 | unos 0,5–0,7 ms |

No suma ningún cuadro de retraso: cada cuadro se procesa al llegar.

## HDR de la PS5 en Remote Play

Con **Ajustes → Stream → Códec → H265 HDR**, la PS5 manda HDR10 de verdad (HEVC de 10 bits, PQ,
BT.2020). Antes Axolot no abría ese códec. Ahora:

- La GPU lo decodifica en 10 bits (D3D11VA, P010) y Axolot lo dibuja **tal cual en HDR10** si la
  ventana está en una pantalla con el HDR de Windows encendido.
- En una pantalla **sin HDR**, hace *tone mapping* a SDR: el blanco de referencia de HDR (203
  nits) queda como el blanco de la pantalla, lo oscuro y lo medio no cambian, y solo se
  comprimen las luces altas. No se ve lavado.
- Con RTX Video, la **superresolución también actúa sobre el HDR** (sin «RTX Video HDR», que es
  para SDR). Maxine (el SDK de VFX) es solo SDR, así que con H265 HDR no se usa.
- Si la salida de video está en «CPU», Axolot le pide SDR a la consola y lo avisa: el HDR
  necesita el video por la GPU.
- La cámara virtual sigue en 8 bits: con HDR, OBS o Discord lo ven más apagado.

Los juegos que no son HDR llegan en SDR aunque el códec sea H265 HDR; Axolot se da cuenta en cada
cuadro.

## Dos tarjetas gráficas (integrada + dedicada)

Axolot ahora elige **a propósito la tarjeta de alto rendimiento** para Remote Play y para el
visor. Antes tomaba la primera de la lista, y Windows puede poner primero la integrada (por
ejemplo, con la app en «Ahorro de energía» en la configuración de gráficos de Windows). Entonces
la decodificación, lo de AMD y RTX Video irían a la tarjeta equivocada.

**Ajustes → Video** dice qué tarjeta usa Axolot, cuál no usa, y si RTX Video y AMD VideoSR están
disponibles. Para forzar una tarjeta en una prueba, define la variable `AXOLOT_GPU` con
`nvidia`, `amd`, `intel` o parte del nombre.

## Errores arreglados para NVIDIA

- **Remote Play con D3D11VA se veía en negro.** La copia de GPU a GPU suponía un subrecurso por
  cada plano de NV12. En D3D11, el subrecurso *N* de un arreglo NV12 es el corte *N* entero. Con
  FFmpeg en una RTX 5070 Ti se usan los cortes 16 a 19 de 20, así que la copia se salía del
  arreglo y no copiaba nada.
- **La cámara virtual (OBS) fallaba en cada cuadro** con D3D11VA, por lo mismo. Además leía mal
  el puntero COM.
- **La subida desde la CPU (modo de prueba, decodificación por software) dejaba fuera el color**
  en NVIDIA.

`crates/chiaki-render/tests/d3d11va_copia.rs` prueba los tres caminos decodificando de verdad en
la GPU.

## Lo que revisamos y no usamos

**DLSS** (Super Resolution, Frame Generation, Ray Reconstruction, en cualquier versión). Necesita
datos del motor del juego. La guía de Streamline de NVIDIA dice: *"DLSS requires depth, motion
vectors, render-res input color and final-res output color buffers"*. Frame Generation además
pide profundidad, vectores de movimiento, la imagen sin HUD y datos de la cámara. Axolot solo
recibe video, así que DLSS no puede funcionar aquí.

**Reflex** (NvAPI `SetSleepMode`, `Sleep`, marcadores de latencia). Acorta la cola de render
cuando la tarjeta gráfica es el cuello de botella. Axolot no lo es y ya pone como mucho un cuadro
en cola. Lo medimos en una copia del sink de Remote Play: 60 fps en una pantalla de 240 Hz con
RTX VSR en cada cuadro, corriendo cada modo dos veces y en distinto orden. Desde que llega el
cuadro hasta que la GPU termina, la mediana fue de 0,38–0,43 ms en todos los modos (apagado, low
latency + Boost + Sleep, solo Boost), con p95 entre 2,5 y 4,6 ms. La diferencia es ruido, así que
no se incluye.

**NVIDIA Optical Flow FRUC (NvOFFRUC)**, el equivalente de NVIDIA a la «Fluidez AMD». Todavía no
está hecho, por tres razones:
- **Licencia:** la del SDK prohíbe usarlo de forma que quede bajo una licencia de código abierto
  y exige un contrato con cada usuario. Por eso `NvOFFRUC.dll` no puede ir en el zip de Axolot;
  cada quien tendría que bajarla.
- **Descarga:** pide una cuenta de NVIDIA Developer.
- **Hardware:** la última versión (5.0, de 2023) dice «Turing y posteriores» pero no nombra la
  serie RTX 50.
Si se llega a hacer, Axolot buscaría la DLL en una carpeta que elija la persona.

**Maxine Video Frame Generation** (Video Effects SDK). Es interpolación con IA para Ada y
Blackwell. Se distribuye por NGC con una clave de API, trae TensorRT y corre en CUDA. Es
demasiado pesado y difícil de redistribuir para Axolot.

**Lo que usa [Veyra-NRVideo](https://github.com/Likely7/Veyra-NRVideo)** (visor de capturadora
con Direct3D 12). Revisamos su código en noviembre de 2026:
- Superresolución y HDR con el **RTX Video SDK** (NGX) y Maxine, y generación de cuadros con
  Maxine VFG o DLSS-FG alimentado con el Optical Flow del driver. Los tres traen DLL propietarias
  de NVIDIA en su release, y algunas modificadas. Axolot usa el procesador de video de D3D11, que
  ya viene en el driver y acepta HDR10 (P010) directo, sin el «proxy» SDR que Veyra necesita.
- **Parches al driver**: falsifica la arquitectura de la GPU y engancha DLL para destrabar la
  generación de cuadros en RTX 30/40. No se copia.
- Ajustes del proceso: sin EcoQoS, temporizador de 1 ms, MMCSS y prioridad alta. Axolot ya los
  tenía (`chiaki-plus::rendimiento`, el visor y el arranque).
- Ideas que quedan por si hacen falta: medir en vivo la latencia de presentación con
  `GetFrameStatistics` y reparar el perfil de G-SYNC del driver para ventanas.

## NVIDIA Smooth Motion

Smooth Motion es la generación de cuadros del driver (RTX 50 desde el driver 572.16, RTX 40
desde el 581.08) para juegos DirectX 11/12. No necesita código: se enciende por programa en la
NVIDIA App. NVIDIA solo la documenta para «juegos compatibles», nunca para apps de video, y nada
le avisa a una app si está encendida.

Para probarla con el visor de capturadora:
1. **NVIDIA App → Gráficos → Configuración del programa → Agregar** (en inglés: *Graphics → Program
   settings → Add*) → `axolot.exe`.
2. Enciende **Smooth Motion** para ese programa.
3. Abre el visor en pantalla completa (F11) con un juego a 30 fps y enciende las estadísticas
   (F4).
4. Si funciona verás más pasos en el movimiento, con algo de retraso y artefactos en escenas
   rápidas, como en los juegos.

No la uses junto con la fluidez AMD, y si se ve mal, apágala. Axolot solo presenta cuando llega un
cuadro, que no es lo que Smooth Motion espera de un juego.

**Axolot no puede encenderla solo.** Probamos escribir el perfil de `axolot.exe` en el driver por
NvAPI, como hace la NVIDIA App. El driver protege esos ajustes: pide permisos de administrador, y
en el driver 621.40 el ajuste de encenderla ni siquiera aparece entre los que conoce. Por eso
se enciende a mano en la NVIDIA App.

## Si algo no funciona

El log (`data\log`) dice qué pasó. Busca líneas con:
- `GPU en uso` y `GPU-Sink: GPU`: qué tarjeta y qué driver se usan.
- `RTX Video disponible` / `RTX Video apagado`: si el driver lo tiene, o por qué se apagó.
- `GPU-Sink: RTX Video 1920×1080 → 3840×2160`: qué está haciendo.
- `swapchain en HDR10` / `en SDR`: los cambios entre HDR y SDR.
