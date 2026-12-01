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
  1. Ponen `AX_IDIOMA` según `AX_LANGID_UI`, el idioma de la interfaz de Windows (ver abajo).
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

### El idioma de la interfaz de Windows

Windows Installer solo trae `UserLanguageID`, que es el formato regional
(`GetUserDefaultLangID`), no el idioma de la pantalla. Con Windows en inglés y formato de
México, el `.msi` salía en español. Ahora decide `AX_LANGID_UI`:

1. `AxIdiomaInterfaz`, una acción en DLL (tipo 1, en la tabla `Binary`), llama a
   `GetUserDefaultUILanguage` y pone el número.
2. Si la DLL no pudo, `AxIdiomaRegional` (tipo 51) pone `[UserLanguageID]`, como antes.

Las dos van primero en `InstallUISequence` y en `InstallExecuteSequence` (con `/qn` solo corre
la segunda), y solo si `AX_LANGID_UI` está vacía. Así también se puede pedir un idioma:
`msiexec /i axolot.msi AX_LANGID_UI=1041` sale en japonés.

- **Si la DLL falla**: la acción lleva la marca «Continue» (`0x40`, tipo 65), así que la
  instalación sigue. Se probó con una copia del `.msi` con la DLL rota. El registro dice
  «returned actual error code 1157 but will be translated to success due to continue
  marking», sale en español como antes y no aparece ningún error, ni con `/qn` ni con pantallas.
- **La DLL** es `crates/axolot-msi-ca`: una función y ninguna dependencia, todo bajo
  `#[cfg(windows)]`. Un `catch_unwind` evita que un pánico cruce a `msi.dll`. Se enlaza con
  `raw-dylib` (kernel32 y msi), así no necesita bibliotecas de importación.
  - El `build.rs` de `axolot-setup` la compila con el mismo `rustc` y el mismo destino, con la
    CRT estática. Así no depende de `VCRUNTIME140.dll`, que no está en todos los Windows.
  - `include_bytes!` la mete en el exe, así que cualquier `cargo build -p axolot-setup` la trae:
    en local, en la CI y en la release. Si no compila, falla la compilación de `axolot-setup`
    con un mensaje claro.
  - Antes de armar, `comprobar_accion` revisa que sea un PE x64, que sea DLL y que exporte la
    función. Si no, no arma el `.msi`.
  - Pesa unos 210 KB y solo importa `KERNEL32`, `ntdll`, `api-ms-win-core-synch` y `msi`.
- **Arquitectura**: el `.msi` es x64 (Template `x64`) y la DLL también. Windows Installer corre
  cada DLL en el servidor de acciones de su arquitectura, sin ningún bit extra en el tipo
  ([64-Bit Custom Actions](https://learn.microsoft.com/windows/win32/msi/64-bit-custom-actions)).
  El registro lo confirma: «Hello, I'm your 64bit Impersonated custom action server».
- **Por qué no se lee el registro**: la otra opción, sin código, era `AppSearch` sobre
  `HKCU\Control Panel\Desktop\PreferredUILanguages`, y si no está, el idioma de instalación. No da
  siempre lo mismo que `GetUserDefaultUILanguage`:
  - **No siempre existe.** En esta PC no está, porque el idioma nunca se cambió. La función sigue
    su cadena: idioma del usuario, después el preferido del sistema y al final el de instalación
    ([GetUserDefaultUILanguage](https://learn.microsoft.com/windows/win32/api/winnls/nf-winnls-getuserdefaultuilanguage)).
    Con el registro habría que copiar esa cadena a mano (`MuiCached`, `InstallLanguage`) y las
    directivas de grupo.
  - **Cambio pendiente.** Un cambio de idioma vale recién al volver a iniciar sesión
    ([User Interface Language Management](https://learn.microsoft.com/windows/win32/intl/user-interface-language-management)).
    Microsoft no documenta qué guarda esa clave mientras tanto, así que no hay cómo asegurar que
    coincida.
  - **Formato.** Es `REG_MULTI_SZ`, con nombres (`es-MX`), no números. `RegLocator` la devuelve
    empezando y terminando en un nulo
    ([RegLocator Table](https://learn.microsoft.com/windows/win32/msi/reglocator-table)), y las
    condiciones no pueden cortarla.
  - **Paquetes de idioma.** Con uno sin LANGID propio, la función da `LOCALE_CUSTOM_UI_DEFAULT`
    (`0x1400`) y sale en inglés. Para el registro, que un paquete de la Store se escriba igual
    tampoco está documentado. Aquí no se pudo probar: esta PC solo tiene la interfaz en inglés.

  Por eso queda la DLL.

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
  - Un archivo `ajolote grande ñandú.svg` se instaló y se borró, y no quedó carpeta.
- Pantallas, en un escritorio oculto (nada en la pantalla de quien usa la PC): bienvenida y
  cancelación en 21 idiomas. Cada botón se encontró por su texto traducido. Árabe, hebreo, persa
  y urdu salen alineados a la derecha y en orden.
- Interfaz básica (`/qb`) y un mensaje de condición de lanzamiento en japonés: letra de tamaño
  normal. El problema de letra diminuta que se cuenta de otras bases UTF-8 no aparece.

Con la DLL del idioma de la interfaz, en una PC con Windows en inglés y formato de México
(`GetUserDefaultUILanguage` = 1033, `UserLanguageID` = 2058):

- `el_idioma_sale_de_la_interfaz_de_windows` (en `cargo test -p axolot-setup`) abre el `.msi`
  con `msi.dll` y corre la DLL de verdad:
  - `AX_LANGID_UI` = `GetUserDefaultUILanguage`, y `AX_IDIOMA` sale de ese, no del regional.
  - Después, con 14 LANGID puestos a mano, revisa el idioma, `AX_RTL` y el lema traducido. Entre
    ellos están árabe, hebreo, japonés, `es-ES`, `pt-PT`, `zh-HK`, `0x1400` y uno que no existe.
    La DLL no pisa un `AX_LANGID_UI` pasado.
- `la_dll_del_idioma_sirve`: la DLL que va dentro es x64, exporta su función y no depende del
  runtime de Visual C++. Una de 32 bits o sin la función no pasa `comprobar_accion`.
- `msiexec /qn` real: `AX_LANGID_UI = 1033` y `AX_IDIOMA = en`. Antes salía `es419`.
- Pantallas en el escritorio oculto:
  - Sin nada en la línea de comandos sale en inglés.
  - Con `AX_LANGID_UI` sale en árabe, hebreo, japonés y español.
  - Árabe y hebreo, de derecha a izquierda.
- ICE: 0 errores, los mismos tres avisos.

### La carpeta elegida, al reparar y desinstalar

Antes, si se instalaba en otra carpeta con `INSTALLDIR=…`, al desinstalar los archivos quedaban.
`AxCarpetaPrevia` solo corre `NOT Installed`, y Windows Installer volvía a la carpeta de
siempre. Ahora:

- La clave del registro guarda `Carpeta` y también `Producto`, el ProductCode de quien la
  escribió.
- Al reparar o desinstalar, `AxCarpetaUsuario` o `AxCarpetaTodos` vuelven a poner `INSTALLDIR`.
  Solo lo hacen si el `Producto` de ese modo es este, porque en el otro modo puede haber otra
  versión instalada.

Se probó con `msiexec /qn` (en el escritorio oculto), en tres casos:

1. Instalar en `…\Carpeta propia ñandú` con `INSTALLDIR=…`, reparar (`/fa`) y desinstalar
   (`/x`), las dos sin `INSTALLDIR`.
2. Lo mismo con la carpeta por defecto.
3. Instalar 1.0.0 en otra carpeta propia, actualizar a 1.0.1 sin `INSTALLDIR` (fue a la misma) y
   desinstalar.

En los tres no quedó nada: ni archivos ni carpeta, ni la clave del registro, ni la entrada de
«Agregar o quitar programas», ni el acceso del menú Inicio, ni el producto en Windows Installer.

### Lo que falta o hay que decidir

- **Disposición de derecha a izquierda**: la imagen sigue a la izquierda y los botones, en el
  mismo orden.
- **Títulos en japonés y chino**: salen sin negrita, porque la fuente de respaldo no la tiene.
- **Un Windows con la interfaz en otro idioma**: la DLL solo se probó en uno en inglés. Los demás
  idiomas se probaron pasando `AX_LANGID_UI`, y tampoco se probó un paquete de idioma de la Store.
- **Versiones viejas**: un `.msi` anterior a este, instalado en otra carpeta con `INSTALLDIR=…`,
  se desinstala con su propia base, así que deja los archivos. Al actualizar no pasa: la versión
  nueva va a la misma carpeta y la pisa.
