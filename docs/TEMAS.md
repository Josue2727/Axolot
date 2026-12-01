# Temas de Axolot

> Read in English: [THEMES.md](THEMES.md).

Axolot trae 15 temas de color, y puedes agregar los tuyos o los que comparta la comunidad sin
compilar nada. Un tema es un archivo de texto `.toml` con un nombre y unos colores en hex, y
opcionalmente una imagen de fondo para Inicio.

## Dónde van

En **Ajustes → Apariencia → Carpeta de temas**, el botón **Abrir** abre la carpeta (y la
crea si no existe). Es la carpeta `temas` dentro de los datos de Axolot:

- Instalado o portable en Windows: `data\temas` junto a `axolot.exe` (con el instalador,
  `%LOCALAPPDATA%\Axolot\data\temas`).
- Si esa carpeta no se puede escribir: `%APPDATA%\Axolot\temas`.
- Linux: `~/.local/share/axolot/temas`.

Copia ahí el `.toml` (y su imagen, si trae) y **vuelve a abrir Axolot**: los temas se leen al
arrancar. Aparecen al final del selector **Tema de color**, con el nombre de su autor.

## Con el editor

La forma más fácil, sin abrir ningún archivo: en **Ajustes → Apariencia → Tema de color**, elige
el tema que más se parezca a lo que buscas y pulsa **Personalizar colores**.

- A la izquierda están los 14 colores (los de la tabla de abajo). Elige uno y cámbialo con el
  cuadro (saturación y brillo) y la barra de tono, con el teclado (flechas; con Mayús, de a más)
  o escribiéndolo: vale cualquier forma de las de [Los colores](#los-colores).
- **Color del ajolote**: **Según el acento** (sale del acento y cambia con él), uno de los de
  siempre o **Color libre**, que se elige igual que los otros colores.
- A la derecha se ve cómo queda (una ventana de Axolot en chiquito, con el ajolote) y el
  contraste de los textos importantes: lo que se lee mal sale marcado.
- **Guardar y usar** lo deja en la carpeta de temas y lo pone enseguida, sin reiniciar. Si partiste
  de un tema de esa carpeta, se cambia ese mismo archivo (con su autor y su fondo); si no, se crea
  uno nuevo con el nombre que le pongas.

Si en **Color del ajolote** de Ajustes elegiste un color fijo, ese gana sobre el del tema; al
elegir el ajolote en el editor, Ajustes vuelve a **Según el tema** para que se vea el tuyo.

## A mano

También puedes partir de uno que ya existe y editar el archivo:

1. Elige en **Tema de color** el tema que más se parezca a lo que buscas.
2. Pulsa **Exportar** en **Exportar tema actual** y guarda el archivo en la carpeta de temas. El
   nombre que le pongas al archivo es su `id`.
3. Ábrelo con cualquier editor de texto (el Bloc de notas sirve), cambia `nombre`, `autor` y los
   colores, guárdalo y vuelve a abrir Axolot.

Exportar también sirve para compartir: el archivo (y su imagen) es todo lo que hace falta.

## El formato

```toml
# Tema de color de Axolot.
formato = 1
id = "lago_amanecer"
nombre = "Lago al amanecer"
autor = "Tu nombre"
ajolote = "lavanda"
fondo = "lago_amanecer.png"

[colores]
bg = "#0B0D1A"
sidebar = "#070812"
surface = "#141729"
surface2 = "#1D2140"
accent = "#F08A5D"
accent_text = "#0B0D1A"
accent_soft = "#FFC9A8"
text_primary = "#F4F1FF"
text_secondary = "#ABA8C8"
text_disabled = "#615E80"
success = "#3DD68C"
warn = "#F0B35A"
danger = "#FF6161"
info = "#7DA7FF"
```

| Clave | ¿Hace falta? | Qué es |
|---|---|---|
| `formato` | Sí | Versión del formato. Hoy es `1`. Un archivo con un número mayor pide una versión más nueva de Axolot. |
| `id` | Sí | Identificador único: minúsculas, números, `_` y `-`, hasta 32, empezando por letra o número. No puede ser el de un tema de Axolot (`vice`, `azulejo`…). |
| `nombre` | Sí | Lo que se ve en el selector. Hasta 40 caracteres. |
| `autor` | No | Quién lo hizo. Hasta 40 caracteres. |
| `ajolote` | No | Color de la mascota con este tema: `rosa` (si no pones nada), `azul`, `jade`, `lavanda`, `dorado`, `blanco`, `acento` (un ajolote del color del acento) o cualquier color (`#FF8800`, `#F80`, `rgb(255 136 0)`, `hsl(32 100% 50%)`, `hsv(32 100% 100%)`, `255, 136, 0` u `orange`): la piel sale de ese color y lo demás a juego. |
| `fondo` | No | Imagen de fondo de Inicio, en la misma carpeta que el `.toml` (ver abajo). |
| `[colores]` | Sí | Los colores, en `"#RRGGBB"` o cualquier otra forma de las de abajo. |

### Los colores

Cada color se puede escribir como `#FF8800`, `#F80`, `rgb(255 136 0)`, `hsl(32 100% 50%)`, `hsv(32 100% 100%)`, `255, 136, 0` u `orange`
(los nombres de colores de CSS). El alfa (`#FF8800CC`, `rgb(… / 50%)`) se acepta y no se usa: los
temas son opacos. Al guardar o exportar, Axolot los escribe siempre como `"#RRGGBB"`.

| Color | ¿Hace falta? | Dónde se ve |
|---|---|---|
| `bg` | Sí | Fondo de la ventana. |
| `sidebar` | Sí | Barra lateral (normalmente, un poco más oscura que `bg`). |
| `surface` | Sí | Tarjetas y paneles. |
| `surface2` | Sí | Campos, filas elegidas y lo que se resalta al pasar el ratón. |
| `accent` | Sí | Botones principales, sección activa, interruptores encendidos y el borde del foco. |
| `accent_text` | Sí | Texto e íconos **sobre** `accent`. Con un acento claro, usa un texto oscuro. |
| `accent_soft` | Sí | Detalles e íconos del acento sobre las tarjetas. |
| `text_primary` | Sí | Texto principal. |
| `text_secondary` | Sí | Texto secundario y explicaciones. |
| `text_disabled` | No | Texto de lo que no se puede usar. Si falta, sale de mezclar `text_secondary` con `bg`. |
| `success` | No | Listo, conectado (`#3DD68C` si falta). |
| `warn` | No | Avisos y consola en reposo (`#F0B35A` si falta). |
| `danger` | No | Errores y acciones peligrosas (`#FF6161` si falta). |
| `info` | No | Información (`#7DA7FF` si falta). |

Para que se lea bien, Axolot comprueba en sus temas el contraste de
[WCAG 2](https://www.w3.org/TR/WCAG21/#contrast-minimum), y te recomendamos lo mismo:

- `accent_text` sobre `accent`: 4,5:1 o más.
- `text_primary` sobre `bg` y sobre `surface`: 7:1 o más.
- `text_secondary` sobre `bg`: 4,5:1 o más.

Un tema de la comunidad con poco contraste carga igual, pero queda anotado en el registro. El
editor marca los que bajan del mínimo: 4,5:1 para el texto sobre el acento y el texto principal, y
3:1 para el secundario.

### La imagen de fondo

- Va en la misma carpeta que el `.toml`, y `fondo` es solo el nombre del archivo, sin carpetas.
- PNG o JPEG, de hasta 8 MB y 3840 × 2160 píxeles (o la misma cantidad de píxeles con otra
  forma; ningún lado puede pasar de 8192).
- Se ve detrás de Inicio, atenuada para que el texto se lea, cuando en **Fondo de Inicio** está
  elegido **Según el tema** (el de entrada). Los temas sin imagen usan ahí las Ondas de siempre.
- Al exportar un tema con imagen, la imagen se copia junto al `.toml` con el mismo nombre que él.

## Si algo falla

Un archivo con errores nunca rompe Axolot: se salta, y al abrir la app sale un aviso con el
nombre del archivo y el motivo (el registro lo guarda en inglés, con más detalle). Los motivos más
comunes:

- **TOML mal escrito**: falta una comilla o un `=`. El aviso dice la línea.
- **Falta `formato = 1`** o hay otro número.
- **El `id` no vale o ya existe**: usa solo minúsculas, números, `_` y `-`, y que no sea el de
  otro tema. Si dos archivos tienen el mismo `id`, se carga el primero por orden alfabético.
- **Falta un color o no se entiende** (ver [Los colores](#los-colores)).
- **El fondo no se usa** (no existe, no es PNG ni JPEG o es muy grande): el tema carga igual, sin
  la imagen.

Las claves que Axolot no conoce se ignoran, así que puedes dejar notas o datos para otras
herramientas sin que el tema deje de cargar. Para notas, mejor usa comentarios (`# …`).

Se cargan hasta 100 temas de la comunidad, y cada `.toml` puede pesar hasta 64 KB.
