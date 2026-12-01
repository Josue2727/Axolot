# Superresolución en el visor de capturadora (FSR, XeSS, DLSS)

Qué se hizo, por qué y qué queda por decidir. Solo afecta al **visor de capturadora**
(`axolot --capturadora`); Remote Play no pasa por aquí.

## Resumen

| Técnica | Estado | Por qué |
|---|---|---|
| **AMD FSR 4** (superresolución con IA) | Hecho, **apagado de entrada** (F7 con una GPU que no es NVIDIA, o el menú rápido) | La DLL la instala el driver AMD: no se reparte nada (+0 MB en el instalador). |
| AMD FSR 3.1 | En el crate (`Preferencia::Fsr3`), **no se usa en el visor** | Sin el jitter de cámara de un juego, queda por debajo del bilineal actual (medido, abajo). |
| Intel XeSS | No hecho | Licencia (ISSL) y 78 MB de DLL; en esta PC FSR 4 es mejor. Opciones abajo. |
| NVIDIA DLSS | No se puede | Su licencia prohíbe someterlo a una licencia abierta (AGPL). Para NVIDIA ya está RTX Video (F7/F8). |
| Generación de cuadros (FSR FG) | No hecho | Necesita presentar con la swapchain de FSR en D3D12; el visor ya tiene la fluidez AMD (F6, AMF FRC). Plan abajo. |
| **AMD AFMF** (generación de cuadros del driver) | Hecho, **sin tocar de entrada** (fila «AFMF del driver» del menú rápido, con una AMD) | Ajuste de toda la tarjeta por ADLX (`amdadlx64.dll` del driver): el visor lo enciende solo mientras está abierto y al cerrarse lo deja como estaba (ver `crates/chiaki-captura/src/afmf.rs`). Sin probar en pantalla. |

Decisiones tomadas sin consultar (Josue pidió no esperar): todo apagado de entrada, nada de
Remote Play tocado, nada redistribuido, y FSR 3.1 fuera del visor por las medidas. Todas se
revierten con un cambio chico (ver «Qué decide Josue»).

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
| DLL firmadas del SDK (`amd_fidelityfx_*_dx12.dll`) | El mismo repo | v2.4.0 | Binaria de AMD: se pueden repartir en binario, sin ingeniería inversa | **No**: no hacen falta (el driver ya da FSR 4) y mezclarlas con AGPL en el instalador es dudoso. |
| Intel XeSS SDK | github.com/intel/xess | tag `v3.0.2` (objeto `5ec517a49a1ba8c4ad640361e4eb5227bf0742a5`); `xess.h` SHA-256 98dc435f…6e3319 | Intel Simplified Software License (cabeceras y DLL) | No (no implementado). |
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

## Generación de cuadros (FSR FG): plan, no hecho

FSR Frame Generation presenta con su propia swapchain de D3D12 (la que intercala los cuadros
generados). El visor presenta con D3D11, así que haría falta un presentador en D3D12 solo para la
capturadora. Suma al menos un cuadro de retraso (16,7 ms a 60 fps: el intermedio necesita el
cuadro real siguiente), lo mismo que la fluidez AMD (F6, AMF FRC) que el visor ya tiene. Si se
quiere: presentador D3D12 opcional para la capturadora, los mismos vectores de este flujo, y el
aviso del retraso al encenderlo.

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

## Qué decide Josue

1. Probarlo en pantalla: visor de capturadora en una ventana o pantalla más grande que 1080p,
   F7 (o el menú rápido → «AMD FSR 4 (ampliar)»), y comparar con F7 apagado.
2. FSR 3.1 para AMD sin RX 9000: hoy apagado (peor que el bilineal en las medidas). Se enciende
   cambiando `Preferencia::Fsr4` por `Preferencia::Auto` en `chiaki-captura/src/escalado.rs`.
3. XeSS: (a) nada (recomendado: en esta PC FSR 4 es mejor); (b) descarga opcional desde el GitHub
   de Intel con verificación de hash, que acepte él su licencia (sin repartirla en el instalador);
   (c) solo para la iGPU Intel (poco útil: el visor corre en la dedicada).
4. Generación de cuadros: dejar la fluidez AMD (F6) o hacer el presentador D3D12 para FSR FG.
