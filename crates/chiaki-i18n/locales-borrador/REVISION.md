# Borradores: qué falta revisar

Los 33 idiomas de esta carpeta son **traducción automática (IA) sin revisión de hablantes
nativos**. La app los carga y se pueden elegir en Ajustes, pero cualquier texto puede sonar raro o
estar mal. Cuando alguien nativo revise un idioma completo, su carpeta pasa a `locales/` (un
`git mv`) y se borra de esta lista.

| Código | Idioma | Revisión nativa |
| --- | --- | --- |
| am | አማርኛ (amárico) | no |
| ar | العربية (árabe) | no |
| bn | বাংলা (bengalí) | no |
| cs | Čeština (checo) | no |
| el | Ελληνικά (griego) | no |
| fa | فارسی (persa) | no |
| fil | Filipino | no |
| gu | ગુજરાતી (guyaratí) | no |
| ha | Hausa | no |
| he | עברית (hebreo, de derecha a izquierda) | no |
| hi | हिन्दी (hindi) | no |
| hu | Magyar (húngaro) | no |
| id | Bahasa Indonesia | no |
| it | Italiano | no |
| jv | Basa Jawa (javanés) | no |
| ko | 한국어 (coreano) | no |
| mr | मराठी (maratí) | no |
| ms | Bahasa Melayu (malayo) | no |
| nl | Nederlands (neerlandés) | no |
| pa | ਪੰਜਾਬੀ (panyabí, gurmukhi) | no |
| pl | Polski (polaco) | no |
| ro | Română (rumano) | no |
| ru | Русский (ruso) | no |
| sv | Svenska (sueco) | no |
| sw | Kiswahili (suajili) | no |
| ta | தமிழ் (tamil) | no |
| te | తెలుగు (telugu) | no |
| th | ไทย (tailandés) | no |
| tr | Türkçe (turco) | no |
| uk | Українська (ucraniano) | no |
| ur | اردو (urdu) | no |
| vi | Tiếng Việt (vietnamita) | no |
| zh-TW | 繁體中文 (chino tradicional) | no |

## Claves traducidas después, también sin revisión

Además de los glosarios (`<código>/glosario.md`), estas claves se tradujeron aparte, con los
términos de cada glosario. Conviene mirarlas primero:

- `settings.system.steam_offer_title`, `steam_offer_desc`, `steam_offer_no`, `steam_offer_yes`
  (los 23 primeros): la pregunta de agregar Axolot a Steam después de configurar.
- En los 10 de abajo: `tactil.toml`, `vr.toml`, `capture.fsr` y `capture.menu.fsr`, las
  claves nuevas de `extensiones` (`cap_menu`, `cap_hud`, `m_repetido`, `m_demasiados`,
  `m_necesita_mundo`) y de `stream.menu` (`group_extensions`, `group_extension`, `ext_*`):
  pantalla táctil, pantalla grande en VR, AMD FSR 4 y extensiones en el menú del stream.
- `red.toml` entero (los 33): «Jugar fuera de casa», la prueba de red (NAT, UPnP, CGNAT) y sus
  consejos. Depende de `locales/en/red.toml`, que llega con la rama de integración; hasta mezclarla,
  la prueba `claves_y_marcadores_coinciden` falla por claves de más.
- AFMF del driver (`capture.menu.afmf` y `capture.afmf`), la sincronización vertical del visor
  (`settings.extras.viewer_vsync` y `viewer_vsync_desc`) y el editor de paletas (`editor_tema.toml`
  entero), en los 33. Se tradujeron juntos desde `en` con las reglas de cada glosario (registro,
  comillas, marcas RTL antes de «(» tras texto latino y frases sin género donde el verbo lo marca).

## Los 10 que se agregaron después

`pl`, `nl`, `uk`, `ms`, `ro`, `el`, `cs`, `sv`, `hu` y `he` se tradujeron de una vez desde `en`
(todas las claves, `red.toml` incluido), cada uno con su `glosario.md` (registro, comillas,
decimales, términos fijos y si los menús de PS5/PS4/Xbox van traducidos o en inglés). Las
decisiones que conviene que un nativo confirme primero:

- **Menús de consola.** En `pl`, `nl`, `uk`, `ro`, `el`, `cs`, `sv` y `hu` los nombres de los
  menús de PS5/PS4/Xbox se tradujeron desde el inglés, no se copiaron de la interfaz oficial (en
  `ro`, los de Xbox van en inglés). En `ms` y `he` van en inglés a propósito. Hay que compararlos
  con una consola puesta en ese idioma.
- **Hebreo (`he`).** Infinitivo o «יש ל…» para no elegir género; comillas rectas; separador
  decimal con punto. Las líneas que empiezan con algo latino («Steam …», «{name} …») llevan una RLM
  delante al cargar (`con_direccion_rtl`), igual que en árabe, persa y urdu.
- **Húngaro (`hu`).** Los `{marcadores}` van detrás de dos puntos o con «a(z)», porque el
  artículo y los sufijos dependen de la palabra que entra.
- **Checo (`cs`) y polaco (`pl`).** Los contadores van como «Etiqueta: {n}» para no declinar
  según el número.

