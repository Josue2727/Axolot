# Video por GPU en Linux

Nota de diseño. Cómo llega el video del stream a la pantalla en Linux, por qué se hizo así y qué
falta.

## El problema

En Windows el video va por una ventana aparte con su propia swapchain de Direct3D 11, debajo de
la ventana de gpui. En Linux no había nada parecido: el decodificador bajaba cada fotograma a
memoria (NV12), la CPU lo convertía a BGRA y gpui lo subía como una imagen más. Eso cuesta una
conversión de 8 MB por fotograma a 1080p (32 MB a 4K) y no deja aplicar nitidez ni viveza.

## Las dos opciones

| | Dentro del renderer de gpui | Superficie propia |
|---|---|---|
| Cómo | El renderer de gpui en Linux (blade, sobre Vulkan) dibuja el video como una primitiva más | `wl_subsurface` en Wayland o ventana hija en X11, con swapchain de Vulkan propia |
| Gamescope (modo juego de la Steam Deck) | Funciona: es la misma ventana | Dudoso: Gamescope compone una ventana por app y las apps van por Xwayland |
| HUD y menús encima | Gratis: es el orden de pintado de gpui | Hay que hacer transparente la ventana de gpui y sincronizar dos superficies |
| Redimensionar, Ajustar/Zoom/Estirar | La misma matemática que el camino por CPU | Reimplementarlo y seguir a la ventana |
| Vsync, ritmo de fotogramas, HDR | Los de gpui (no se controlan) | Control total |
| Costo | Un parche a gpui | Un backend de Vulkan entero, dos protocolos de ventana |

**Se eligió dibujar dentro del renderer de gpui.** Lo decide Gamescope, y además gpui 0.2.2 ya
trae casi todo: su renderer blade tiene una tubería de «superficies» con un sombreador que
convierte Y + CbCr a RGB. Solo la usa macOS (con `CVPixelBuffer`); en Linux la primitiva existe
pero se salta. El parche le da una fuente en Linux.

## El parche de gpui

`vendor/gpui` es gpui 0.2.2 de crates.io (Apache-2.0), sin la carpeta de ejemplos, con cuatro
archivos cambiados (unas 430 líneas). `Cargo.toml` lo engancha con `[patch.crates-io]`. Todo lo
nuevo va tras `cfg(target_os = "linux")`: en Windows compila el mismo código que antes.

- `scene.rs`: `SurfaceFrame` (un fotograma NV12 con un `id`) y `SurfaceColor` (matriz, rango y
  ajustes de imagen).
- `window.rs`: `Window::paint_surface(bounds, frame, color)` para Linux.
- `platform/blade/blade_renderer.rs`: dos texturas por ventana (R8 para la luma, RG8 para el
  croma). Se suben antes de la pasada de dibujo y solo cuando cambia el `id`; al repintar el
  HUD sin fotograma nuevo no se sube nada.
- `platform/blade/shaders.wgsl`: el sombreador de superficies con la matriz y el rango del
  stream, croma alineado a la izquierda, nitidez, viveza, brillo, contraste, gamma, saturación,
  temperatura, FXAA y tramado. La LUT .cube de Ajustes todavía no (le falta una textura 3D al
  sombreador): en Linux no se muestra esa opción.

Límite: un video por ventana (el último que se pinta).

### Costo de mantenerlo

- Para ver el parche: `diff -ru` entre gpui 0.2.2 de crates.io y `vendor/gpui`.
- Subir a un gpui 0.2.x nuevo es volver a copiar el crate y aplicar el diff; los cuatro archivos
  cambian poco entre versiones menores.
- Un gpui con otro renderer en Linux obligaría a reescribir la parte de `blade_renderer.rs`
  (unas 200 líneas); el sombreador y la API (`paint_surface`, `SurfaceFrame`) se conservan.
- Lo ideal es proponerlo a gpui: es la misma API que ya tiene macOS.

## El camino en Axolot

1. El decodificador entrega NV12 en memoria (`chiaki_render::nv12::NV12Frame`).
2. `VideoPresenter::set_frame` lo envuelve en un `SurfaceFrame` sin copiarlo ni convertirlo.
3. La página del stream lo pide con `take_cuadro` y lo pinta con `Cuadro::pintar`, con el mismo
   cálculo de Ajustar/Zoom/Estirar que el camino por CPU.
4. El HUD y el menú se pintan después, así que quedan encima.

Camino de reserva por CPU (el de antes), que sigue entero:

- Ajustes → Video → Salida de video → CPU, o la variable `AXOLOT_VIDEO=cpu`.
- Un fotograma cuyos planos no cuadren con su tamaño va por la CPU.

## Nitidez, viveza y ajustes de imagen

El sombreador hace lo mismo que el del sink de Direct3D 11 en Windows
(`crates/chiaki-render/src/gpu_sink/sys.rs`) y usa los mismos ajustes (Extras → Imagen y
rendimiento):

- **Nitidez**: la luma se escala con Catmull-Rom (9 lecturas) y se afila con AMD FidelityFX CAS,
  la base del RCAS de FSR 1. Basado en `ffx_cas.h`, Copyright (c) 2020 Advanced Micro Devices,
  Inc., licencia MIT; el aviso completo está en `shaders.wgsl`.
- **Viveza**, **brillo**, **contraste**, **gamma** y **tramado**.

No está el escalado EASU de FSR 1: necesita una pasada intermedia en RGB y Windows tampoco lo
usa (allí la opción «FSR» es este mismo CAS sobre Catmull-Rom).

## Lo que falta: cero copias

Hoy el fotograma sigue bajando de la GPU a memoria (`av_hwframe_transfer_data`) y volviendo a
subir. Se ahorra la conversión a BGRA en la CPU, no la ida y vuelta. Para quitarla:

1. Pedir la superficie de VA-API como dmabuf. No hace falta enlazar libva: FFmpeg lo hace con
   `av_hwframe_map` hacia `AV_PIX_FMT_DRM_PRIME` y entrega un `AVDRMFrameDescriptor` (los
   descriptores de archivo, y por plano el desplazamiento, el paso y el modificador).
2. Importarla en Vulkan con `VK_EXT_external_memory_dma_buf` y
   `VK_EXT_image_drm_format_modifier`, una imagen R8 y otra RG8 sobre el mismo dmabuf.
3. Pasar esas dos imágenes al mismo sombreador (un tercer caso de `SurfaceFrame`).

El paso 2 pide otro parche: blade-graphics 0.7.1 (MIT) sabe importar un dmabuf
(`ExternalMemorySource::Dma`), pero como imagen entera, sin modificador ni desplazamiento por
plano, y las superficies NV12 de Mesa en AMD traen las dos cosas.

No está hecho. No se puede probar en la máquina virtual (solo tiene lavapipe y no hay VA-API), y
escribirlo a ciegas sobre dos crates parcheados no es fiable: conviene hacerlo con una GPU
delante.

## Probado y sin probar

- Probado en la VM de Debian 13 (X11, lavapipe): el stream de prueba
  (`CHIAKI_UI_FAKE_STREAM=1`) se ve por el camino de GPU con el HUD encima, y por CPU con
  `AXOLOT_VIDEO=cpu`.
- Sin probar: una GPU de verdad (rendimiento, colores contra Windows), Wayland con GPU real,
  Gamescope, y un stream real con VA-API.
