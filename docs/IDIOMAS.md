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
- **`.msi`**: Windows Installer guarda todos los textos con una sola página de códigos, aquí la
  1252. Van dentro los idiomas que caben en ella: inglés, español, alemán, francés, portugués,
  italiano, indonesio, filipino, suajili, neerlandés, sueco y malayo. Los demás ven el `.msi` en
  inglés.

Plan para llevarlos todos al `.msi`, si hace falta:

1. Una transformación de idioma (`.mst`) por página de códigos: 1250 (polaco, checo, húngaro,
   rumano), 1251 (ruso, ucraniano), 1253 (griego), 1254 (turco), 1255 (hebreo), 1256 (árabe,
   persa, urdu), 1258 (vietnamita), 932/936/949/950 (japonés, chinos y coreano). Las escrituras
   de la India, el amárico y el tailandés no tienen página ANSI: quedan en inglés igual.
2. Guardarlas dentro del `.msi` y aplicarlas con `TRANSFORMS=:<idioma>`. Windows Installer no
   las elige solo: hace falta un lanzador o la línea de comandos.

Como el `.exe` ya cubre los 40, la recomendación es dejar el `.msi` para instalaciones
administradas (que suelen ir en inglés) y no hacer el paso 2.
