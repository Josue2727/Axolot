# Extensiones de Axolot: guía para hacerlas

> Read in English: [EXTENSIONS-GUIDE.md](EXTENSIONS-GUIDE.md).

Una extensión es un paquete (un archivo ZIP) que le agrega cosas a Axolot sin compilar nada. Por
ahora (fase 1) puede traer:

- **Temas de color**, en el mismo formato que los de la carpeta de temas ([TEMAS.md](TEMAS.md)),
  con su imagen de fondo si quieres.
- **Fondos de Inicio** sueltos, que salen en **Fondo de Inicio** junto a los que trae Axolot.
- **Traducciones de sus propios textos** (su nombre, su descripción y los nombres de sus temas y
  fondos). No pueden cambiar ningún texto de la app.

Una extensión **no ejecuta código** y no puede leer tus cuentas, tus consolas, tus códigos ni tus
ajustes: Axolot solo copia sus archivos a su propia carpeta y lee de ahí temas, imágenes y textos.
El diseño completo, con lo que viene después (código en WebAssembly, catálogo firmado), está en
[EXTENSIONES.md](EXTENSIONES.md).

## Instalar, apagar y quitar

En **Ajustes → Extensiones**:

- **Instalar desde un archivo…** abre el selector de archivos. Axolot lee el paquete entero y lo
  comprueba antes de escribir nada; si está bien, muestra qué trae y qué podrá hacer, con el
  aviso **Sin verificar** (todavía no hay catálogo: instala solo lo que venga de alguien en quien
  confíes). Con **Instalar**, sus temas y fondos aparecen al momento en **Apariencia**.
- Cada extensión tiene un interruptor para **apagarla** sin quitarla y un botón **Desinstalar**.
  Si usabas uno de sus temas o fondos, vuelve el de entrada (y si la vuelves a encender, el
  tuyo).
- **Abrir carpeta** abre la carpeta de las extensiones (`extensiones` en los datos de Axolot,
  junto a `temas`).

El estado de cada una:

| Estado | Qué quiere decir |
|---|---|
| **Activada** | Cargada: sus temas y fondos están en Apariencia. |
| **Desactivada** | Instalada pero apagada. |
| **Incompatible** | Pide algo que esta versión de Axolot no tiene (otra versión de la app, un formato más nuevo, código). Dice el motivo. |
| **Dañada** | Le falta algo o cambió desde que se instaló. Dice qué archivo. Desinstálala y vuelve a instalarla. |

No copies extensiones a mano a la carpeta: Axolot guarda al instalar el tamaño y el CRC de cada
archivo, y una carpeta que no se instaló desde la app (o que cambió después) queda como
**Dañada** y no se carga.

### Modo seguro

Si una extensión no deja abrir Axolot, ábrelo sin extensiones:

```text
axolot --sin-extensiones
```

(`--no-extensions` también sirve.) Así no se carga ninguna, pero se ven en Ajustes → Extensiones
para quitar la que da problemas.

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
| `capacidades` | Sí | Lo que pide. En la fase 1: `"temas"` y `"fondos"`. Una capacidad que esta versión no conoce la deja **Incompatible**. |
| `[[fondos]]` | No | Los fondos sueltos, uno por bloque (hasta 20). |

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

Cualquier otra cosa hace que el paquete no se instale: ejecutables, librerías, scripts, otras
carpetas o carpetas dentro de las carpetas. Además:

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

- **Actualizar**: para instalar otra versión de la misma extensión, desinstala la anterior.
- **El visor de la capturadora** usa el tema de entrada si el elegido es de una extensión (los de
  la carpeta de temas sí los toma).
- Código, eventos, red, catálogo y firmas llegan en las fases siguientes
  ([EXTENSIONES.md](EXTENSIONES.md)).
