# Superresolución y generación de cuadros en el visor de capturadora (FSR, XeSS, DLSS)

Qué se hizo, por qué y qué queda por decidir. Solo afecta al **visor de capturadora**
(`axolot --capturadora`); Remote Play no pasa por aquí.

## Resumen

| Técnica | Estado | Por qué |
|---|---|---|
| **AMD FSR 4** (superresolución con IA) | Hecho, **apagado de entrada** (F7 con una GPU que no es NVIDIA, o el menú rápido) | La DLL la instala el driver AMD: no se reparte nada (+0 MB en el instalador). |
| AMD FSR 3.1 | En el crate (`Preferencia::Fsr3`), **no se usa en el visor** | Sin el jitter de cámara de un juego, queda por debajo del bilineal actual (medido, abajo). |
| **Intel XeSS** (superresolución con IA) | Hecho, **apagado de entrada** (F7; Ajustes → «Ampliación (F7)»: Automático = FSR 4 en una RX 9000, si no XeSS) | Para quien no tiene una RX 9000 (Intel Arc, Radeon anteriores). La DLL firmada por Intel (~78 MB, ISSL) se baja de su GitHub la primera vez que se enciende (+0 MB en el instalador). Calidad sin medir todavía. Detalle en «Intel XeSS». |
| NVIDIA DLSS | No se puede | Su licencia prohíbe someterlo a una licencia abierta (AGPL). Para NVIDIA ya está RTX Video (F7/F8). |
| **AMD FSR Frame Generation 4** (generación de cuadros con IA) | Hecho, **apagado de entrada** (F6 en una RX 9000, Ajustes → Extras → Visor de capturadora, o Enter en el botón de la fluidez del menú rápido) | Otro motor de la fluidez (F6): la intermedia la hace FSR FG 4 en vez de AMF FRC. El driver solo trae FG 1.1.2, así que las DLL firmadas del SDK (~30 MB) se bajan solas del GitHub de AMD al abrir el visor con una RX 9000 (+0 MB en el instalador). Detalle abajo. |
| **AMD AFMF** (generación de cuadros del driver) | Hecho, **sin tocar de entrada** (fila «AFMF del driver» del menú rápido, con una AMD) | Ajuste de toda la tarjeta por ADLX (`amdadlx64.dll` del driver): el visor lo enciende solo mientras está abierto y al cerrarse lo deja como estaba (ver `crates/chiaki-captura/src/afmf.rs`). Sin probar en pantalla. |

Decisiones tomadas sin consultar (Josue pidió no esperar): todo apagado de entrada, nada de
Remote Play tocado, nada redistribuido, y FSR 3.1 fuera del visor por las medidas. En la
generación de cuadros, además: motor de la fluidez en vez de un presentador D3D12 propio, la
opción del menú dentro del botón de la fluidez (Enter rota el motor; no hace falta otro botón).
Después Josue pidió que F6 use la IA, que las DLL de AMD se instalen solas y sumar XeSS (ver
«Decisiones»). Todas se revierten con un cambio chico.

## Cómo funciona

```
fotograma YUV (D3D11) ──pasada 1:1──▶ RGB en textura compartida (D3D12 ⇄ D3D11)
     │                                        │
     │ luma en la CPU: ¿corte de escena?      ▼
     └──────────────────────────────▶ flujo óptico (D3D11, compute) ──▶ vectores RG16F
                                              │ cerca compartida: D3D11 avisa, D3D12 espera
                                              ▼
                               FSR 4 (D3D12, API de FidelityFX del driver)
                                              │ D3D12 avisa, D3D11 espera
                                              ▼
                        salida del tamaño de la ventana ──▶ se dibuja 1:1 (+ CAS si está)
```

- **Código**: crate `crates/chiaki-escalado` (Windows) y `crates/chiaki-captura/src/escalado.rs`
  (el visor). Nada nuevo de terceros: `windows 0.62` y `libloading 0.8` ya estaban en el
  workspace (`chiaki-amf`, `chiaki-media`, `chiaki-input`).
- **Sin copias entre APIs**: las texturas se crean en D3D12 (`D3D12_HEAP_FLAG_SHARED`) y D3D11 las
  abre con `OpenSharedResource1`; la sincronización es una cerca compartida
  (`ID3D11DeviceContext4::Signal/Wait`), toda en la GPU.
  Medido en la RX 9060 XT (driver 26.11.2): D3D11 solo abre texturas de D3D12 con
  `ALLOW_RENDER_TARGET`, y las que llevan UAV o son `R16G16_FLOAT`/`R32_FLOAT` solo con
  `ALLOW_SIMULTANEOUS_ACCESS` (si no, `E_INVALIDARG`).
- **Vectores de movimiento**: el video no los trae, así que se calculan (`flujo.hlsl`, propio):
  pirámide de luma (hasta 5 niveles), búsqueda por bloques de 8×8 (SAD) de lo grueso a lo fino,
  dos pasos de Lucas–Kanade para los decimales (la parábola sobre la SAD se quedaba en 3,33 px
  cuando eran 3,5, y FSR 3 lo mostraba como arrastre) y, por píxel, el mejor de los vectores de
  los bloques vecinos. Sin profundidad: cero con profundidad invertida e infinita; sin jitter.
- **Cortes de escena**: histograma y media de la luma en la CPU (una muestra de cada pocas); en un
  corte FSR descarta su historia (`reset`).
- **Si algo falla**: el visor sigue por el camino de siempre y el menú dice por qué («Solo AMD»,
  «Solo Radeon RX 9000», «Error (mira el log)»). Crear FSR tarda 0,1–0,5 s: al cambiar el tamaño
  de la ventana se espera a que quede quieta 300 ms (mientras, bilineal).
- **Latencia**: ningún cuadro de retraso; suma el tiempo de GPU de la tabla de abajo antes de
  presentar.

## Fuentes y licencias

| Componente | Fuente (oficial) | Versión / hash | Licencia | ¿Va en el instalador? |
|---|---|---|---|---|
| Cabeceras de la API de FidelityFX (`ffx_api.h`, `ffx_api_types.h`, `ffx_upscale.h`, `ffx_api_dx12.h`) | github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK | tag `v2.4.0`, commit `7539ae8b6568ad29ed78a753404351daf3b5cca7`. SHA-256: `ffx_api.h` 4d9dcf24…82b4bf, `ffx_api_types.h` 53f07c11…70c46c, `ffx_upscale.h` 13091e7f…6fca4d, `ffx_api_dx12.h` c9afbc3c…bf530 | MIT | No: solo se reescribieron en Rust las estructuras y constantes que hacen falta (`chiaki-escalado/src/ffx.rs`, con el aviso MIT). |
| `amd_fidelityfx_dx12.dll` (FSR 4 «4.1.2 *», FSR 3.1.3, FSR 2.3.2) | La instala el driver AMD Adrenalin en `C:\Windows\System32` | 1.0.1.39157, 6 667 280 bytes, SHA-256 `4de903ef72bd4669ef9448c46c879d60ff3a386f240f11535e955c7670928670`, firmada (Microsoft Windows Hardware Compatibility Publisher) | Binaria de AMD (sin ingeniería inversa) | **No**: se carga del sistema, como `amfrt64.dll` (fluidez) o el driver NVIDIA (RTX Video). |
| Cabeceras de generación de cuadros (`ffx_framegeneration.h`, `dx12/ffx_api_framegeneration_dx12.h`) | El mismo repo | v2.4.0 (mismo commit). SHA-256: `ffx_framegeneration.h` bc78a18a…6557ca1, `ffx_api_framegeneration_dx12.h` 8ddb1cb7…7ef0ed | MIT | No: solo las estructuras y constantes, reescritas en Rust (`ffx.rs`, con prueba de tamaños y desplazamientos). |
| DLL firmadas del SDK para FSR FG 4.0.2: `amd_fidelityfx_loader_dx12.dll` y `amd_fidelityfx_framegeneration_dx12.dll` | El mismo repo, `Kits/FidelityFX/signedbin/` | v2.4.0 (mismo commit). Loader: 39 184 bytes, SHA-256 `e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb`. Framegeneration: 29 679 376 bytes, SHA-256 `e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6` | Binaria de AMD: copiar y repartir **solo en binario**, sin ingeniería inversa, con su aviso | **No**: el visor las baja de `raw.githubusercontent.com` en ese commit, solo si se enciende la fluidez con IA, y comprueba tamaño y SHA-256 antes de cada carga (`chiaki-escalado/src/sdk.rs`; carpeta `amd-fsr-fg` en los datos de Axolot). La superresolución sigue saliendo del driver. |
| Runtime de D3D12 (Agility SDK) | El de Windows | `D3D12Core.dll` 10.0.26100.9818 (SDK 616), modelo de shader 6.8 | De Windows | **No** hace falta repartir `D3D12Core.dll`: FSR FG pide modelo de shader 6.6 y Windows 11, y se comprueba al cargarlo. |
| Cabeceras de Intel XeSS (`xess.h`, `xess_d3d12.h`) | github.com/intel/xess | tag `v3.0.2` (objeto `5ec517a49a1ba8c4ad640361e4eb5227bf0742a5`, commit `8fe81bdbbaf00b3c1b733fd0d830c333dc84e6f0`); `xess.h` SHA-256 98dc435f…6e3319 | Intel Simplified Software License | No: solo las estructuras, enumeraciones y firmas que hacen falta, reescritas en Rust (`chiaki-escalado/src/xess.rs`, con prueba de tamaños). |
| `libxess.dll` (Intel XeSS-SR) | El mismo repo, `bin/libxess.dll` | Mismo commit (la misma DLL que en `main`). 77 795 704 bytes, SHA-256 `251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7`, versión de archivo 2.0.2.68, firmada (Intel Corporation). Con su `LICENSE.txt` (4 194 bytes, SHA-256 `784be42c39a4a4d03cf85d88e15e59d75828fca773ce45b8dbfffbd7eaf208df`) | Intel Simplified Software License: usar y repartir sin modificar, con su aviso; sin ingeniería inversa | **No**: el visor la baja de `raw.githubusercontent.com` en ese commit la primera vez que amplía con XeSS, junto a la licencia (`LICENSE-xess.txt`), y comprueba tamaño y SHA-256 antes de cada carga (`sdk::XESS`; carpeta `intel-xess` en los datos de Axolot). |
| NVIDIA DLSS SDK | github.com/NVIDIA/DLSS | — | NVIDIA RTX SDKs License: la cláusula 4.e prohíbe someterlo a licencias de código abierto | No (incompatible con AGPL). |

No se usó código de Veyra-NRVideo (GPL-3.0, C++, con partes que parchean el driver) ni nada de
sitios no oficiales.

## Medidas

**Método.** `cargo run --release -p chiaki-escalado --example medir_escalado -- --calidad`.
Sin ventana: dispositivo D3D11 sin swapchain en la GPU de alto rendimiento (RX 9060 XT, driver
26.11.2, Windows 11). Video sintético generado en la CPU (`prueba::patron`, no clips de nadie):
ondas de varias frecuencias, tablero de 48 px, HUD quieto con rayas finas, paneo de
(3,5; −1,25) px por cuadro y un corte cada 60 cuadros (escena más oscura o más clara): 270
cuadros, 30 de calentamiento y 240 medidos. Tiempo de GPU con marcas de tiempo (D3D11 para el
flujo, D3D12 para FSR), esperando el resultado de cada cuadro; mediana y p95. Memoria: la que
informa FSR, el flujo y las texturas compartidas; «Proceso Δ» = memoria de video local del
proceso antes y después (DXGI). Los cortes se detectaron 5 de 5.

Dos corridas seguidas (A · B), ms de GPU por cuadro, mediana / p95:

| Caso | FSR | Flujo (ms) | FSR (ms) | Total (ms) | Crear (ms) | Memoria: FSR / flujo y compartidas / proceso Δ (MB) |
|---|---|---|---|---|---|---|
| 1080p → 1440p | 4 («4.1.2 *») | 0,74/0,93 · 1,09/1,11 | 1,51/1,83 · 2,08/2,10 | 2,25/2,77 · 3,18/3,20 | 371 · 452 | 196 / 49 / 281 |
| 1080p → 1440p | 3.1.3 | 1,09/1,11 · 1,09/1,11 | 1,23/1,25 · 1,24/1,25 | 2,32/2,36 · 2,33/2,35 | 314 · 419 | 151 / 49 / 242 |
| 1080p → 4K | 4 («4.1.2 *») | 0,65/0,66 · 0,65/0,66 | 3,46/3,54 · 3,47/3,52 | 4,11/4,19 · 4,12/4,17 | 575 · 384 | 317 / 66 / 419 |
| 1080p → 4K | 3.1.3 | 0,81/1,09 · 0,78/1,08 | 1,51/2,02 · 1,46/1,96 | 2,32/3,10 · 2,25/3,03 | 346 · 384 | 226 / 66 / 333 |
| 720p → 1440p | 4 («4.1.2 *») | 0,30/0,40 · 0,30/0,30 | 1,36/1,73 · 1,35/1,37 | 1,66/2,14 · 1,65/1,67 | 416 · 264 | 196 / 29 / 244 |
| 720p → 1440p | 3.1.3 | 0,51/0,51 · 0,40/0,50 | 0,91/0,93 · 0,73/0,91 | 1,42/1,45 · 1,12/1,41 | 520 · 331 | 101 / 29 / 156 |

Las diferencias entre corridas (p. ej. el flujo a 1080p: 0,74 o 1,09 ms) son de los relojes de la
GPU: con una carga corta y una espera por cuadro, la tarjeta no siempre sube a su frecuencia
máxima. Con el visor real (un cuadro cada 16,7 ms) puede pasar lo mismo.

Referencia de AMD (documentación de FSR 4 en el SDK v2.4.0, RX 9060 XT): 0,58 ms a 1080p de
salida y 3,43 ms a 4K; 81 MB a 1080p y 318 MB a 4K. Lo medido a 4K (3,5 ms, 317 MB) coincide.

**Calidad.** 1080p → 4K: la entrada es la escena renderizada a 4K y promediada 2×2 (como un juego
a 1080p); la referencia, la misma escena a 4K. PSNR de la luma de los últimos 5 de 30 cuadros,
sin los 64 px del borde (por donde entra escena nueva) ni el HUD (rayas de 3 px que a media
resolución ya no existen).

| Escena | Bilineal (visor sin FSR) | FSR 4 + flujo | FSR 3.1 + flujo |
|---|---|---|---|
| Quieta | 37,31 dB | 37,32 dB | 30,81 dB |
| Paneo de (3,5; −1,25) px por cuadro | 35,24 dB | **37,40 dB** | 33,21 dB |

Lectura: con la imagen quieta FSR 4 queda igual que el bilineal (no hay de dónde sacar detalle
sin jitter); en movimiento, FSR 4 gana ~2 dB. FSR 3.1 pierde contra el bilineal en los dos
casos: por eso el visor no lo usa. El contenido sintético es suave; con un juego real (bordes,
texto, ruido de la capturadora) la diferencia puede ser otra: falta probarlo en pantalla.

## Lo que no se pudo probar

- **El visor en pantalla con la capturadora** (regla: nada de ventanas en su PC). Sí se probó el
  `Gpu` del visor sin ventana (`cargo test -p chiaki-captura fsr_en_el_visor -- --ignored`):
  1080p YUY2 → 4K por FSR 4, mismo brillo medio que el bilineal, no se reprocesa el mismo cuadro,
  a 1:1 no actúa y apagado vuelve al camino normal.
- Contenido real de juego (solo sintético).
- FSR junto con la fluidez AMD (F6): el código lo contempla (toma la imagen de la fluidez), sin
  probar.
- La iGPU Intel y GPUs AMD sin FSR 4: el código dice «Solo Radeon RX 9000» (sin probar en ellas).
- Linux: FSR es solo Windows (`cfg(windows)`); la fila no aparece en el visor de Linux.
- **FSR FG en pantalla**: ni en ventana ni en pantalla completa, ni con FreeSync ni el vsync de
  verdad, ni con la capturadora (solo `ia_en_la_gpu` sin ventana y el ejemplo). La descarga sí
  se probó contra GitHub (`sdk::descargar`, prueba `baja_de_github`: 30 MB en 1,2 s, hashes
  bien), pero no desde el visor abierto, ni la opción de Ajustes con la app abierta.
- FSR FG en otras GPU (RX 7000 o anteriores, NVIDIA, Intel): el código no baja nada y dice
  «Solo RX 9000» o «Solo AMD» (sin probar en ellas). En Linux no existe (ni la fila de Ajustes).

## Generación de cuadros (AMD FSR Frame Generation 4)

Lo que aporta acá: pasar los 60 fps de la capturadora (MS2131, 1080p60 YUY2) a 120 en un monitor
de 165 Hz con FreeSync, como la fluidez AMD (F6, AMF FRC), pero con la IA de AMD.

### ¿Sirve con video de una capturadora?

Sí. FSR FG 4.0.2 (la versión con IA del SDK v2.4.0) se probó sin ventana con cuadros de video:

- **Entradas que pide**: color (el cuadro real nuevo), vectores de movimiento, profundidad, datos
  de cámara, `frameID`, tiempo entre cuadros y `reset`. El video no trae vectores ni profundidad:
  los vectores salen del **flujo óptico propio** (el mismo de FSR 4), la profundidad es una
  textura en 0 con las banderas de profundidad invertida e infinita (todo «lejos»), la cámara
  queda quieta (sin jitter) y `reset` va al empezar, en cada corte de escena (`corte::Detector`)
  y cuando el ritmo se corta (sin señal, cambio de modo).
- **Cómo presenta**: FSR FG tiene tres formas: (1) su swapchain de D3D12, que reemplaza la de
  DXGI y presenta los cuadros generados con su propio hilo de ritmo; (2) callbacks sobre esa
  swapchain; (3) **despacho a mano** sin swapchain
  (`FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`), que deja la intermedia en una
  textura nuestra. El visor usa la (3).
- **¿La trae el driver?** No: `amd_fidelityfx_dx12.dll` (System32) da FSR 4 para ampliar, pero
  solo FG **1.1.2** (FSR 3, sin IA) y su swapchain 1.1.2. FSR FG 4 necesita las dos DLL firmadas
  del SDK (tabla de fuentes). Su licencia deja repartirlas solo en binario y sin ingeniería
  inversa; como con FSR 4, meter binarios cerrados de AMD en el instalador de un programa AGPL es
  dudoso, así que **no se reparten**: se bajan a pedido del GitHub oficial (commit y SHA-256
  fijos).
- **Agility SDK**: no hace falta. El runtime de Windows 11 de esta PC es el SDK 616 con modelo de
  shader 6.8; FSR FG pide 6.6 (se comprueba). AMD pide Windows 11 y una Radeon RX 9000.

### Cómo funciona

Es otro **motor de la fluidez** (`chiaki-captura/src/interpolar.rs` y `fluidez_ia.rs`), no un
presentador aparte:

```
cuadro distinto ──Gpu::a_rgb──▶ BGRA8 ──copia──▶ textura compartida (D3D11 ⇄ D3D12)
                                                   │ flujo óptico (D3D11) → vectores RG16F
                                                   │ cerca: D3D11 avisa, D3D12 espera
                                                   ▼
                                  FSR FG 4 (D3D12, ffxDispatch a mano, profundidad 0)
                                                   │ D3D12 avisa, D3D11 espera
                                                   ▼
      la cola del visor: cada intermedia y el real a su hora en la grilla del compás (compas.rs)
```

- Mismo ritmo para FRC y la IA (`compas.rs`, ver «Ritmo, FreeSync, ×N y HUD» abajo), mismas
  repetidas fuera, misma regla de «caben» con la `Histeresis` de 1 s y mismo temporizador.
- **El menú, los avisos y las estadísticas nunca se interpolan**: se dibujan después, sobre la
  imagen ya elegida (en pantalla completa con `Capa::para_la_imagen` → `Pantalla::poner_encima`).
  Con la swapchain de AMD habría que registrarlos como interfaz aparte
  (`FFX_API_CONFIGURE_DESC_TYPE_FRAMEGENERATIONSWAPCHAIN_REGISTERUIRESOURCE_DX12`) y rehacer la
  capa.
- Igual en ventana y en pantalla completa. El ritmo propio de la swapchain de AMD no se usa (con
  vsync y en ventana tampoco ayudaría).
- **Encender**: Ajustes → Extras → Visor de capturadora → «Fluidez con IA», o en el menú rápido
  Enter (o un clic) en el botón de la fluidez, que rota Apagada → FRC → IA → Apagada. F6 sigue
  encendiendo FRC y apaga lo que haya: **nunca van las dos**. No hay botón nuevo: con una GPU AMD
  el menú ya tiene la fluidez y AFMF lado a lado, y ← → se mueven entre ellos (prueba
  `fluidez_elige_motor_con_enter`). La opción se guarda en Ajustes (`plus/visor_fsr_fg`) y el visor
  la relee si cambia con él abierto. Con una señal HDR de la capturadora la fluidez (FRC o IA) se
  pausa, como RTX Video y FSR.
- **Al encenderla**, en otro hilo y sin congelar el video (sigue sin intermedias): (1) mira que el
  driver tenga FSR 4, o sea una RX 9000, **antes de bajar nada** («IA · Solo RX 9000» si no);
  (2) comprueba las DLL o las baja («IA · Bajando de AMD… 40 %»); (3) crea un FSR FG de usar y
  tirar para que el driver deje los shaders en su caché («IA · Preparando…»; 1,7 s, o 5,9 s la
  primera vez). Luego el del visor se crea con el primer cuadro: 0,35–0,41 s, **una vez, en el
  hilo del visor** (un tirón al encenderla o al cambiar la resolución de la capturadora).
- **Si falla** (sin conexión, otra GPU, error de FSR FG): vuelve al camino D3D11 de siempre al
  instante, sin cerrar el visor, con un aviso y la fila con el motivo («IA · Sin descargar»,
  «IA · Solo RX 9000», «IA · Error (mira el log)»). La opción queda: se intenta otra vez con → en
  esa fila o al volver a abrir el visor.
- **Código**: `chiaki-escalado/src/generacion.rs` (FSR FG + flujo, `Interpolador`), `sdk.rs`
  (bajar y comprobar las DLL), `marcas.rs` (marcas de tiempo de GPU) y, en el visor,
  `fluidez_ia.rs`. `sha2` y `ureq` ya estaban en el workspace (actualizador, Xbox): no entra
  ningún paquete nuevo.

### Ritmo, FreeSync, ×N y HUD (01/12/2026)

Josue lo miró en su pantalla (165 Hz, FreeSync encendido) y pidió hacerlo más maduro, revisando
proyectos parecidos. De [PushFPS](https://github.com/DosukaSOL/PushFPS) (y
[Veyra](https://github.com/Likely7/Veyra-NRVideo), en el que se basa) se tomaron **solo ideas**:
son GPL-3.0 y no se copió código. Lo medido en su pantalla con una captura sin ventana
(DDA, borrada después):

- **El monitor se quedaba en 165 Hz fijos** con FreeSync encendido: cada imagen duraba 2 o 3
  refrescos (12 o 18 ms), un tironeo parejo. Microsoft lo explica: en ventana (y sin bordes a
  pantalla completa) la frecuencia variable necesita `Present(0, DXGI_PRESENT_ALLOW_TEARING)`; con
  `Present(1, 0)` el monitor no varía
  ([Variable refresh rate displays](https://learn.microsoft.com/windows/win32/direct3ddxgi/variable-refresh-rate-displays)).
- **Las llegadas a 30 fps por una capturadora a 60 vienen desparejas** (17/50 ms en vez de 33/33)
  y el visor mostraba cada imagen cuando llegaba.

Lo que cambió:

- **Compás** (`chiaki-captura/src/compas.rs`, sin GPU, con pruebas): el periodo es la mediana de
  los últimos 31 intervalos y la grilla sale de una recta por mínimos cuadrados (6–16 cuadros
  distintos) con enganche de fase. Cada real se muestra **en su punto de la grilla** con un
  retraso fijo (el margen de la GPU más un colchón de 2 ms, que sube al toque si hace falta y baja
  despacio): una llegada a destiempo se «repara» en vez de verse. Las intermedias se reparten a
  partes iguales entre dos reales. Un hueco de más de 100 ms es un corte (se muestra ya). El fps
  de las estadísticas sale de la pendiente, no del último intervalo (ya no salta a 125 con una
  ráfaga). Idea de «pacing repair» de PushFPS.
- **FreeSync** (`vrr.rs`): Axolot lee con ADLX (`IDisplayFreeSync`, solo lectura) si el monitor de
  la ventana tiene FreeSync encendido; si sí, presenta con `ALLOW_TEARING` cada imagen a su hora y
  sin pasar de los Hz del monitor (con más, cortaría la imagen). Con otras tarjetas o sin FreeSync,
  todo como antes (`plus/visor_vsync`). Cabeceras: [ADLX](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX)
  (`SDK/Include/IDisplays.h`, `IDisplaySettings.h`).
- **×3 y ×4: no, por ahora.** El código reparte cualquier número de intermedias por tramo
  (`compas::multiplicador`: con FreeSync, el mayor n ≤ 4 con fps·n ≤ 0,92·Hz; con Hz fijos, un
  múltiplo exacto o ×2), pero **FSR FG 4.0.2 (SDK v2.4.0) solo genera una**: acepta
  `numGeneratedFrames` de hasta 4 sin dar error y deja negras la 2.ª y la 3.ª (medido el 01/12 en
  la RX 9060 XT con `ia_en_la_gpu`; el swapchain del propio SDK siempre pide 1,
  [`FrameInterpolationSwapchainDX12.cpp`](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/blob/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/framegeneration/fsr3/dx12/FrameInterpolationSwapchainDX12.cpp)).
  AMF FRC también da una. Así que la IA queda en ×2 (`MotorIa::maximo`) y la fila de Ajustes se
  quitó; `medir_generacion --multi 4` sirve para comprobar una versión nueva de AMD.
- **HUD quieto** («Fluidez AMD: HUD quieto», encendido; `cerrojo.rs` + `cerrojo.hlsl`): por cada
  píxel se lleva cuánto lleva quieto entre reales (diferencia 3×3 ≤ 3/255); donde lleva rato
  quieto y tiene contraste (letras, marcadores, minimapa) la intermedia toma el píxel real en vez
  del deformado. El fondo que se mueve no se toca. Prueba en WARP (sin GPU):
  `el_hud_quieto_queda_como_el_real`. Idea de «HUD lock» de PushFPS.
- **Juego fijo a 30** («Fluidez AMD: ritmo del juego»): con una capturadora a 60 y un juego
  bloqueado a 30 toma uno de cada dos, siempre al mismo compás, aunque la escena se quede quieta o
  el ruido haga parecer distinta la repetida. Idea del modo «60→30» de PushFPS.
- **Medir la calidad** (`medir_generacion`): `--multi N` mide cada posición (1/4, 2/4, 3/4) contra
  su referencia y `--clip RUTA` usa un video de verdad (entra uno de cada N cuadros y los
  escondidos son la referencia), además del sintético. Compara con repetir el anterior y con la
  mezcla.

Medido en su GPU el 01/12 (RX 9060 XT, sin ventana): las primeras pruebas fallaron y mostraron
tres errores, ya arreglados:

1. Con ×4 pedido, la 2.ª y la 3.ª intermedia salían negras (lo de FSR FG de arriba) → ×2.
2. Cuando el juego pasaba de 30 a 60 fps, la recta vieja no se olvidaba (un fotograma «reparado»
   y uno «salto», alternados: intervalos de 29,5/2,5 ms y un retraso pegado en 34 ms que dejaba
   atrás la cola: 27 imágenes saltadas en 79). Ahora cada fotograma lleva su número de paso
   contado contra la recta, y el intervalo medio de los últimos cuatro, lejos de la recta, es otro
   ritmo (prueba `de_treinta_a_sesenta_y_vuelta`).
3. Un fotograma que llega a la GPU más de un intervalo tarde (tras crear el motor, ~0,4 s, o un
   tirón del visor) dejaba el retraso alto mucho rato. Ahora se muestra ya y no cuenta
   (`atrasado_no_deja_retraso`); el multiplicador no se decide hasta tener la recta.

Después: FRC a 30 fps por una capturadora a 60 → 18 intermedias de 18, 0 saltadas, retraso
24 ms; IA (60 fps, corte, 30 fps con FreeSync) → 89 intermedias, una por tramo, 0 saltadas, ninguna
negra; 30 → 60 → corte → 30 con FRC → 0 imágenes mal (barra fuera de su sitio o negra), 2
saltadas; 60 fps en 60 Hz → solo los reales.

### Medidas (FSR FG 4 contra AMF FRC)

**Método.** `cargo run --release -p chiaki-escalado --example medir_generacion -- --dll
<carpeta>\amd_fidelityfx_loader_dx12.dll`. Sin ventana, RX 9060 XT, 1920×1080 BGRA (como el
visor), video sintético con un HUD quieto: 150 cuadros, un corte cada 50, 4 de calentamiento
tras cada corte, 64 px de borde fuera de la cuenta. Para cada cuadro real se genera la intermedia
con el anterior y se compara (PSNR) con el **cuadro real del medio** (t − 0,5), que el generador
no ve; 99 dB = idéntico. FRC con el mismo video y su mismo uso que en el visor (texturas BGRA,
`intermedio()`). Tiempos de GPU con marcas de tiempo (flujo en D3D11 + FSR FG en D3D12; FRC en
D3D11); «hasta la intermedia» es lo que espera el visor desde que manda el cuadro. Se midió
mientras la PC tenía un juego abierto en la misma GPU: los milisegundos cambian entre corridas
(en otra, FSR FG dio 4,5–5,2 ms), los PSNR no.

| Escena | Repetir el anterior | Mezcla 50/50 | AMF FRC (F6) | FSR FG 4 + flujo propio |
|---|---|---|---|---|
| Quieto | 99 | 99 | 92,99 (peor 87,25) | **99** (peor 99) |
| Paneo lento (4; −1,5 px) | 27,12 | 31,41 | 42,75 (peor 35,17) | **46,00** (peor 36,29) |
| Paneo (12; −4 px) | 20,19 | 23,99 | **86,15** (peor 57,67) | 57,14 (peor 38,90) |
| Paneo rápido (32; −10 px) | 15,70 | 17,47 | 16,42 (peor 13,67) | **64,75** (peor 53,57) |
| Objeto (−14; 7 px) sobre paneo (6; −2 px) | 23,21 | 26,63 | 28,08 (peor 25,65) | 28,09 (peor 24,45) |
| HUD del juego quieto, en el paneo rápido | 99 | — | **97,20** | 56,18 |

PSNR de la imagen (sin el HUD) en dB; «peor» es el peor cuadro.

| | AMF FRC (F6) | FSR FG 4 + flujo propio |
|---|---|---|
| GPU por intermedia (mediana / p95) | 1,7–2,4 / 3,0–3,2 ms | 3,0 / 3,1–4,1 ms (flujo 1,2 + FSR FG 1,8) |
| Hasta tener la intermedia (mediana) | 2,9–3,8 ms | 4,1–4,2 ms |
| Retraso que suma en el visor a 60 fps | medio intervalo (8,3 ms) + ~3,5 ms ≈ 12 ms | medio intervalo (8,3 ms) + ~4,2 ms ≈ 12,5 ms |
| Crear | ~35 ms (la primera vez del driver, ~6,5 s) | 0,38–0,44 s (la primera vez, ~5 s) |
| Memoria de video | Δ proceso 120 MB | 102 MB de FSR FG + 11 MB de flujo + 32 MB compartidas; Δ proceso 190 MB |
| Descarga | — | ~30 MB una vez |

En el visor (`cargo test -p chiaki-captura ia_en_la_gpu -- --ignored`, sin ventana): 38
intermedias de 40 cuadros a 60 fps (ninguna en el primero ni tras el corte), la barra de la
intermedia a 11,5–12,6 px de 24 (el medio es 12), nada negro, el real a su hora; `llega` en la
CPU, mediana 0,42–0,48 ms.

**¿Cuál es mejor?** Para pasar de 60 a 120 fps en esta PC, **FSR FG 4**: en movimientos rápidos
FRC se rinde (16 dB, casi como mezclar los dos cuadros: se ven dobles) y FSR FG queda limpio
(65 dB); en paneos lentos y quieto también gana, y con un objeto sobre un fondo que se mueve
empatan. FRC gana con paneos medianos de píxeles enteros (su búsqueda por bloques acierta justo)
y deja más firme un HUD quieto del juego cuando todo lo demás se mueve rápido (FSR FG lo ensucia
algo: 56 dB). FSR FG cuesta ~0,6–1,3 ms más de GPU, ~0,4–1,2 ms más hasta tener la intermedia,
70 MB más de memoria y una descarga. FRC sigue siendo el de F6: no baja nada y funciona en más Radeon. Todo esto es con
video sintético: falta verlo con un juego de verdad.

### RIFE (ONNX Runtime con DirectML): medido, no hecho

Se probó como alternativa a FSR FG (Veyra lo ofrece). Modelo RIFE de FluidFrames.RIFE (MIT,
`RIFE_fp32.onnx`, commit 5976e84, 22,8 MB, SHA-256 `5ee29acd…deed0c`), ONNX Runtime 1.24.4 con
DirectML (la última versión con DirectML en NuGet), RX 9060 XT, sin ventana, tensores ya en la GPU:

| Tamaño | GPU por intermedia (mediana) |
|---|---|
| 640×384 | 10,2 ms |
| 960×544 | 20–34 ms |
| 1280×736 | 49 ms |
| 1920×1088 | 84 ms |

Para 60 → 120 fps hacen falta menos de ~8 ms (y nunca más de 16,7 ms): a 1080p es ~10 veces más
lento que FSR FG 4 + flujo propio (3,0 ms). En fp16 no se pudo convertir sin rehacer el grafo
(Cast y Resize) y, aun a la mitad, seguiría en ~40 ms. Además haría falta bajar ~40 MB de ONNX
Runtime y DirectML, y el modelo de FluidFrames solo da t = 0,5 (2X; 3X necesita uno con tiempo
de entrada). Queda anotado para un visor «sin prisa» (grabaciones), no para el tiempo real.

## Intel XeSS

Otro motor de F7 (`chiaki_escalado::xess`, Ajustes → «Ampliación (F7)»): recibe lo mismo que FSR
(el RGB, los vectores del flujo óptico propio en píxeles de entrada y la profundidad en cero) y
escribe la misma salida, así que el resto del camino no cambia. Funciona en cualquier GPU con
Shader Model 6.4: en Intel Arc usa sus núcleos XMX; en AMD y NVIDIA, DP4a.

- **Licencia**: `libxess.dll` es un binario cerrado de Intel con la «Intel Simplified Software
  License» (permite usarlo y repartirlo sin modificar, con su aviso). Axolot no lo reparte: se baja
  del GitHub oficial de Intel, de la etiqueta `v3.0.2` (commit `8fe81bd`, la misma DLL que en
  `main`), con tamaño y SHA-256 fijos (`sdk::XESS`), junto a su `LICENSE.txt`
  (`LICENSE-xess.txt`). La DLL está firmada por Intel Corporation (Authenticode válido, versión
  de archivo 2.0.2.68).
- **Cuándo se baja**: la primera vez que se enciende con XeSS (F7 en «Automático» sin una RX 9000,
  o con «Intel XeSS» elegido), en otro hilo; mientras, el video sigue sin ampliar y el menú
  muestra el avance. Unos 78 MB, a la carpeta de datos de Axolot (`intel-xess`, o
  `AXOLOT_XESS_DIR`).
- **Calidad de XeSS**: se elige la que acepta el tamaño de la capturadora para la salida pedida
  (`xessGetOptimalInputResolution`), con la óptima más cercana (1080p → 1440p: «ultra quality
  plus»). Banderas: color LDR y profundidad invertida (cero = lejos). Sin jitter.
- **Falta medir**: calidad (PSNR contra el bilineal y FSR 4) y tiempos en la RX 9060 XT con
  `AXOLOT_XESS_DIR=… cargo run --release -p chiaki-escalado --example medir_escalado -- --calidad`,
  que también compara los dos signos de los vectores (`xess::SIGNO_VECTORES`). Como FSR 3.1, sin
  jitter podría no superar al bilineal.

## DLSS

No se implementa: la licencia del SDK (NVIDIA RTX SDKs License, cláusula 4.e) no permite
combinarlo con una licencia abierta como la AGPL de Axolot. Con una NVIDIA, el visor ya usa RTX
Video del driver (F7 superresolución, F8 HDR), que no reparte nada.

## Riesgos

- AMD puede cambiar o quitar la DLL de `System32` o sus versiones: se consultan al arrancar; si
  no está, la opción dice «Solo AMD».
- Un error en las estructuras de la API (FFI) puede tumbar el visor dentro de la DLL: las pruebas
  corren contra la DLL real del driver, y solo actúa si se enciende.
- Costo con FSR 4: 1,7–4,2 ms de GPU por cuadro y 240–420 MB de memoria de video (tabla). A
  60 fps hay 16,7 ms por cuadro.
- Las texturas de acceso simultáneo no se comprimen (más ancho de banda).
- Sin máscara reactiva: HUD transparente o partículas pueden dejar estela; un corte no detectado
  deja un instante de estela, y uno de más, un instante algo más blando.
- FSR FG: las DLL las baja quien usa el visor; si AMD borra o mueve ese commit de GitHub, la
  descarga falla y la fila lo dice (no se carga nada que no tenga el SHA-256 esperado). Corren
  dentro del proceso del visor, como la DLL del driver.
- FSR FG sin profundidad ni vectores del juego: el HUD quieto del juego puede ensuciarse cuando
  todo lo demás se mueve rápido (56 dB en la medida), y los textos que aparecen de golpe dependen
  del corte de escena. El menú y los avisos de Axolot no pasan por ahí.
- Crear FSR FG en el hilo del visor tarda ~0,4 s una vez (al encenderla o si cambia la resolución
  de la capturadora): un tirón de la imagen en ese momento.

## Decisiones (01/12/2026)

Josue pidió tomar las mejores decisiones con lo medido. Quedaron así (cada una se revierte con un
cambio chico):

1. **FSR 3.1 para AMD sin RX 9000: sigue apagado.** Sin el jitter de cámara de un juego quedó por
   debajo del bilineal en las medidas: encenderlo empeoraría la imagen en esas tarjetas. (Si un
   día conviene: `Preferencia::Fsr4` → `Preferencia::Auto` en `chiaki-captura/src/escalado.rs`.)
2. **XeSS: sí, como otro motor de F7** (cambiado el mismo día a pedido de Josue; ver «Intel
   XeSS» abajo). Ajustes → Extras → Visor de capturadora → «Ampliación (F7)»: Automático (FSR 4
   en una RX 9000, si no XeSS), AMD FSR 4 o Intel XeSS. La DLL no se reparte: se baja la primera
   vez que se enciende.
3. **Las DLL de FSR FG se instalan solas con una RX 9000** (cambiado a pedido de Josue): al abrir
   el visor, un hilo mira si el driver da FSR 4 y, si faltan, las baja del GitHub de AMD (commit y
   SHA-256 fijos). Con otra GPU no se baja nada. Siguen sin ir en el instalador (30 MB para todos
   y un binario cerrado de AMD dentro de un paquete AGPL).
4. **F6 enciende la IA en una RX 9000** (cambiado a pedido de Josue) cuando las DLL ya están; si
   no (sin conexión, otra GPU), F6 sigue con AMF FRC. Enter en el botón de la fluidez sigue
   rotando Apagada → FRC → IA (`siguiente_modo`, `chiaki-captura/src/app.rs`).
5. **Los cuadros generados ya se muestran**: el visor los presenta con su D3D11, al ritmo de la
   fluidez. Lo que no se hizo es el presentador D3D12 de AMD (su swapchain, que presenta las
   intermedias en un hilo propio): el despacho a mano mantiene el menú y los avisos fuera de la
   interpolación y funciona igual en ventana y en pantalla completa. Solo se haría si en pantalla
   el ritmo se ve mal.
6. **El botón**: Enter rota Apagada → FRC → IA, sin botón propio (con una AMD el menú ya llena la
   altura de 1080p).
7. **RIFE: no**, por ahora (medido arriba: 84 ms por intermedia a 1080p contra 3,0 ms de FSR FG 4).

8. **Ritmo propio con FreeSync, HUD quieto y 60→30** (pedido de Josue el 01/12 tras mirarlo en
   su pantalla; ver «Ritmo, FreeSync, ×N y HUD»). El HUD quieto viene encendido y el ritmo, en
   Automático. ×3/×4 esperan a que FSR FG genere más de una por cuadro.

Lo único que queda para Josue es mirarlo en pantalla: F7 (FSR 4 y XeSS) contra apagado, y F6 (ahora
con IA) contra AMD FRC con un juego, sobre todo el HUD y los paneos rápidos.
