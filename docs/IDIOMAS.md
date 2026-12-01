# Idiomas: estado técnico

Notas para quien mantiene Axolot. Para traducir, ver [TRADUCIR.md](TRADUCIR.md).

## Qué hay

La app tiene 40 idiomas:

- **7 completos**, en `crates/chiaki-i18n/locales/`: `en`, `es-419`, `de`, `fr`, `ja`, `pt-BR`
  y `zh-CN`. Las pruebas exigen que tengan todas las claves de `en`.
- **33 borradores**, en `crates/chiaki-i18n/locales-borrador/`: traducción automática (IA) sin
  revisión nativa. Se cargan igual y salen en el selector con su nombre nativo; lo que les
  falte sale en inglés. La lista, lo que conviene revisar primero y cómo pasarlos a completos
  están en [`locales-borrador/REVISION.md`](../crates/chiaki-i18n/locales-borrador/REVISION.md).
  Cada uno tiene su `glosario.md` con el registro, las comillas, los decimales y los términos.
  La prueba `los_borradores_estan_casi_completos` pide al menos el 98 % de las claves de `en`.

**Automático** elige con `chiaki_i18n::mejor()`: el código exacto, luego un alias
(`zh-Hant`/`zh-HK` → `zh-TW`, `tl` → `fil`, `iw` → `he`, `in` → `id`, `mo` → `ro`, `zsm` → `ms`,
`prs` → `fa`…), luego el idioma sin región (`sv-FI` → `sv`, `nl-BE` → `nl`) y si no, inglés. El
panyabí de Pakistán (alfabeto árabe) no usa el de aquí (gurmukhi).

## De derecha a izquierda

Árabe, persa, urdu y hebreo (`chiaki_i18n::es_rtl`). Lo que está hecho:

- gpui (parche en `vendor/gpui`): un párrafo cuyo primer carácter fuerte es RTL se maqueta de
  derecha a izquierda con DirectWrite, se parte en orden de lectura y se alinea a la derecha
  cuando el texto está alineado a la izquierda. Las marcas apiladas (tailandés, devanagari) no
  se pisan.
- Al cargar un idioma RTL, cada línea que empieza con algo latino o un `{marcador}` («Steam …»,
  «{name} …») lleva una RLM delante (`con_direccion_rtl`), para que se lea como el resto.

Lo que falta (decidido así, por ahora):

- La disposición no se espeja: la barra lateral, las flechas y los íconos siguen como en LTR.
- Un texto RTL con varios colores o estilos en la misma línea puede salir en orden raro.
- El cursor y la selección de los campos de texto con árabe o hebreo.
- macOS sin probar; la capa Direct2D del stream (`capa.rs`) no usa este parche.

## Fuentes

Inter (texto) y Rubik (títulos) van dentro del exe, recortadas a letras latinas. Todo lo demás
sale de las fuentes del sistema:

- **Windows**: los respaldos de DirectWrite (Segoe UI para griego, cirílico, hebreo y árabe;
  Nirmala UI para las escrituras de la India; Ebrima para el amárico; Leelawadee UI para el
  tailandés; Yu Gothic, Microsoft YaHei, JhengHei y Malgun Gothic para japonés, chino y
  coreano). La prueba `test_translations_without_empty_boxes` (en
  `vendor/gpui/src/platform/windows/direct_write.rs`) pasa por DirectWrite todos los textos de
  los 40 idiomas, con Inter y con Rubik, y falla si algún carácter sale como caja vacía.
  Pasa en Windows 11.
- **Linux**: depende de las fuentes instaladas. El `.deb` recomienda `fonts-noto-core` y
  `fonts-noto-cjk`; el PKGBUILD, `noto-fonts` y `noto-fonts-cjk`. Sin ellas, el hindi, el tamil,
  el tailandés o el amárico pueden salir como cajas. No se probó en un Linux real.

## Textos largos

- `test_long_translations_wrap_inside` (mismo archivo): los 40 textos más largos de `de`, `ja`,
  `hu`, `el`, `ta`, `ar` y `he`, partidos a 260 y 420 px con Inter y los respaldos reales, caben
  en su línea (salvo una palabra sola más larga que la línea, que se corta).
- Modo TV: el estado de cada tarjeta se parte en dos líneas como mucho, el nombre se corta con
  «…» y los nombres de los modos se parten dentro de su tarjeta.

## Instaladores

- **`.exe` (`axolot-setup`)**: usa `chiaki-i18n`, así que sale en los 40 idiomas.
- **`.msi`**: sale en 39, los 40 menos el javanés, que no tiene LANGID (Windows no puede
  pedirlo). El idioma se elige solo al abrirlo con doble clic; no hace falta lanzador ni línea
  de comandos.

### Cómo lo hace el `.msi`

- **Base de datos en UTF-8** (página de códigos 65001). Windows Installer acepta cualquier
  página que pase `IsValidCodePage`
  ([Code Page Handling](https://learn.microsoft.com/windows/win32/msi/code-page-handling-windows-installer-)),
  y en UTF-8 caben todas las escrituras en un solo `.msi`, sin transformaciones (`.mst`) por
  página de códigos. El resumen (`SummaryInformation`) sigue en 1252: solo lleva ASCII.
- **Marca de cadena multibyte** (no documentada). `msi.dll` pone el bit `0x8000` del contador
  de referencias de `_StringPool` en cada cadena que no es ASCII. Sin él, en una base UTF-8 lee
  un carácter por byte y deja ceros al final de cada texto. En el registro detallado se ven
  como `[~]`, y un texto en japonés lleva casi tantos ceros como letras. En pantalla no se notan,
  pero cortarían cualquier texto que siga a uno traducido.

  El crate `msi` no pone esa marca, así que `marcar_cadenas_multibyte` la agrega antes de que
  `msi.dll` toque la base. Lo hace con `cfb`: licencia MIT, del mismo autor que `msi`, ya estaba
  entre las dependencias y la 0.16.0 salió el 31/10/2026.

  Cómo se comprobó:
  - Una cadena que guarda `msi.dll` en una base 65001 lleva la marca (`0x8001`) y se lee exacta.
  - La misma cadena escrita por el crate se lee con ceros.
  - Al marcarla, se lee exacta.
- **Un texto, una propiedad por idioma**: `T_LEMA.en`, `T_LEMA.ja`, `T_LEMA.es419`… Al abrir,
  unas acciones SetProperty (tipo 51) hacen esto:
  1. Ponen `AX_IDIOMA` según `UserLanguageID`.
  2. Cada `T_…` pasa a valer el nombre de la suya (`T_LEMA` = `T_LEMA.ja`).
  3. Las pantallas piden `[[T_LEMA]]`.

  `[T_LEMA.[AX_IDIOMA]]` también funciona, pero ICE03 lo rechaza («Invalid format string»). Los
  textos no pueden llevar `[ ] { }`, porque se confundirían con el formato; lo controla una
  prueba.
- **Qué idioma sale**: `idiomas_windows()` recorre todos los LANGID y les aplica
  `chiaki_i18n::mejor()`, la misma regla que «Automático». Ejemplos:
  - `es-ES` y `es-MX` dan `es-419`.
  - `pt-PT` da `pt-BR`.
  - `zh-HK` da `zh-TW`.
  - `nl-BE` da `nl`.
  - El panyabí de Pakistán da inglés.

  Sin coincidencia, sale en inglés.
- **De derecha a izquierda** (árabe, persa, urdu y hebreo):
  - Los atributos del diálogo solo espejan la barra de título.
  - Los que sirven son los del control: RTLRO (`0x20`) y RightAligned (`0x40`), en Text,
    CheckBox y RadioButtonGroup. LeftScroll (`0x80`) lo marca ICE45 en esos controles.
  - Un atributo no se puede cambiar con una condición. Por eso cada texto traducido tiene un
    control gemelo `…R` con esos bits, y `AX_RTL` decide cuál se ve.
  - Las rutas y los botones no cambian. Una ruta de derecha a izquierda se desordena
    (`AxolotPrueba\msi40-`), y los botones llevan una o dos palabras centradas.
- **Fuente**: los estilos usan Segoe UI. Las escrituras que no tiene (japonés, chino, coreano,
  las de la India, amárico, tailandés) las completa el enlace de fuentes de Windows, como en
  cualquier ventana.

### Qué se verificó (1/12/2026, Windows 11)

- `los_textos_llegan_a_windows_letra_por_letra` (en `cargo test -p axolot-setup`) lee la tabla
  `Property` con `msi.dll` y compara byte por byte cada texto de los 39 idiomas con
  `chiaki-i18n`. Exige que estén japonés, chino simplificado y tradicional, coreano, griego,
  ruso, hebreo, árabe, persa, urdu, hindi, tamil, bengalí, tailandés, vietnamita y amárico.
  También comprueba los nombres de archivo con tildes.
- ICE (`scripts/validar-msi.ps1`): 0 errores. Los avisos son los dos ICE57 que ya se ignoran y
  el ICE61, igual que con el `.msi` en 1252.
- Instalación real por usuario con `msiexec /qn` y luego desinstalación:
  - Código 0 en las dos.
  - Sin `[~]` en el registro detallado.
  - `AX_IDIOMA` quedó en `es419` con `UserLanguageID=2058`.
  - Un archivo `ajolote grande ñandú.svg` se instaló y se borró, y no quedó carpeta.
- Pantallas, en un escritorio oculto (nada en la pantalla de quien usa la PC): bienvenida y
  cancelación en 21 idiomas. Cada botón se encontró por su texto traducido. Árabe, hebreo, persa
  y urdu salen alineados a la derecha y en orden.
- Interfaz básica (`/qb`) y un mensaje de condición de lanzamiento en japonés: letra de tamaño
  normal. El problema de letra diminuta que se cuenta de otras bases UTF-8 no aparece.

### Lo que falta o hay que decidir

- **`UserLanguageID` es el formato regional, no el idioma de la pantalla.** Windows Installer no
  tiene una propiedad con el idioma de la interfaz. Con Windows en inglés y formato de México,
  el `.msi` sale en español.

  Para usar el idioma de la pantalla haría falta una acción en una DLL
  (`GetUserDefaultUILanguage`). Queda para decidir.
- **Disposición de derecha a izquierda**: la imagen sigue a la izquierda y los botones, en el
  mismo orden.
- **Títulos en japonés y chino**: salen sin negrita, porque la fuente de respaldo no la tiene.
- **Desinstalar con otra carpeta** (ya pasaba con el `.msi` en 1252): si se instala con
  `INSTALLDIR=…` en la línea de comandos, al desinstalar los archivos quedan. `AxCarpetaPrevia`
  solo corre `NOT Installed`, así que la carpeta vuelve a la de siempre. Con la carpeta por
  defecto no pasa.
