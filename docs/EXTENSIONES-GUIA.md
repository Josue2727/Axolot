# Extensiones de Axolot: guía para hacerlas

> Read in English: [EXTENSIONS-GUIDE.md](EXTENSIONS-GUIDE.md).

Una extensión es un paquete (un archivo ZIP) que le agrega cosas a Axolot. Puede traer:

- **Temas de color**, en el mismo formato que los de la carpeta de temas ([TEMAS.md](TEMAS.md)),
  con su imagen de fondo si quieres.
- **Fondos de Inicio** sueltos, que salen en **Fondo de Inicio** junto a los que trae Axolot.
- **Traducciones de sus propios textos** (su nombre, su descripción y los nombres de sus temas,
  fondos y opciones). No pueden cambiar ningún texto de la app.
- **Código** (desde la fase 2): un componente de WebAssembly que se entera de lo que pasa
  (sesiones, consolas, grabación) y puede mostrar avisos, guardar sus datos y tener opciones. Desde
  la fase 3 también puede agregar comandos al menú del stream y mostrar valores en el HUD. Ver
  [Extensiones con código](#extensiones-con-código).

Ninguna extensión puede leer tus cuentas, tus claves, tus códigos ni los ajustes de la app, ni
leer tus archivos, usar la red o controlar la consola. Las que solo traen temas, fondos y textos no
ejecutan nada: Axolot copia sus archivos a su propia carpeta y lee de ahí. Las que traen código lo
corren aisladas, con límites de tiempo y memoria, y solo con lo que aceptaste al instalarlas. El
diseño completo, con lo que viene después (catálogo firmado, red), está en
[EXTENSIONES.md](EXTENSIONES.md).

## Instalar, apagar y quitar

En **Ajustes → Extensiones**:

- **Instalar desde un archivo…** abre el selector de archivos. Axolot lee el paquete entero y lo
  comprueba antes de escribir nada; si está bien, muestra qué trae y qué podrá hacer, con el
  aviso **Sin verificar** (todavía no hay catálogo: instala solo lo que venga de alguien en quien
  confíes). Con **Instalar**, sus temas y fondos aparecen al momento en **Apariencia**.
- Cada extensión tiene un interruptor para **apagarla** sin quitarla y un botón **Desinstalar**.
  Si usabas uno de sus temas o fondos, vuelve el de entrada (y si la vuelves a encender, el
  tuyo). Desinstalarla también borra los datos que guardó.
- Si la extensión tiene **opciones**, salen debajo, en su tarjeta.
- **Actualizar**: instala el archivo de una versión más nueva de la misma extensión (el mismo
  `id`). El diálogo dice de qué versión a cuál, marca con **Nuevo** lo que pide y antes no pedía y
  avisa si cambió el autor. Se conservan sus datos, sus opciones y si estaba encendida o apagada.
  Una versión igual o más vieja que la instalada no se instala.
- **Abrir carpeta** abre la carpeta de las extensiones (`extensiones` en los datos de Axolot,
  junto a `temas`).

El estado de cada una:

| Estado | Qué quiere decir |
|---|---|
| **Activada** | Cargada: sus temas y fondos están en Apariencia. |
| **Desactivada** | Instalada pero apagada. |
| **Incompatible** | Pide algo que esta versión de Axolot no tiene (otra versión de la app, un formato más nuevo, código para otra versión del mundo). Dice el motivo. |
| **Dañada** | Le falta algo o cambió desde que se instaló. Dice qué archivo. Desinstálala y vuelve a instalarla. |

Las que traen código tienen además un segundo estado: **Iniciando…**, **Funcionando**, **No se
inició** (su código no vale para esta versión o cambió) o **Detenida** (falló o tardó demasiado y se
apagó sola; dice por qué y se puede volver a encender).

No copies extensiones a mano a la carpeta: Axolot guarda al instalar el tamaño y el CRC de cada
archivo, y una carpeta que no se instaló desde la app (o que cambió después) queda como
**Dañada** y no se carga.

### Modo seguro

Si una extensión no deja abrir Axolot, ábrelo sin extensiones:

```text
axolot --sin-extensiones
```

(`--no-extensions` también sirve.) Así no se carga ninguna, ni su código, pero se ven en Ajustes →
Extensiones para quitar la que da problemas.

## Hacer una

Hay un ejemplo completo en [`docs/extensiones/ejemplo`](extensiones/ejemplo): un tema con su
fondo, un fondo suelto y los textos en inglés y español. Lo más fácil es copiarlo y cambiarlo.

```text
mi-extension/
├── extension.toml        ← el manifiesto (obligatorio)
├── icono.png             ← ícono de la lista (opcional)
├── LICENSE               ← la licencia (recomendado)
├── temas/
│   ├── lago.toml         ← un tema de color
│   └── lago.png          ← su imagen de fondo
├── fondos/
│   └── noche.png         ← un fondo suelto (declarado en extension.toml)
└── locales/
    ├── en.toml           ← sus textos en inglés
    └── es-419.toml       ← y en español
```

### `extension.toml`

```toml
formato = 1
id = "ejemplo-lago"
nombre = "Lago al amanecer"
version = "1.0.0"
autor = "Tu nombre"
licencia = "CC0-1.0"
descripcion = "Un tema de color con su fondo y un fondo de noche para Inicio."
fuente = "https://example.com/mi-extension"
app = ">=1.1"
capacidades = ["temas", "fondos"]

[[fondos]]
id = "noche"
nombre = "Lago de noche"
archivo = "fondos/noche.png"
opacidad = 0.7
```

| Clave | ¿Hace falta? | Qué es |
|---|---|---|
| `formato` | Sí | Versión del formato del paquete. Hoy es `1`; uno más nuevo pide una versión más nueva de Axolot. |
| `id` | Sí | Identificador único: minúsculas, números, `_` y `-`, de 2 a 40, empezando por letra o número (y no `con`, `nul`, `com1`… que Windows no deja usar como carpeta). Es el nombre de su carpeta: dos extensiones no pueden tener el mismo. |
| `nombre` | Sí | Lo que se ve en la lista. Hasta 60 caracteres. |
| `version` | Sí | Versión [semver](https://semver.org/lang/es/) (`1.0.0`, `2.1.3-beta.1`…). |
| `autor` | Sí | Quién la hizo. Hasta 60 caracteres. Los temas sin `autor` usan este. |
| `licencia` | Sí | La licencia, mejor como [identificador SPDX](https://spdx.org/licenses/) (`CC0-1.0`, `CC-BY-4.0`, `MIT`…). Hasta 60 caracteres. |
| `descripcion` | No | Una o dos frases. Hasta 300 caracteres. |
| `fuente` | No | Dónde están sus archivos fuente o su página, con `https://`. |
| `app` | No | Qué versiones de Axolot sirven, como requisito semver (`">=1.1"`, `">=1.1, <2"`). Con una versión que no lo cumple queda **Incompatible**. |
| `capacidades` | Sí | Lo que pide: `"temas"`, `"fondos"` y, con código, las de [Extensiones con código](#capacidades). Una capacidad que esta versión no conoce la deja **Incompatible**. |
| `mundo` | Con código | Para qué versión del mundo WIT es su código: `"axolot:extension@0.2.0"` (o `@0.1.0`, la de la fase 2, que sigue funcionando). |
| `[[fondos]]` | No | Los fondos sueltos, uno por bloque (hasta 20). |
| `[[ajustes]]` | No | Sus opciones, una por bloque (hasta 20). Ver [Opciones](#opciones). |
| `[[comandos]]` | No | Sus comandos del menú del stream, uno por bloque (hasta 8). Ver [Comandos del menú del stream](#comandos-del-menú-del-stream). |
| `[[widgets]]` | No | Sus widgets del HUD, uno por bloque (hasta 4). Ver [Widgets del HUD](#widgets-del-hud). |

Cada `[[fondos]]`:

| Clave | ¿Hace falta? | Qué es |
|---|---|---|
| `id` | Sí | Identificador dentro de la extensión (las reglas del `id` de un tema, hasta 32). |
| `nombre` | Sí | Lo que se ve en **Fondo de Inicio**. Hasta 40 caracteres. |
| `archivo` | Sí | La imagen: `fondos/<nombre>.png`, `.jpg` o `.jpeg`. |
| `opacidad` | No | Qué tanto se ve sobre el color de fondo del tema, de `0.2` a `1` (`0.6` si falta). |

Lo que se trae tiene que estar pedido: temas en `temas/` sin `"temas"` en `capacidades`, o
`[[fondos]]` sin `"fondos"`, y el paquete no se instala.

### Temas

Cada `temas/*.toml` es un tema con el formato de siempre ([TEMAS.md](TEMAS.md)); su imagen de
fondo (`fondo = "lago.png"`) va también en `temas/`. Dentro de Axolot su id queda
`<extensión>:<tema>` (`ejemplo-lago:lago`), así que no choca con los de la carpeta de temas ni con
los de otras extensiones. Hasta 20 temas por extensión.

### Fondos

Las imágenes de `temas/` y `fondos/` cumplen los mismos límites que la imagen de un tema: PNG o
JPEG, hasta 8 MB y 3840 × 2160 píxeles. Axolot mira que el contenido sea de verdad una imagen, no
solo el nombre.

### Textos en otros idiomas

`locales/<idioma>.toml`, con el código del idioma (`en`, `es-419`, `pt-BR`, `ja`…):

```toml
nombre = "Sunrise lake"
descripcion = "A color theme with its background, and a night background for Home."

[temas]
lago = "Sunrise lake"

[fondos]
noche = "Lake at night"
```

Todo es opcional. Axolot busca el idioma de la app, después otro de la misma lengua (`es-MX` →
`es-419`), después el inglés y, si no hay, usa lo del manifiesto. Las claves que no son estas se
ignoran: una extensión nunca cambia los textos de la app.

Las opciones de una extensión con código van en `[ajustes]`: el nombre con su clave, la
descripción con `"<clave>.descripcion"` y el nombre de cada opción de una lista con
`"<clave>.<id>"` (entre comillas, por el punto):

```toml
[ajustes]
avisar = "Notify every few clips"
"resumen.descripcion" = "How long it lasted and how many clips you saved."
"idioma.es" = "Spanish"
```

Los nombres de sus comandos van en `[comandos]` (con su `id`) y los de sus widgets en `[widgets]`
(con su `id`; la unidad de un número o una barra, con `"<id>.unidad"`):

```toml
[comandos]
reiniciar = "Count from zero"

[widgets]
clips = "Clips"
"meta.unidad" = "clips"
```

## Extensiones con código

Una extensión puede traer un **componente de WebAssembly** (`extension.wasm`) hecho para el mundo
WIT de Axolot, [`crates/extension-sdk/wit/extension.wit`](../crates/extension-sdk/wit/extension.wit)
(versión 0.2). El código se entera de lo que pasa y puede responder con lo que pidió en
`capacidades`, nada más. Hay un ejemplo completo en
[`docs/extensiones/ejemplo-codigo`](extensiones/ejemplo-codigo): cuenta los clips de cada sesión,
los muestra en el HUD, avisa cada tantos, al terminar dice cuánto jugaste y agrega al menú del
stream **Contar desde cero**.

Las extensiones hechas para la versión 0.1 (la de la fase 2,
[`wit/v0.1/extension.wit`](../crates/extension-sdk/wit/v0.1/extension.wit), que no cambia más)
siguen funcionando igual: Axolot les da la versión que dice su `mundo`. Solo la 0.2 tiene el menú y
el HUD.

### Capacidades

| Capacidad | Qué puede hacer | Qué le llega |
|---|---|---|
| `eventos.sesion` | Saber cuándo empieza y termina un stream. | El tipo de consola (`ps5`, `ps4`, `xbox`), su apodo, el juego (si se sabe) y, al terminar, cuántos segundos duró. |
| `eventos.consola` | Saber cuándo una consola de la red se enciende, entra en reposo o deja de responder. | El tipo, el nombre que anuncia y el estado. |
| `eventos.grabacion` | Saber cuándo empieza o termina una grabación y cuándo se guarda un clip. | El nombre del archivo del clip (sin la carpeta), cuánto dura y el juego. |
| `notificar` | Mostrar avisos en Axolot. | Hasta 5 por minuto; el título se corta en 80 caracteres y el texto en 300. |
| `almacen` | Guardar sus propios datos entre sesiones. | Hasta 1 MiB, 256 claves y 64 KiB por valor. Se conservan al actualizarla y se borran al desinstalarla. |
| `ajustes` | Tener opciones que el usuario cambia en su tarjeta. | Solo puede leer los valores; se entera cuando cambian. |
| `menu.stream` | Agregar sus comandos (`[[comandos]]`) al menú rápido del stream. Mundo 0.2. | Cuál eligió el usuario. Puede cambiar el texto de la derecha de cada fila y ponerla en gris. |
| `hud` | Mostrar sus widgets (`[[widgets]]`) en el HUD del stream. Mundo 0.2. | Nada: solo pone sus valores, y Axolot los dibuja. |

Siempre puede escribir en el registro de Axolot (con su `id` delante; hasta 30 líneas por minuto
de 500 caracteres). Nunca le llega la dirección de la consola, su MAC, ninguna clave ni código, ni
los ajustes de la app.

Lo que el WIT no tiene no existe para la extensión: no hay WASI (ni archivos, ni red, ni reloj, ni
procesos, ni variables de entorno) y no hay forma de mandar botones a la consola. Axolot comprueba
el componente al instalarlo y rechaza el paquete si importa algo que no está en el mundo, si usa
una interfaz sin pedir su capacidad o si es para otra versión del mundo.

### Opciones

Cada `[[ajustes]]` declara una opción que sale en la tarjeta de la extensión:

```toml
[[ajustes]]
clave = "cada"
tipo = "numero"
nombre = "Cada cuántos clips"
descripcion = "Se avisa cuando la sesión llega a un múltiplo de este número."
min = 1
max = 50
defecto = 5
```

| Clave | ¿Hace falta? | Qué es |
|---|---|---|
| `clave` | Sí | Cómo la lee el código: `a-z`, `0-9`, `.`, `_` y `-`, hasta 64. |
| `tipo` | Sí | `interruptor`, `numero`, `lista` o `texto`. |
| `nombre` | Sí | Lo que se ve. Hasta 40 caracteres. |
| `descripcion` | No | Una línea debajo. Hasta 300 caracteres. |
| `defecto` | No | El valor de entrada: `true`/`false`, un número, el `id` de una opción o un texto. |
| `min`, `max`, `paso` | No | Para `numero` (de entrada 0, 100 y 1). |
| `opciones` | Con `lista` | `[{ id = "es", nombre = "Español" }, …]`, hasta 20. |
| `max` | No | Para `texto`: cuántos caracteres (de 1 a 200; 200 si falta). |

El código lee el valor como texto (`"true"`, `"5"`, `"es"`…). Necesita la capacidad `ajustes`.

### Comandos del menú del stream

Cada `[[comandos]]` agrega una fila al menú rápido del stream (H, el botón ⚙ o Select + RB en el
control). Las de cada extensión van juntas, después de **Clips y directo**, bajo el título
**Extensión · <su nombre>**, así que nunca se confunden con las de Axolot. Al elegir una, el código
recibe `al-comando` con su `id`; el menú queda abierto para ver el valor nuevo.

```toml
[[comandos]]
id = "reiniciar"
nombre = "Contar desde cero"
icono = "recargar"
```

| Clave | ¿Hace falta? | Qué es |
|---|---|---|
| `id` | Sí | Lo que recibe el código (las reglas del `id` de un tema, hasta 32). |
| `nombre` | Sí | El texto de la fila. Hasta 40 caracteres. |
| `icono` | No | Uno de los íconos de Axolot (ver abajo); `comando` si falta. |

Desde el código (`extension_sdk::menu`):

- `poner_valor(comando, valor)`: el texto gris a la derecha de la fila (hasta 24 caracteres; vacío
  para quitarlo).
- `activar(comando, activo)`: en gris (`false`) la fila se puede elegir pero no usar. Al cargar,
  todas se pueden usar.

Si la extensión no está funcionando (iniciando, detenida), sus filas salen en gris con el motivo.
Un `id` que no declaró se ignora.

### Widgets del HUD

Cada `[[widgets]]` es un valor en el HUD del stream, en su propia fila debajo de las
estadísticas, con el borde del color de acento. El widget no se ve hasta que el código le pone un
valor.

```toml
[[widgets]]
id = "meta"
tipo = "barra"
nombre = "Meta"
icono = "estrella"
min = 0
max = 10
unidad = "clips"
```

| Clave | ¿Hace falta? | Qué es |
|---|---|---|
| `id` | Sí | Cómo lo nombra el código (las reglas del `id` de un tema, hasta 32). |
| `tipo` | Sí | `texto`, `numero` o `barra` (un número con una barra que se llena de `min` a `max`). |
| `nombre` | Sí | Lo que se ve a la izquierda. Hasta 24 caracteres. |
| `icono` | No | Uno de los íconos de Axolot. Sin ícono si falta. |
| `decimales` | No | Para `numero` y `barra`: de 0 a 3 (0 si falta). |
| `unidad` | No | Para `numero` y `barra`: lo que va después del número (`clips`, `%`…), hasta 8 caracteres. |
| `min`, `max` | No | Para `barra` (0 y 100 si faltan; `min` menor que `max`, hasta mil millones). |

Desde el código (`extension_sdk::hud`):

- `poner_texto(widget, texto)`: el valor de un `texto` (hasta 32 caracteres).
- `poner_numero(widget, valor)`: el de un `numero` o una `barra` (en una barra, se queda entre `min`
  y `max`; `NaN` e infinito se ignoran).
- `ocultar(widget)`: lo esconde hasta el próximo valor.

Un `id` que no declaró o un valor del otro tipo se ignoran. El HUD vuelve a leer los valores como
mucho 4 veces por segundo: si cambian más rápido, se ve el último.

Los íconos son siempre de Axolot (una extensión no trae imágenes para esto): `comando`, `estrella`,
`reloj`, `idea`, `pulso`, `grafica`, `marcador`, `clip`, `pelicula`, `grabar`, `mando`, `recargar`,
`destellos`, `sol`, `luna`, `mas`, `listo`, `info`, `editar` y `usuarios`. Los textos que llegan
del código se cortan y pierden los caracteres de control y los que cambian la dirección del texto.

### Límites

| Qué | Límite | Si se pasa |
|---|---|---|
| Cada evento | 100 ms | Se corta. Con 3 cortes en 10 minutos se apaga. |
| `iniciar`, cada cambio de una opción y cada comando | 1 s | Igual. |
| Comandos por extensión | 8 | El paquete no se instala. |
| Widgets por extensión | 4 | El paquete no se instala. |
| Filas de extensiones en el menú del stream, entre todas | 16 | Las que sobran no salen (en el orden de la lista de extensiones). |
| Widgets en el HUD, entre todas | 8 | Igual. |
| Texto de la derecha de un comando | 24 caracteres | Se corta. |
| Texto de un widget | 32 caracteres | Se corta. |
| Lectura del HUD | 4 veces por segundo | Se ve el último valor. |
| Memoria | 32 MiB | Falla: se apaga. |
| Pila | 512 KiB | Falla: se apaga. |
| `extension.wasm` | 8 MB | El paquete no se instala. |
| Eventos en espera | 64 | Se descartan los más viejos (el registro los cuenta). |

Si el código falla (un `panic`, un `unreachable`, se queda sin memoria o sin pila), Axolot lo
apaga enseguida, guarda lo que tenía en su almacén y muestra un aviso; las demás extensiones
siguen. Queda apagada también la próxima vez, hasta que la vuelvas a encender. Ninguna espera de
una extensión frena el stream: corren en su propio hilo, con prioridad baja. Elegir uno de sus
comandos no espera a que termine, y si se detiene en pleno stream, sus widgets desaparecen y sus
comandos quedan en gris; el stream sigue.

Tampoco se permiten hilos, memoria compartida, `memory64`, GC, excepciones ni las funciones
asíncronas del modelo de componentes.

### Hacerla en Rust

El SDK es [`crates/extension-sdk`](../crates/extension-sdk) (licencia `MIT OR Apache-2.0`, como
el WIT y el ejemplo: tu extensión puede tener la licencia que quieras). Una extensión es un tipo
que implementa `Extension` (todas sus funciones son opcionales):

```rust
use extension_sdk::{avisos, Evento, Extension};

struct Hola;

impl Extension for Hola {
    fn al_evento(e: Evento) {
        if let Evento::ClipGuardado(clip) = e {
            avisos::notificar("Clip guardado", &clip.archivo);
        }
    }
}

extension_sdk::exportar!(Hola);
```

Con un comando y un widget (declarados en `extension.toml`, con `menu.stream` y `hud`):

```rust
use extension_sdk::{hud, menu, Evento, Extension};

struct Marcas;

impl Extension for Marcas {
    fn iniciar() {
        menu::activar("borrar", false);
    }

    fn al_evento(e: Evento) {
        if let Evento::ClipGuardado(_) = e {
            hud::poner_numero("clips", 1.0);
            menu::activar("borrar", true);
        }
    }

    fn al_comando(comando: String) {
        if comando == "borrar" {
            hud::ocultar("clips");
            menu::activar("borrar", false);
        }
    }
}

extension_sdk::exportar!(Marcas);
```

Para compilarla (con Rust estable y [`wasm-tools`](https://github.com/bytecodealliance/wasm-tools)):

```text
rustup target add wasm32-unknown-unknown
cargo install wasm-tools
cd docs/extensiones/ejemplo-codigo
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/contador_de_clips.wasm -o paquete/extension.wasm
cargo run -p chiaki-extensiones --example empaquetar -- docs/extensiones/ejemplo-codigo/paquete contador.axolot-ext
```

Es `wasm32-unknown-unknown` y no `wasm32-wasip2`: Axolot no da WASI, y un componente que lo importa
se rechaza. Otro lenguaje sirve si genera un componente para el mismo WIT (por ejemplo, con
[wit-bindgen](https://github.com/bytecodealliance/wit-bindgen)).

El paquete lleva el componente, nunca código ya compilado para la máquina (`.cwasm`): Axolot lo
compila la primera vez y lo guarda en su propia caché, firmada con una clave de este PC, así que
solo carga lo que compiló él mismo.

## Empaquetar

Comprime **el contenido** de la carpeta (o la carpeta entera: si todo queda dentro de una sola
carpeta, Axolot la quita) como ZIP. Puedes dejarle la extensión `.zip` o cambiarla a
`.axolot-ext`.

Si tienes el código de Axolot, esto lo empaqueta y lo comprueba igual que la app al instalarlo:

```text
cargo run -p chiaki-extensiones --example empaquetar -- docs/extensiones/ejemplo ejemplo.axolot-ext
```

### Qué puede llevar el paquete

| Ruta | Qué es |
|---|---|
| `extension.toml` | El manifiesto (obligatorio). |
| `icono.png` | Ícono de la lista (PNG, hasta 512 KB). |
| `*.txt`, `*.md`, `LICENSE`, `COPYING`, `NOTICE`, `README`, `AUTHORS` | Textos, en la raíz (hasta 256 KB cada uno). |
| `temas/*.toml`, `temas/*.png`, `temas/*.jpg` | Temas y sus imágenes. |
| `fondos/*.png`, `fondos/*.jpg` | Fondos sueltos. |
| `locales/<idioma>.toml` | Textos en otros idiomas (hasta 40). |
| `extension.wasm` | El código: un componente de WebAssembly (hasta 8 MB, en la raíz). Hace falta `mundo` en el manifiesto. |

Cualquier otra cosa hace que el paquete no se instale: ejecutables, librerías, scripts, código ya
compilado (`.cwasm`), otros `.wasm`, otras carpetas o carpetas dentro de las carpetas. Además:

- Los nombres de archivos y carpetas solo pueden tener letras sin tilde, números, `.`, `_` y `-`,
  hasta 64 caracteres, sin empezar por `.` ni `-`.
- Nada de rutas que salgan de la carpeta (`..`, rutas absolutas, unidades como `C:`), enlaces
  simbólicos, archivos cifrados ni ZIP64.
- Hasta 200 archivos, 64 MB el paquete y 64 MB todo descomprimido. Cada `.toml`, hasta 64 KB.
- Los textos tienen que estar en UTF-8.
- Lo que agregan macOS y Windows al comprimir (`__MACOSX/`, `.DS_Store`, `Thumbs.db`,
  `desktop.ini`) se ignora.

Si algo no cuadra, Axolot dice qué archivo y por qué (el registro lo guarda en inglés con más
detalle) y no escribe nada.

## Lo que todavía no hacen

- **Volver a una versión anterior**: al actualizar, la versión vieja se borra.
- **El visor de la capturadora** usa el tema de entrada si el elegido es de una extensión (los de
  la carpeta de temas sí los toma), y sus sesiones y clips todavía no les llegan a las extensiones
  con código.
- **El visor de la capturadora** tampoco muestra los comandos ni los widgets de las extensiones:
  solo el stream de Juego remoto.
- Red, catálogo y firmas llegan en las fases siguientes ([EXTENSIONES.md](EXTENSIONES.md)).
