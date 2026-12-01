# Traducir Axolot

> Read in English: [TRANSLATING.md](TRANSLATING.md).

La interfaz de Axolot viene completa en inglés, español de Latinoamérica, alemán, francés,
japonés, portugués de Brasil y chino simplificado, y en borrador en 33 idiomas más. Agregar un
idioma nuevo solo requiere una carpeta con archivos de texto. No necesitas saber Rust.

## Cómo se guardan las traducciones

Cada idioma es una carpeta en `crates/chiaki-i18n/locales/` con su
[código BCP 47](https://www.w3.org/International/articles/language-tags/index.es): `en`, `es-419`,
`pt-BR`, `fr`, `de`… Dentro hay un archivo `.toml` por cada parte de la app, así varias personas
pueden traducir a la vez sin pisarse:

| Archivo | Qué incluye |
|---|---|
| `general.toml` | El nombre del idioma |
| `common.toml` | Botones, navegación, nombres de los temas y mensajes al abrir |
| `home.toml` | La página de Inicio |
| `consoles.toml` | La página de Consolas y el asistente de registro |
| `info.toml` | La página de Información |
| `settings.toml`, `video.toml` | Ajustes |
| `stream.toml` | El stream, el HUD, el menú y los mensajes de conexión |
| `psn.toml` | El inicio de sesión en PSN |
| `extras.toml` | Grabación, clips, OBS, Discord y los ajustes de Extras |
| `capture.toml` | El visor de la capturadora |
| `setup.toml` | El instalador y el desinstalador de Windows |

Cada archivo tiene tablas (`[home]`, `[settings.video]`…) y líneas como esta:

```toml
[home]
welcome = "¡Qué onda! Tu PS5 está a un clic."
```

Lo que va antes del `=` es la clave. La app busca los textos por su clave, así que **nunca cambies
las claves ni los nombres de las tablas**. Traduce solo el texto entre comillas.

El inglés (`en`) es la referencia y tiene todas las claves. Si a tu idioma le falta una, la app
muestra el texto en inglés, así que una traducción a medias también funciona.

## Borradores

Los idiomas de `crates/chiaki-i18n/locales-borrador/` (árabe, coreano, hebreo, hindi, italiano,
polaco, ruso, sueco, turco…) son traducción automática sin revisión de hablantes nativos. La app
los carga y se pueden elegir, pero pueden sonar raro. Si hablas uno, la ayuda más útil es
revisarlo: cada carpeta tiene un `glosario.md` con las decisiones tomadas, y
[`REVISION.md`](../crates/chiaki-i18n/locales-borrador/REVISION.md) dice qué mirar primero.
Cuando un idioma esté revisado entero, su carpeta pasa a `locales/`.

Detalles técnicos (de derecha a izquierda, fuentes, instaladores): [IDIOMAS.md](IDIOMAS.md).

## Agregar un idioma

1. Copia la carpeta `crates/chiaki-i18n/locales/en/` a `crates/chiaki-i18n/locales/<código>/`, por
   ejemplo `locales/pt-BR/`.
2. En `general.toml`, cambia `name` dentro de `[language]` por el nombre del idioma escrito en ese
   mismo idioma (`"Português (Brasil)"`, `"Français"`…).
3. Traduce el texto entre comillas, archivo por archivo. Puedes borrar las líneas que todavía no
   traduzcas y saldrán en inglés. No agregues claves que no estén en `en`.
4. Pruébala (mira abajo) y abre un pull request, o mándala con la
   [plantilla de issue de traducción](../.github/ISSUE_TEMPLATE/translation.md).

## Reglas para el texto

- **Deja los `{marcadores}` tal cual**: `{n}`, `{name}`, `{error}`… La app los cambia por un número,
  el nombre de una consola o un error. Puedes moverlos dentro de la frase, pero no los traduzcas,
  ni les cambies el nombre, ni los quites.
  `consoles.visible = "{shown} of {total} consoles visible"` queda como
  `"{shown} de {total} consolas a la vista"`.
- `\n` es un salto de línea y `\"` son comillas dentro del texto: déjalos.
- Los nombres de productos y teclas se quedan igual: PS5, PSN, Remote Play, OBS, Discord, HDR, F9,
  Tab, Ctrl+Q…
- Escribe corto. Muchos textos van en botones o en columnas angostas.
- Usa las comillas de tu idioma (« », “ ”, „ “…).

Para el español de Latinoamérica (`es-419`), escribe para México y Centroamérica: tutea, di
«control» (no «mando»), «video» (no «vídeo»), «computadora» (no «ordenador»), «presiona» o «haz
clic» (no «pulsa»), «celular» y «ustedes» (nunca «vosotros»).

## Probar tu traducción

Desde la carpeta del repositorio:

```sh
cargo test -p chiaki-i18n
```

Las pruebas revisan que:

- todos los `.toml` se puedan leer,
- tu idioma no tenga claves que no estén en inglés,
- cada texto tenga los mismos `{marcadores}` que en inglés,
- cada clave que usa el código exista en inglés.

Después compila y abre Axolot, ve a **Ajustes → Extras → Apariencia → Idioma** y elige tu idioma.
La interfaz cambia al momento, sin reiniciar. **Automático** sigue el idioma de Windows y elige el
más parecido (Windows en `es-MX` usa `es-419`).

## Para quien programa

- Muestra los textos con `chiaki_i18n::t!("tabla.clave")`, que devuelve un `&'static str`. Para
  textos con valores usa `t!("tabla.clave", n = 3, name = x)`, que devuelve un `String`.
- Agrega cada clave nueva a `locales/en/` y a cada traducción completa (`COMPLETOS` en
  `crates/chiaki-i18n/src/lib.rs`: `es-419`, `de`, `fr`, `ja`, `pt-BR`, `zh-CN`). Las pruebas exigen
  que todas tengan las mismas claves y marcadores que el inglés.
- Los mensajes del registro y de error van solo en inglés.
- El idioma puede cambiar con la app abierta, así que nunca guardes un texto traducido en un `const`
  o un `static`. Pídelo con `t!` al pintar.
- No traduzcas los mensajes del log (`tracing::*`), las claves de ajustes, los ids ni los nombres de
  archivo.
