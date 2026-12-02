# Paleta «Vice» de Axolot

Atardecer de Florida sobre noche índigo: rosa ajolote, naranja y amarillo de puesta de sol,
violeta y turquesa de neón. La fuente de verdad es [`paleta.py`](paleta.py); los scripts de marca
la importan.

## Interfaz

| Nombre | Hex | Uso |
| --- | --- | --- |
| `NOCHE` | `#0D0A1F` | Fondo de la ventana y de las imágenes de fondo. |
| `NOCHE_PROFUNDA` | `#08061A` | Barra lateral, viñeta de los fondos, sombras. |
| `NOCHE_2` | `#161130` | Superficie de tarjetas y paneles. |
| `NOCHE_3` | `#211947` | Superficie elevada, bordes finos, pistas de deslizadores. |
| `ROSA` | `#FF4F9A` | Acento principal: botón primario, selección, enlaces. |
| `ROSA_SUAVE` | `#FF8CC0` | Acento en hover o pulsado; texto de acento sobre fondo oscuro. |
| `NARANJA` | `#FF9F45` | Acento cálido, avisos, grabación. |
| `AMARILLO` | `#FFD36E` | Resaltados puntuales, insignias, estrellas. |
| `VIOLETA` | `#8B5CF6` | Acento secundario y anillo de foco del teclado. |
| `TURQUESA` | `#22D3EE` | Estado correcto o conectado, información. |
| `TEXTO` | `#F3EEFF` | Texto principal. |
| `TEXTO_2` | `#B6A9D6` | Texto secundario, etiquetas, ayudas. |

Son los tonos del encargo sin cambios: con la mascota y los fondos funcionaron bien.

### Contraste (WCAG 2.x)

| Par | Contraste | Nota |
| --- | --- | --- |
| `TEXTO` sobre `NOCHE` / `NOCHE_2` / `NOCHE_3` | 17,1 / 16,0 / 14,3 | AAA |
| `TEXTO_2` sobre `NOCHE` / `NOCHE_2` / `NOCHE_3` | 8,9 / 8,3 / 7,4 | AAA |
| `ROSA` sobre `NOCHE_2` | 5,9 | AA para texto normal |
| `ROSA_SUAVE` sobre `NOCHE_2` | 8,4 | Mejor opción para texto de acento pequeño |
| `NOCHE` sobre `ROSA` | 6,3 | **Texto de los botones rosas: oscuro, no blanco** |
| `TEXTO` sobre `ROSA` | 2,7 | No usar para texto |
| `NARANJA` / `AMARILLO` / `TURQUESA` sobre `NOCHE_2` | 8,9 / 12,8 / 10,0 | AAA |
| `NOCHE` sobre `NARANJA` / `TURQUESA` / `AMARILLO` | 9,5 / 10,8 / 13,7 | Texto de insignias |
| `VIOLETA` sobre `NOCHE_2` | 4,3 | Vale para el anillo de foco (≥ 3:1) y texto grande; no para texto pequeño |
| `TEXTO` sobre `VIOLETA` | 3,7 | Solo texto grande o en negrita |
| `NOCHE_3` sobre `NOCHE` | 1,2 | Diferencia de superficies; los bordes necesitan `NOCHE_3` o más claro |

## Ilustración

Derivados para la mascota y los fondos. No hace falta llevarlos al tema.

| Nombre | Hex | Uso |
| --- | --- | --- |
| `CONTORNO` | `#2B0F3F` | Contorno de la mascota (ciruela). |
| `TINTA` | `#1A0D30` | Ojos y boca. |
| `MAGENTA` | `#E0287F` | Base de las branquias (degradado hacia `NARANJA`). |
| `PIEL_ALTA` | `#FFCFE3` | Piel iluminada; borde de pegatina de la mascota. |
| `PIEL_BAJA` | `#FF8CC0` | Piel en sombra (igual que `ROSA_SUAVE`). |
| `VIENTRE` | `#FFE3EF` | Vientre. |
| `CIELO_1` | `#1E1446` | Cielo alto del atardecer. |
| `CIELO_2` | `#4C2380` | Cielo medio. |
| `CIELO_3` | `#B4358E` | Cielo bajo. |
| `CIELO_4` | `#FF5E8A` | Cielo junto al horizonte, antes del `NARANJA`. |
| `SILUETA` | `#120C2A` | Palmeras, edificios y orillas a contraluz. |

## Degradados de marca

- **Atardecer** (wordmark, pastillas): `ROSA` → `NARANJA` → `AMARILLO`, de abajo arriba o de izquierda a derecha.
- **Branquias**: `MAGENTA` → `ROSA` → `NARANJA`, de la base a la punta.
- **Cielo**: `NARANJA` → `CIELO_4` → `CIELO_3` → `CIELO_2` → `CIELO_1` → `NOCHE_PROFUNDA`, del horizonte hacia arriba.

## Fuentes SVG

- [`ajolote.svg`](../../crates/chiaki-ui/assets/mascota/ajolote.svg): el ajolote de la app. Pinta
  con clases de color (`f-piel-alta`, `s-contorno`…) que la app cambia según el tema y el color
  elegido en Ajustes; abierto tal cual se ve con Vice y el ajolote rosa.
- [`banner.svg`](banner.svg) e [`ia.svg`](ia.svg): banner del README y aviso de IA. El texto de
  cada idioma va en un `<switch>` y el ajolote se enlaza desde el archivo de arriba. Son tarjetas
  con esquinas redondeadas (transparente por fuera) para el fondo claro y el oscuro de GitHub, con
  texto de 26 px o más para que se lean a ~400 px de ancho. La cita de `ia.svg` es textual y su
  fuente está en el comentario del archivo.
- Tipografías: las de la app, en `crates/chiaki-ui/assets/fonts` (SIL Open Font License):
  [Rubik](https://fonts.google.com/specimen/Rubik) para el nombre y la cita, e
  [Inter](https://github.com/rsms/inter) para el resto del texto. El ejemplo `marca` las carga de
  ahí, así que no hace falta instalarlas.
- Los PNG salen de `cargo run -p chiaki-ui --example marca`.

Inspiración: la paleta y el ambiente de la costa de Florida al atardecer. No usa logotipos,
tipografías ni personajes de ningún juego.
