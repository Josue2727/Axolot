# Extensiones de Axolot: borrador de diseño

> **Estado: aprobado el 29 de noviembre de 2026 (ver §11). Fases 1 y 2 implementadas** (paquetes
> sin código, Ajustes › Extensiones; extensiones con código en wasmtime, el SDK y un ejemplo). Este
> documento compara opciones y recomienda una. Fecha: noviembre de 2026.

## 1. Objetivo

Que la comunidad pueda personalizar Axolot por completo sin recompilarlo, «tipo calagopus»:

- **Temas** (ya hechos como datos: `docs/TEMAS.md`).
- **Extensiones con lógica**: reaccionar a lo que pasa en la app, añadir comandos, ajustes y
  datos en el HUD, y conectarse con otros servicios.

Todo esto sin poner en riesgo lo que hace a Axolot sensible: tokens de PSN y Xbox, claves de
registro de las consolas, el PIN y la clave de OBS. Además, nada de esto puede añadir latencia
al stream.

## 2. Qué se estudió

### Calagopus (el modelo que se pidió)

Calagopus es un panel de servidores de juegos, una reescritura de Pterodactyl. El backend está en
Rust (Axum) y el frontend en React (Mantine); licencia MIT.
Fuentes: <https://calagopus.pages.dev/docs/about/what-is-calagopus>,
<https://github.com/calagopus/panel>.

- **Lenguaje.** Una extensión tiene dos partes:
  - Backend en Rust: un crate que implementa el trait `Extension`, con `initialize`,
    `initialize_router`, `initialize_permissions`, `check_for_updates` y `process_call`.
  - Frontend en TypeScript/React: una clase `Extension` con `initialize` e
    `initializeMantineTheme`.
  - Opcionalmente, migraciones SQL.
- **Empaquetado.** Un archivo `.c7s.zip` con `Metadata.toml`, que lleva `package_name`, `name` y
  `panel_version`.
- **Instalación.** Se sube desde el panel o se copia a `./build/extensions` y se reinicia. Solo
  funciona con la imagen Docker «heavy», que incluye el toolchain de Rust, Node y pnpm, porque
  **instalar recompila el panel entero**.
- **Permisos.** No hay sandbox: la extensión es código nativo dentro del binario, con todos los
  privilegios. Sus «permisos» son de usuarios del panel; la propia documentación dice que la
  comprobación de la interfaz «is a UX layer, not a security layer».
- **Cómo inyecta la interfaz.**
  - Slots en páginas existentes: `extensionRegistry.pages….appendComponent` y
    `prependComponent`, ordenados con clases `order-<n>`.
  - Rutas nuevas con `enterRoutes` (`addServerRoute`, `addAdminRoute`…).
  - Interceptores de rutas y una tarjeta con página de configuración.
- **Temas.** No tiene un formato aparte: un tema es una extensión de frontend que devuelve un
  `MantineThemeOverride` y CSS.
- **Catálogo.** No hay catálogo oficial ni firmas. Las extensiones de pago se venden fuera, por
  ejemplo en BuiltByBit.

**Conclusión.** De Calagopus vale copiar la *experiencia*:
- un paquete único por extensión;
- una tarjeta con página de configuración;
- slots en pantallas existentes;
- avisos de actualización.

Su *mecanismo* no sirve para una app de escritorio. Exige toolchain y recompilar, y la extensión
tiene confianza total.

### Zed (Rust y gpui, como Axolot)

- **Formato.** Las extensiones son componentes Wasm (`wasm32-wasip2`) contra un mundo WIT
  versionado (`zed:extension`, carpetas `since_vX`), con `extension.toml` como manifiesto.
- **Runtime.** Corren en wasmtime con *epoch interruption*.
- **Capacidades.** El usuario las concede en su configuración: `process:exec`, `download_file` o
  `npm:install`, con comodines.
- **Temas.** Son JSON con esquema, sin código.
- **Catálogo.** Es un repo con un submódulo por extensión, con revisión humana. No hay firmas
  documentadas.
- **Licencia.** La API (`zed_extension_api`) es Apache-2.0, aunque Zed es GPL-3.0.

Fuentes: <https://zed.dev/docs/extensions/developing-extensions>,
<https://zed.dev/docs/extensions/capabilities>,
<https://zed.dev/docs/extensions/publishing/publishing-guide>.

### Decky Loader (el ejemplo gamer)

- **Arquitectura.** El backend es Python y el frontend React inyectado en el cliente de Steam
  por el puerto de depuración de CEF.
- **Privilegios.** El servicio corre como root. Los plugins sin el flag `root` bajan al usuario
  normal, pero sin más aislamiento.
- **Tienda.** Es un repo con PR por plugin y pruebas en SteamOS. El propio README avisa de no
  instalar plugins de fuentes no fiables. Licencia GPL-2.0.

Fuente: <https://github.com/SteamDeckHomebrew/decky-loader>.

**Lección:** una tienda con revisión no basta si el plugin puede hacer cualquier cosa.

### Serein (precedente propio)

Extensiones Wasm con ABI v1 propio, con licencia MIT; Serein es MIT OR Apache-2.0.

- **Manifiesto.** Lleva `id`, `version`, `kind` (tema o plugin), `capabilities` y `actions`.
- **Paquete `.serein-extension`.** Es un JSON con el manifiesto y los bytes del Wasm, con la
  licencia en una sección personalizada (custom section).
- **Catálogo.** `catalog.json` lleva el SHA-256, el tamaño y una URL fijada a un commit; el
  cliente verifica el hash antes de instalar.
- **Runtime.** wasmi, con fuel de 10 M y 16 MiB de memoria.
- **Lecciones medidas.**
  - wasmi cobra al entrar todo el código en línea recta, incluidas las ramas que no se
    ejecutan: hay que separar con `#[inline(never)]`/`#[cold]`.
  - `serde_json` y `format!` son muy caros, y hubo que escribir un lector JSON propio.
  - `opt-level = "s"` es lo mejor.

### Para la fase 3: menús y paneles de plugins Wasm

Se miró, el 30 de noviembre de 2026 y en sus fuentes, cómo otros dejan que un plugin agregue
comandos y muestre valores, y cómo cambian su API sin romper los plugins viejos.

- **Zed** (el host es `GPL-3.0-or-later`, en `crates/extension_host/Cargo.toml`; la API,
  `zed_extension_api`, es `Apache-2.0`).
  - *Versiones.* Guarda cada versión del WIT en su carpeta (`crates/extension_api/wit/since_v0.0.1`
    … `since_v0.8.0`) y el host tiene un módulo de `bindgen!` por versión
    (`extension_host/src/wasm_host/wit/since_v0_*.rs`). Al cargar, mira la versión de la API que
    declara la extensión y usa el módulo que toca; `wasm_api_version_range` dice cuáles da. Una
    extensión vieja sigue con sus tipos y nunca ve lo nuevo.
  - *Comandos.* Las extensiones llegaron a declarar comandos de barra (`/comando`) en
    `extension.toml` y a implementar `run_slash_command`; la documentación actual dice que se
    quitaron («Extension-provided slash commands have been removed from Zed») en favor de MCP.
    Lección: declarar los comandos en el manifiesto y llamarlos por id deja quitarlos o moverlos
    sin tocar el código de la extensión.
  - *Plazos.* *Epoch interruption* con un tick de 100 ms y `epoch_deadline_async_yield_and_update`
    (cede en vez de cortar, porque corre con async).
  - Fuentes: <https://github.com/zed-industries/zed/tree/main/crates/extension_api/wit>,
    `crates/extension_host/src/wasm_host/wit.rs` y `wasm_host.rs` del mismo repo, y
    <https://github.com/zed-industries/zed/blob/main/docs/src/extensions/slash-commands.md>.
- **Zellij** (licencia `MIT`; corre los plugins con `wasmi` 1.1 y `wasmi_wasi`).
  - *Permisos.* El plugin los pide en tiempo de ejecución con `request_permission`, y hay 17
    (`ReadApplicationState`, `ChangeApplicationState`, `RunCommands`, `WebAccess`,
    `WriteToClipboard`, `InterceptInput`…); algunos comandos necesitan dos a la vez.
  - *Dibujo.* El plugin dibuja su panel él mismo: `update(event) -> bool` dice si hay que volver
    a dibujar y `render(rows, cols)` escribe en la salida estándar. Mucha libertad (y muchas
    llamadas): no sirve para un HUD encima de un juego, donde Axolot tiene que decidir cuánto se
    dibuja y cuándo.
  - Fuentes: <https://zellij.dev/documentation/plugin-api-permissions.html>,
    <https://zellij.dev/documentation/plugin-lifecycle.html> y el `Cargo.toml` de
    `zellij-server` (<https://github.com/zellij-org/zellij>).
- **VS Code** (el repositorio `microsoft/vscode`, Code - OSS, es `MIT`; no corre Wasm en este
  punto, pero su modelo de contribuciones es el más conocido).
  - *Comandos y menús* van en el manifiesto (`contributes.commands`: `command`, `title`,
    `category`, `icon`; `contributes.menus` con cláusulas `when`, y `enablement` para ponerlos en
    gris). El host los dibuja sin cargar la extensión.
  - *La barra de estado* no se declara: se crea desde el código (`window.createStatusBarItem`), así
    que la extensión decide el texto completo.
  - Fuente: <https://code.visualstudio.com/api/references/contribution-points>.

**Lo que se tomó.** De Zed, un WIT por versión y un módulo de bindings por versión en el host
(la 0.1 queda congelada en `wit/v0.1/`, con una prueba que falla si cambia). De VS Code, los
comandos declarados en el manifiesto con nombre e ícono, que la app dibuja, y un «activo» que los
pone en gris. Para el HUD, al revés que Zellij y la barra de VS Code: la extensión no dibuja ni
elige el aspecto, solo pone valores en widgets declarados (texto, número o barra), y la app decide
dónde van, cómo se ven y cada cuánto se leen. Los permisos se piden en el manifiesto y se aceptan
al instalar (no en tiempo de ejecución, como en Zellij), igual que en las fases 1 y 2.

## 3. Opciones de runtime

Datos de crates.io, docs.rs y los repos oficiales a 27 de noviembre de 2026.

| Opción | Versión y licencia | Aislamiento | Límites | Pros | Contras |
|---|---|---|---|---|---|
| **A. wasmtime + component model (WIT)** | 51.0.0 (una versión al mes; LTS cada 12, con 2 años de soporte: 36 y 48); Apache-2.0 WITH LLVM-exception | Real: la extensión solo ve lo que importa el mundo WIT | *Epoch interruption* (barato) o fuel; `ResourceLimiter`/`StoreLimits` para memoria | Interfaz tipada y versionada con bindings automáticos (wit-bindgen); varios lenguajes (Rust, JS, Python, Go); código compilado (rápido, sin trucos de fuel); es lo que usa Zed; Windows x64 en tier 1 | Binario de varios MB más y más tiempo de compilación (Cranelift); hay que seguir las versiones LTS |
| **B. wasmi + fuel (como Serein)** | 2.0.3; MIT/Apache-2.0 | Real (intérprete) | Fuel determinista y `StoreLimits` | Pequeño, sin JIT y ya conocido; el fuel es reproducible | Sin component model (issue #897: «not planned nor unplanned»), así que hay que mantener un ABI propio; autores obligados a optimizar para el fuel (lecciones de Serein); lento con lógica pesada; fallos de memoria recientes en 2.0.x |
| **C. Extism** | 1.41.0 host, 1.4.1 PDK; BSD-3-Clause | Real (usa wasmtime 49 por debajo) | `timeout_ms`, fuel, `memory.max_pages`, `allowed_hosts` | Muy fácil; PDK para muchos lenguajes; HTTP ya resuelto | ABI propio en lugar de WIT; arrastra wasmtime igual; `allowed_hosts: null` permite **todos** los hosts (trampa fácil); una dependencia más entre la app y wasmtime |
| **D. Lua con mlua (Luau)** | 0.12.3; MIT | Parcial: `Lua::sandbox` e interrupciones solo con Luau | `set_memory_limit`, `set_interrupt` | Lenguaje conocido en el mundo gamer (Roblox, WoW); sin compilar, se edita y se recarga | Compila C (vendored); el README avisa de que no da «absolute safety»; sin tipos en la interfaz; más superficie que Wasm |
| **E. Librerías dinámicas** (libloading 0.9.1 ISC, abi_stable 0.11.3 inactivo desde 2023) | — | Ninguno | Ninguno | Velocidad nativa | El ABI de Rust no es estable; el plugin puede leer los tokens; un fallo tumba la app. **Descartada** |
| **F. Proceso aparte (IPC)** | — | Por proceso, más el aislamiento del sistema | Límites del sistema operativo | Lo más claro en licencias (la FSF considera programas separados los que se comunican por fork/exec); un fallo no tumba la app | Más pesado; hay que distribuir el runtime o exigir ejecutables; difícil de hacer multiplataforma sin un sandbox de verdad |

## 4. Recomendación

**Dos niveles y un solo formato de paquete:**

1. **Contenido declarativo, sin código**: temas (los `.toml` de hoy), fondos, traducciones,
   páginas de ajustes y widgets de HUD descritos en TOML. Cubre la mayoría de las
   personalizaciones sin ningún riesgo de ejecución.
2. **Lógica en Wasm con wasmtime y el component model**: un mundo WIT `axolot:extension` con la
   versión en el paquete. Se fija a una versión LTS de wasmtime (hoy la 48) y se actualiza solo
   dentro de la LTS. Sin WASI de archivos ni de red: todo lo que la extensión puede tocar lo da
   Axolot como funciones del mundo WIT, y solo si el usuario concedió esa capacidad.

Por qué wasmtime y no wasmi, aunque wasmi ya se conoce de Serein:

- Con WIT, la interfaz es la frontera de seguridad. Un secreto que no está en el mundo WIT no se
  puede pedir, y una prueba puede comprobarlo leyendo el `.wit`.
- Los autores escriben Rust normal, sin `#[inline(never)]` ni lectores JSON hechos a mano, y
  pueden usar otros lenguajes.
- El presupuesto de CPU se mide en tiempo (epochs), no en instrucciones, que es lo que importa
  para no estorbar al stream.

Si el tamaño del binario o el tiempo de compilación resultan inaceptables al medirlos en la fase
2, el plan B es wasmi con un ABI propio pequeño, reutilizando lo aprendido en Serein. El mundo WIT
seguiría siendo la especificación, con bindings escritos a mano.

## 5. Qué podría hacer una extensión

Cada capacidad la pide el manifiesto, se ve antes de instalar y el usuario la concede o no.

| Capacidad | Qué permite | Datos que recibe |
|---|---|---|
| `eventos.sesion` | Reaccionar a sesión iniciada y terminada | Tipo de consola (PS5/PS4/Xbox/capturadora), su nombre visible, el juego si se conoce y la duración |
| `eventos.consola` | Cambios de estado (lista, reposo, apagada) | Nombre visible y estado |
| `eventos.grabacion` | Clip guardado, grabación iniciada y parada, momento marcado | Nombre del archivo, duración y juego; **no** el contenido |
| `menu.stream` | Añadir comandos al menú del stream | — (la extensión recibe la llamada cuando se elige) |
| `ajustes` | Una página de ajustes declarativa: interruptor, lista, texto, número, botón | Sus propios valores |
| `hud` | Widgets declarativos en el HUD: texto, valor, icono, barra, en una zona fija | — (la extensión publica valores; Axolot los dibuja) |
| `notificar` | Avisos (toasts) de Axolot | — |
| `red` con `hosts = [...]` | HTTPS a los hosts declarados, por ejemplo un webhook de Discord o de un servidor propio | Solo las respuestas de esos hosts |
| `discord.presencia` | Cambiar el texto de la presencia de Discord que ya pone Axolot | — |
| `almacen` | Guardar datos propios (clave y valor, hasta 1 MiB) | Solo lo suyo |
| `portapapeles` | Escribir en el portapapeles | — |
| `abrir_url` | Abrir una URL en el navegador, con confirmación del usuario | — |
| `temas` | Incluir temas (sin código) | — |

**Lo que nunca podrá hacer**, porque no existe en el mundo WIT y la extensión no tiene WASI de
archivos, red ni procesos:

- Leer tokens de PSN o de Xbox, claves de registro (`rp_key`, `regist_key`), el PIN, la clave de
  OBS WebSocket ni el ID de aplicación de Discord.
- Leer `settings.ini`, perfiles, registros ni ningún archivo fuera de su `almacen`.
- Recibir vídeo, audio ni micrófono.
- Mandar entrada a la consola (mando o teclado). Así se evitan macros y trampas; en todo caso
  sería una decisión aparte.
- Ejecutar procesos, cargar librerías o abrir puertos.
- Cambiar ajustes de Axolot que no sean los suyos.

El host nunca serializa la estructura `Settings` hacia una extensión. Una prueba recorrerá el
`.wit` y fallará si aparece algún tipo o función con datos de cuenta.

### Esbozo del mundo WIT

```wit
package axolot:extension@0.1.0;

interface tipos {
    enum consola { ps5, ps4, xbox, capturadora }
    record sesion { consola: consola, nombre: string, juego: option<string> }
    variant evento {
        sesion-iniciada(sesion),
        sesion-terminada(tuple<sesion, u32>),        // segundos
        consola-cambio(tuple<string, string>),       // nombre, estado
        clip-guardado(tuple<string, u32>),           // archivo, segundos
        grabacion(bool),
    }
}

interface host {
    use tipos.{evento};
    notificar: func(titulo: string, texto: string);
    guardar: func(clave: string, valor: list<u8>) -> result<_, string>;
    leer: func(clave: string) -> option<list<u8>>;
    http-post: func(url: string, cuerpo: list<u8>, tipo: string) -> result<u16, string>;
    hud-valor: func(widget: string, valor: string);
}

world extension {
    import host;
    export al-evento: func(e: tipos.evento);
    export al-comando: func(id: string);
    export al-cambiar-ajuste: func(clave: string, valor: string);
}
```

### Manifiesto (`extension.toml`)

```toml
formato = 1
id = "aviso-webhook"
nombre = "Aviso por webhook"
version = "0.1.0"
autor = "Nombre del autor"
licencia = "MIT"
fuente = "https://example.com/repositorio"
app = ">=1.1"
mundo = "axolot:extension@0.1.0"
capacidades = ["eventos.sesion", "eventos.grabacion", "ajustes"]

[red]
hosts = ["discord.com"]

[[ajustes]]
clave = "url"
tipo = "texto"
nombre = "URL del webhook"

[[menu]]
id = "probar"
nombre = "Probar el webhook"
```

Los textos del manifiesto pueden ir en los siete idiomas con tablas `[nombre.en]`… o con un
`locales/` dentro del paquete.

## 6. Límites de CPU y memoria

- **Fuera del camino caliente.** Las extensiones corren en un hilo propio, con prioridad baja.
  El hilo de la interfaz y los de vídeo y audio solo dejan eventos en una cola acotada (64; si se
  llena, se descartan los más viejos y se cuenta). Nunca esperan a una extensión.
- **CPU.** Se usa *epoch interruption*, con un tick cada 10 ms. Cada llamada tiene su plazo:
  100 ms para un evento y 1 s para un comando o un ajuste.
- **Si se pasa del plazo.** La llamada se corta (trap). Tras 3 cortes en 10 minutos, la extensión
  se desactiva y Axolot avisa.
- **Memoria.** `StoreLimits` limita cada extensión a 32 MiB de memoria lineal, una instancia,
  10 000 elementos de tabla y un paquete de hasta 8 MiB.
- **Red.** HTTPS a los hosts del manifiesto, con un máximo de 10 peticiones por minuto y
  respuestas de hasta 256 KiB. Se hace con el `ureq` que ya usa Axolot, desde el host y nunca
  desde el Wasm.
- **Almacén.** Hasta 1 MiB por extensión, en `data/extensiones/<id>/almacen`.
- **Arranque.** El Wasm se compila una vez y se guarda en caché (`.cwasm`) junto a la versión de
  wasmtime, para que abrir Axolot no tarde más.

## 7. Instalación y actualización

- **Paquete.** Un `.axolot-ext` (un ZIP) con `extension.toml`, y opcionalmente `extension.wasm`,
  `temas/*.toml`, `locales/`, `icono.png` y `LICENSE`. Un paquete solo con temas no lleva código.
- **Dónde se instala.** En `data/extensiones/<id>/<versión>/`. La versión anterior se guarda para
  volver atrás.
- **Ajustes → Extensiones.** Una lista con activar y desactivar, desinstalar, «Instalar desde
  archivo», el catálogo y la página de ajustes de cada una, como la tarjeta de Calagopus.
- **Consentimiento.** Antes de instalar se muestran las capacidades y los hosts. Si una
  actualización pide capacidades nuevas, se vuelve a preguntar.
- **Actualizaciones.** Se buscan en el catálogo una vez al día como mucho, nunca durante un
  stream. Se instalan con un clic, no en silencio.
- **Modo seguro.** `axolot --sin-extensiones` arranca sin ninguna. Si la app se cierra mal dos
  veces seguidas con extensiones activas, el siguiente arranque ofrece desactivarlas.

## 8. Catálogo y confianza

- **Repo.** Un repo propio, por ejemplo `Axolot-extensiones`, con el mismo esquema que el
  catálogo de Serein.
  - La fuente de cada extensión va en el repo o en un submódulo fijado.
  - El CI la compila de forma reproducible, valida el manifiesto y la corre en el sandbox.
  - `catalog.json` lleva el SHA-256, el tamaño y una URL fijada a un commit.
- **Firma.**
  - El `catalog.json` se firma con minisign (Ed25519).
  - Axolot lleva la clave pública dentro y verifica con `minisign-verify` (0.3.0, MIT, sin
    dependencias), como hace el actualizador de Tauri.
  - Verificada la firma del catálogo, el hash de cada paquete basta.
  - La clave privada vive fuera del CI público, en un secreto o en manos de Josue.
- **Instalar desde archivo** se permite con un aviso claro de «sin verificar». El sandbox es el
  mismo, así que el riesgo se limita a las capacidades que el usuario concede.
- **Revisión.** Los PR al catálogo los revisa una persona: se comprueban las capacidades pedidas,
  los hosts y la licencia, y que la fuente coincida con el paquete. `catalog.py` y `pack.py` de
  Serein (MIT, código de Josue) sirven de punto de partida.

## 9. Licencias

Axolot es AGPL-3.0-only y es un fork de chiaki-rust, también AGPL; parte del código tiene otros
titulares de derechos.

- **Postura de la FSF.**
  - Si el programa principal y el plugin «make function calls to each other and share data
    structures», forman un único programa combinado, y el plugin debe tener una licencia
    compatible con la GPL.
  - Si se comunican como programas separados (fork/exec), no hace falta.
  - Fuente: <https://www.gnu.org/licenses/gpl-faq.html#GPLPlugins>. La página respondió con un
    límite de peticiones (429) en esta sesión: se cita su texto conocido.
- **Un componente Wasm es un caso gris.** Corre en el mismo proceso, pero no comparte memoria:
  los valores se copian a través de la ABI canónica de WIT.
- **Lo habitual en proyectos copyleft:**
  - Zed es GPL-3.0 y su `zed_extension_api` es Apache-2.0.
  - Grafana es AGPL-3.0 y sus SDK de plugins son Apache-2.0.

**Recomendación:**

1. **SDK y WIT con licencia `MIT OR Apache-2.0`**: el crate `axolot-extension-api`, los `.wit`,
   las plantillas y los ejemplos. Así cualquiera puede usar el SDK, y Apache-2.0 es compatible
   con GPLv3 y AGPLv3.
2. **El catálogo oficial solo acepta licencias compatibles con la GPL** (MIT, Apache-2.0,
   BSD, MPL-2.0, GPL, AGPL…), con la fuente publicada. Así el catálogo queda a salvo sea cual sea
   la interpretación del caso gris.
3. **No prometer que se permiten extensiones privativas.** Una excepción explícita del §7 («se
   permite cargar extensiones que solo usen la API de extensiones, sean cuales sean sus
   licencias») solo pueden concederla los titulares de los derechos. Como chiaki-rust y Chiaki
   tienen otros titulares, habría que consultarlo con un abogado antes. Esto no es asesoría
   legal.
4. Los temas son datos, no código. Basta con pedir que lleven una licencia para su arte (CC0,
   CC BY…), como en Serein.

## 10. Plan por fases

Las estimaciones son de trabajo efectivo de un agente, más la revisión de Josue.

| Fase | Qué | Estimación |
|---|---|---|
| 0 | Temas como datos, `accent_text`, 15 temas, temas de la comunidad (esta rama) | Hecha |
| 1 | Paquete `.axolot-ext` sin código (temas, fondos, traducciones), Ajustes → Extensiones (lista, activar, desinstalar, instalar desde archivo) y diálogo de capacidades | Hecha |
| 2 | Runtime wasmtime LTS, mundo WIT v0.1 (eventos de sesión, consola y grabación; notificar; almacén; ajustes declarativos), hilo propio, límites, modo seguro y caché `.cwasm`. SDK `extension-sdk` (MIT/Apache), una extensión de ejemplo y su documentación. Medir el tamaño del binario y el tiempo de compilación, y decidir el plan B si hace falta | Hecha (sin plan B: ver las medidas abajo) |
| 3 | Comandos en el menú del stream y widgets declarativos del HUD, sobre el diseño nuevo de esas pantallas | Hecha (mundo 0.2; ver abajo) |
| 4 | Capacidad `red` (hosts declarados) y `discord.presencia`, con un ejemplo de webhook de Discord para clips y sesiones | 3–5 días |
| 5 | Catálogo firmado (minisign), CI del catálogo (reproducible), actualizaciones y revisión | 5–8 días |

**Total**: entre 5 y 7 semanas. Cada fase se entrega por separado y se puede parar entre fases.

**Riesgos:**
- El tamaño y el tiempo de compilación de wasmtime (medidos en la fase 2: ver abajo).
- Seguir las versiones LTS.
- Errores en las funciones del host, que necesitan fuzzing de los límites.
- Que los puntos de interfaz dependan del rediseño pendiente.
- El port a Linux: wasmtime soporta Linux x64 y ARM64.

## 11. Decisiones de Josue

Josue aprobó las recomendaciones con un «sí» el **29 de noviembre de 2026**:

1. **Runtime**: wasmtime con el component model. Es la fase 2: la fase 1 no lleva nada de Wasm.
2. **Fuentes de instalación**: el catálogo firmado y también instalar desde un archivo, con un
   aviso. La fase 1 solo instala desde un archivo (con el aviso); el catálogo es la fase 5.
3. **Licencias**: el SDK de extensiones va con `MIT OR Apache-2.0`. El catálogo solo acepta
   licencias compatibles con la GPL.
4. **Red**: solo a los hosts declarados, desde la fase 4.
5. **Entrada a la consola** (macros): nunca.
6. **Catálogo**: dónde vive y quién guarda la clave de firma se decide en la fase 5. Nada por ahora.
7. **Visor de capturadora**: en la fase 1, solo la ventana principal. El visor sigue como hoy con
   los temas.
8. **Calendario**: ahora. El rediseño ya está integrado.

### Lo que cambió al implementar la fase 1

- **`app` en vez de `axolot`** en el manifiesto (`app = ">=1.1"`): la marca puede cambiar, así que
  ninguna clave del formato lleva el nombre. La extensión del archivo (`.axolot-ext`), el nombre
  de la carpeta y el del formato están en una sola constante (`crates/chiaki-extensiones/src/marca.rs`).
- **Una carpeta por extensión**, `data/extensiones/<id>/`, sin subcarpeta por versión: en la fase
  1 no hay actualizaciones (una extensión con el mismo `id` se rechaza). Las versiones guardadas
  para volver atrás llegan con las actualizaciones (fase 5).
- **Lector ZIP propio y mínimo** (solo «stored» y «deflate», sin cifrado, ZIP64 ni varios discos),
  con `flate2` y `crc32fast`, que ya están en el proyecto. El crate `zip` publicó más de 30 avisos
  de seguridad entre octubre y noviembre de 2026 por partes que aquí no hacen falta.
- **Los fondos sueltos** van en el manifiesto (`[[fondos]]`) y los temas en `temas/*.toml`, con el
  formato de siempre. Las traducciones (`locales/<idioma>.toml`) solo cubren los textos de la
  propia extensión: nunca cambian los de Axolot.
- **Modo seguro**: `axolot --sin-extensiones` (o `--no-extensions`). El aviso tras dos cierres
  malos se deja para la fase 2, cuando una extensión pueda ejecutar código.

### Lo que cambió al implementar la fase 2

- **Dos crates.** La revisión del código (`chiaki-extensiones/src/codigo.rs`, con `wasmparser`,
  sin ejecutar nada) va en el crate de siempre, y el motor (wasmtime, el hilo, el almacén, la
  caché) en `crates/chiaki-extensiones-codigo`. Así, lo que instala y lista extensiones no
  compila wasmtime.
- **El SDK se llama `extension-sdk`**, no `axolot-extension-api`: ningún nombre de crate lleva la
  marca. Va en `crates/extension-sdk`, con `MIT OR Apache-2.0`, su propio `[workspace]` y nada de
  código AGPL (solo `wit-bindgen`). El WIT vive ahí (`wit/extension.wit`) y la app lo lee del
  mismo archivo. La marca está en una sola constante (`marca::PAQUETE_WIT`); el WIT y los módulos
  que genera (`axolot::extension`) la repiten porque los genera el WIT.
- **El mundo final** no tiene una interfaz `host` con todo: son cuatro (`avisos`, `almacen`,
  `ajustes` y `registro`), más los `tipos`. La app solo enlaza las de las capacidades aceptadas
  (y `registro` siempre), así que un componente que importa otra cosa no se instala y, si lo
  cambiaran a mano, no llega a instanciarse. Sin `http-post`, `hud-valor` ni `al-comando`: son de
  las fases 3 y 4. Los eventos usan registros en vez de tuplas, y la consola puede ser
  `capturadora` u `otra`. Una prueba lee el `.wit` y falla con cualquier palabra que no esté en
  su lista (y con cualquiera de secretos, ajustes de la app, red, archivos, procesos o entrada).
- **Plazos.** Un tick cada 10 ms, que solo corre mientras hay una llamada (en reposo no gasta
  CPU). 100 ms por evento y 1 s para `iniciar` y cada cambio de ajuste. Si se pasa, la llamada
  se corta y la instancia se rehace; con 3 cortes en 10 minutos se desactiva. Cualquier otro
  fallo (un trap, un pánico, quedarse sin memoria o sin pila) la desactiva enseguida, con un
  aviso; las demás siguen. Memoria: 32 MiB, 10 000 elementos de tabla y 512 KiB de pila.
- **Carpetas.** El almacén va en `<extensiones>/.datos/<id>/almacen.bin` (formato propio con
  CRC, leído con cuidado) y la caché en `<extensiones>/.cache/`. Sin carpetas por versión:
  actualizar reemplaza la carpeta de la extensión y deja `.datos`, sus ajustes y si estaba
  activa. Volver a una versión anterior sigue pendiente (fase 5).
- **La caché `.cwasm`** solo carga lo que la app compiló en este equipo: un HMAC-SHA256 con una
  clave al azar del equipo (`.cache/clave`) sobre la huella de wasmtime y la CPU, la versión de
  la app, el id y el SHA-256 del `.wasm`. Si el sistema no da azar, no se usa. Un paquete con
  `.cwasm` (o con otro `.wasm`) no se instala, y el `.wasm` se valida con `wasmparser` (sin hilos,
  GC, excepciones, `memory64` ni lo asíncrono) antes de compilarlo.
- **Actualizar desde un archivo**: el mismo `id` con una versión mayor. El diálogo marca las
  capacidades nuevas y avisa si cambió el autor. Una versión igual o anterior no se instala.
- **Eventos que todavía no llegan**: los del visor de capturadora (es otro proceso). Las
  sesiones de PSN remoto llegan sin el nombre de la consola.
- **Modo seguro** (`--sin-extensiones`) tampoco carga código. El aviso tras dos cierres malos
  sigue pendiente: un fallo del código ya desactiva solo esa extensión sin cerrar la app.

#### Lo que suma wasmtime

Medido el 29 de noviembre de 2026 en el PC de desarrollo (Core Ultra 7 265K), con builds
`--release` limpias de `chiaki-app` con `-j 4`: la base es `24df341` y la otra, esta fase
(wasmtime 48.0.10 con `cranelift` y `component-model`, sin `wasi`, `gc`, `threads` ni `async`).

| Qué | Antes | Con la fase 2 | Diferencia |
|---|---|---|---|
| `axolot.exe` | 33,4 MiB | 46,2 MiB | +12,9 MiB |
| `axolot.exe` comprimido (deflate 9, como el instalador) | 15,0 MiB | 19,1 MiB | +4,2 MiB (~4,4 MB) |
| Build release limpia | 5 min 15 s | 6 min 18 s | +20 % |

En marcha (`cargo run --release -p chiaki-extensiones-codigo --example reposo`):

- **Sin extensiones con código** no se crea el motor ni su hilo: no gasta nada más que el
  binario.
- **Con el ejemplo cargado**: compilarlo tarda 32 ms la primera vez y 6 ms desde la caché. Suma
  unos 8 MiB de memoria (conjunto de trabajo; en otra corrida, justo después de compilar, 16 MiB)
  y reserva 4 GiB de espacio de direcciones por instancia (no es memoria: son las guardas de
  wasmtime para la memoria de 32 bits).
- **En reposo**, 10 s sin eventos: 0 µs de CPU medidos (el reloj de los plazos solo corre
  durante una llamada).
- **Por evento**: unos 0,5 ms de CPU con el ejemplo, que escribe su almacén en cada clip.

Queda por debajo de los límites que se fijaron para seguir sin plan B (10 MB más en el
instalador, el doble de tiempo de build o CPU en reposo medible). El plan B era wasmi (un
intérprete) con un ABI propio y pequeño en vez del modelo de componentes.

### Lo que cambió al implementar la fase 3

- **Mundo 0.2, sin romper la 0.1.** `wit/extension.wit` es ahora `axolot:extension@0.2.0`: los
  mismos tipos e interfaces de la 0.1, más `menu`, `hud` y la exportación `al-comando`. La 0.1
  quedó copiada tal cual en `wit/v0.1/extension.wit` (una prueba compara su huella y falla si
  alguien la cambia). El motor genera los bindings de las dos (`bindings::v01` y `bindings::v02`),
  enlaza cada extensión con los de la versión de su `mundo` y la revisión del código exige que el
  componente importe solo de esa versión (mezclar `@0.1.0` y `@0.2.0` no se instala). El ejemplo
  de la fase 2 compilado para la 0.1 está en
  `crates/chiaki-extensiones-codigo/pruebas/contador-0.1` y una prueba lo corre.
- **`[[comandos]]` y `[[widgets]]`** en vez del `[[menu]]` del esbozo. Las capacidades son
  `menu.stream` y `hud`, necesitan `mundo` 0.2 o más nuevo (con la 0.1 el manifiesto no vale:
  `NecesitaMundo`), y sin su capacidad los bloques no valen. El diálogo de instalar dice qué
  agrega al menú y al HUD, con los nombres.
- **Lo que dibuja la app.** Los comandos van en un grupo por extensión, después de «Clips y
  directo» y antes de la sesión, con el título «Extensión · Nombre»: no se pueden hacer pasar por
  los de Axolot ni ponerse entre el reposo y desconectar. Los widgets van en su propia fila,
  debajo de las estadísticas, con borde de acento. Los íconos salen de una lista fija de 20 de
  Axolot (una extensión no trae imágenes para esto). Los nombres, del manifiesto o de sus
  `locales/` (`[comandos]`, `[widgets]`).
- **Límites.** 8 comandos y 4 widgets por extensión; 16 filas y 8 widgets entre todas. Valor de un
  comando: 24 caracteres; texto de un widget: 32; nombre de un widget: 24; unidad: 8; hasta 3
  decimales; una barra entre ±1e9. Un número que no es finito se ignora y el de una barra se
  acota. Los textos pierden los caracteres de control y los de dirección (U+202A–202E,
  U+2066–2069, U+200E/F, U+FEFF), también en los avisos y en los nombres del manifiesto.
- **Frecuencia.** Lo que cambia la extensión se publica una sola vez al terminar cada llamada
  (20 000 `poner-numero` en un evento son un solo cambio para la interfaz) y el HUD lo vuelve a
  leer solo si cambió algo y como mucho cada 250 ms. Sin extensiones con código, el menú no lee
  nada y el HUD mira un contador atómico por cuadro.
- **Si falla.** Un comando corre con el plazo de 1 s, como `iniciar`; pedirlo nunca espera y un
  clic de más mientras espera no se encola dos veces. Si la llamada se corta, lo que cambió en
  ella no se publica y queda lo de antes. Si la extensión se detiene, sus widgets desaparecen y
  sus comandos quedan en gris con el motivo; el stream sigue. Un comando en gris, de otra
  extensión o que no declaró no le llega.
- **Modo seguro**: sin código cargado, no hay comandos ni widgets (hay una prueba).
- **Lo que no se hizo** (decisiones que quedan para Josue):
  - Un evento de reloj (`al-intervalo`) para que una extensión cambie el HUD sin que pase nada (un
    cronómetro, por ejemplo). Hoy solo cambia al recibir un evento o un comando. Agregarlo es
    otra versión del mundo (0.3).
  - El visor de la capturadora no muestra comandos ni widgets (es otro proceso y no recibe
    eventos todavía).
  - El aviso tras dos cierres malos sigue pendiente, como en la fase 2.
  - Probado con las pruebas del motor (componentes reales y WAT), de la lógica y de gpui
    (`debug_bounds`); no se probó en una sesión real con la consola.

#### Lo que suma la fase 3

Medido el 30 de noviembre de 2026 en el mismo PC, con `cargo build --release -p chiaki-app`: la
base es `9b9f30b` (`josue/integracion`) y la otra, esta rama.

| Qué | Antes | Con la fase 3 | Diferencia |
|---|---|---|---|
| `axolot.exe` | 46,41 MiB | 46,58 MiB | +174 KiB |
| `axolot.exe` comprimido (deflate 9) | 19,22 MiB | 19,28 MiB | +62 KiB |

Con `--example reposo` (tres corridas de cada una; la base corre el ejemplo de la 0.1 y la rama
el de la 0.2, que además pone el HUD y el menú en cada clip):

- **En reposo**, 10 s sin eventos: 0 µs de CPU en las dos.
- **Memoria con el ejemplo corriendo**: unos 7 MiB más que sin motor en las dos (+7,0 a +7,8;
  16 MiB en la primera corrida, justo después de compilar, como en la fase 2).
- **Por evento**: entre 0,26 y 1,6 ms de CPU en la base y entre 0,26 y 1,0 ms en la rama: lo
  mismo dentro del ruido (Windows cuenta el tiempo de CPU de a 15,6 ms y son 60 eventos).


La guía para autores está en [EXTENSIONES-GUIA.md](EXTENSIONES-GUIA.md) (en inglés,
[EXTENSIONS-GUIDE.md](EXTENSIONS-GUIDE.md)).
