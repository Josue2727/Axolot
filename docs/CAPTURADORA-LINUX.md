# El visor de la capturadora en Linux

Nota de diseño: cómo se juega la PS5 por una capturadora HDMI USB en Linux y en qué se parece
al visor de Windows.

## Cómo es en Windows

`axolot --capturadora` es un proceso aparte del Axolot normal, con su propia ventana Win32:
video con Media Foundation hacia una swapchain de Direct3D 11, audio con WASAPI, y el menú y
los avisos en una capa propia que no sale en las grabaciones. Son unas 10 000 líneas, casi
todas atadas a Windows; la lógica pura está en `formato.rs` (qué modo pedir, colores, encajar
la imagen) y `menu.rs` (filas, teclas, páginas).

## Cómo es en Linux

**Un proceso aparte, con una sola ventana de gpui.** Se abre igual (`axolot --capturadora`,
desde Inicio o desde Ajustes) y dentro:

| Parte | Windows | Linux |
|---|---|---|
| Captura | Media Foundation | V4L2 (`linux/v4l2.rs`) |
| Formatos | YUY2, NV12, MJPG | los mismos; todo acaba en NV12 (`linux/convertir.rs`) |
| Dibujo | swapchain de D3D11 | `paint_surface` de gpui: NV12 a la GPU por Vulkan |
| Menú y avisos | capa propia de Direct2D | elementos de gpui encima del video |
| Audio | WASAPI | cpal (ALSA; con PipeWire, su puente de ALSA) |
| Elegir modo, colores, menú | `formato.rs`, `menu.rs` | los mismos archivos |

Por qué una ventana de gpui y no una propia con Vulkan:

- **Gamescope** (el modo juego de la Steam Deck) muestra una ventana por app. Una sola ventana
  es justo lo que hay.
- **Ya está hecho el camino del video**: el parche de gpui dibuja NV12 con el mismo sombreador
  (colores, nitidez) que el stream de Remote Play. Ver `VIDEO-GPU-LINUX.md`.
- **El menú sale gratis**: texto, ratón, teclado y escalado son los de gpui.

Lo que se pierde frente a Windows: el control fino del ritmo de presentación (vsync apagado,
VRR) y la capa que no sale en las grabaciones. En Linux, lo que graba OBS es la ventana entera,
con el menú si está abierto.

Por qué un proceso aparte y no una página más de la app: es lo que hace Windows (así
«Agregar a Steam» y los accesos directos valen igual), y el visor no carga el backend de
Remote Play ni toca las consolas.

## Captura: V4L2 sin crate

V4L2 va con `ioctl` directos (`libc`, que ya estaba). Se miraron los crates:

| Crate | Licencia | Estado (crates.io, noviembre de 2026) | Por qué no |
|---|---|---|---|
| `v4l` 0.14.0 | MIT | última versión en mayo de 2023 | sin publicar hace tres años y medio |
| `v4l2r` 0.0.8 | declarada «non-standard» | activo (julio de 2026) | pensado para códecs por hardware; API 0.0.x |
| `nokhwa` 0.10.11 | Apache-2.0 | activo (mayo de 2026) | arrastra su propia pila de imagen y, en Linux, usa `v4l` por debajo |

Lo que hace falta es poco (unas 400 líneas): enumerar dispositivos y modos, elegir formato,
pedir tres búferes compartidos (`mmap`) y leer. La interfaz del kernel es estable, y las pruebas
comprueban el tamaño de cada estructura y los números de `ioctl` contra `<linux/videodev2.h>`.

Para tener poco retraso: tres búferes, lectura sin bloqueo y, si hay más de un fotograma en
cola, se entrega solo el más nuevo.

## MJPEG

Por USB 2 las capturadoras solo dan 1080p60 en MJPEG. Se decodifica con el FFmpeg que Axolot ya
carga (`chiaki_media::mjpeg`), no con un decodificador de JPEG suelto. Se probó `zune-jpeg`
(ya estaba en `Cargo.lock`) y dejaba a medias los fotogramas que escribe FFmpeg; el
decodificador `mjpeg` de FFmpeg conoce las rarezas del MJPEG de las cámaras USB. El FFmpeg
propio de los paquetes ya lo incluye (`packaging/linux/ffmpeg.sh`).

El MJPEG empieza con colores BT.601 de rango completo (es JPEG); YUYV y NV12, con BT.709
limitado. F2 cambia entre los cuatro, como en Windows.

## Audio

Una capturadora HDMI USB es también una tarjeta de sonido. Se encuentra por el mismo aparato USB
que el video (`/sys/class/video4linux/videoN/device/../*/sound/cardM`), no por el nombre, y se
abre con cpal, igual que el audio de Remote Play. Con `--audio <nombre>` se elige otra entrada.

Lo que entra va a una cola corta (20 ms antes de sonar, 60 ms de tope) y la salida
predeterminada la vacía; si la cola pasa del tope se tira lo más viejo, para que el sonido no
se vaya atrasando respecto a la imagen. Entrada y salida van a la misma frecuencia (48 kHz
cuando la capturadora la da), así que no hay remuestreo. M silencia y + y − cambian el volumen,
con la misma curva que en Windows.

Con PipeWire, cpal entra por su puente de ALSA. Si PipeWire tiene tomada la tarjeta de la
capturadora (por ejemplo, porque es la entrada elegida en los ajustes de sonido), abrirla
directamente puede dar «ocupado»: en ese caso sirve `--audio pipewire`.

## Qué hay y qué no

Hecho en Linux: video (YUYV, NV12, MJPEG), audio con volumen y silencio, avisos de señal,
estadísticas (F4), colores (F2) y pantalla completa (F11).

Solo en Windows, por ahora:

- Fluidez AMD (AMF FRC) y RTX Video: dependen de los drivers de Windows.
- Captura de pantalla (F12) al portapapeles.
- Mando y teclado del PC hacia la PS5 por Remote Play sin video.
- Modo streamer («Ya vuelvo» cuando se cae la señal).
