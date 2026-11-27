# Contributing to Axolot

**English** · [Español](#cómo-contribuir)

Thanks for wanting to help! Axolot is a hobby project kept by one person, so answers and
reviews can take a few days. Please be patient.

## Language

Please write issues, questions, discussions and pull requests **in English**, so everyone
(users and collaborators) reads the same thing. A translator is fine. The app and its guides
stay in seven languages.

## Ways to help

- **Report a bug** with the bug form in Issues. Never paste PSN or Microsoft/Xbox tokens, the
  registration key, your PIN or your OBS stream key.
- **Translate** Axolot into your language, or fix a text: see
  [docs/TRANSLATING.md](docs/TRANSLATING.md). No coding needed.
- **Suggest an idea** with the idea form, or ask in Discussions.
- **Send code.** For anything bigger than a small fix, open an issue first so we can agree on
  the approach before you spend time on it.

## Building

You need Windows 10/11 x64 and stable Rust (`rust-toolchain.toml` picks it).

```
cargo build -p chiaki-app
cargo test --workspace
cargo clippy --workspace --all-targets
```

Some tests load FFmpeg 7.1 (shared win64 build) and Opus. Point `CHIAKI_FFMPEG_DIR` and
`CHIAKI_OPUS_DIR` at the folders that hold their DLLs.

## Code style

- **Formatting:** run `rustfmt` only on files you create or that are already formatted. Much of
  the code comes from chiaki-rust as is, and reformatting it makes merging upstream changes
  painful.
- **Small changes to upstream files.** Put new features in their own module or crate when you
  can, and mark additions to upstream code with an `// Extra:` comment.
- **Texts:** every text in the UI goes through `t!("key")`, with the key in
  `crates/chiaki-i18n/locales/en` (and `es-419` if you can). A test checks that every key exists.
- **One topic per pull request**, with a clear title.

## License

Axolot is licensed under the [GNU AGPL v3](LICENSE) (`AGPL-3.0-only`). By sending a pull
request you agree that your contribution is licensed the same way.

You may use AI tools, but you must understand and test what you send.

---

# Cómo contribuir

¡Gracias por querer ayudar! Axolot es un proyecto de hobby que mantiene una sola persona, así
que las respuestas y revisiones pueden tardar unos días. Ten paciencia, por favor.

## Idioma

Escribe los issues, preguntas, discusiones y pull requests **en inglés**, para que todos
(usuarios y colaboradores) lean lo mismo. Puedes usar un traductor. La app y sus guías siguen
en siete idiomas.

## Formas de ayudar

- **Reporta un error** con el formulario de errores en Issues. Nunca pegues tokens de PSN o de
  Microsoft/Xbox, la clave de registro, tu PIN ni la clave de transmisión de OBS.
- **Traduce** Axolot a tu idioma o corrige un texto: mira [docs/TRADUCIR.md](docs/TRADUCIR.md).
  No hace falta programar.
- **Propón una idea** con el formulario de ideas, o pregunta en Discussions.
- **Manda código.** Para algo más grande que un arreglo pequeño, abre primero un issue y nos
  ponemos de acuerdo antes de que le dediques tiempo.

## Compilar

Necesitas Windows 10/11 x64 y Rust estable (`rust-toolchain.toml` lo elige).

```
cargo build -p chiaki-app
cargo test --workspace
cargo clippy --workspace --all-targets
```

Algunas pruebas cargan FFmpeg 7.1 (compilación shared win64) y Opus. Indica las carpetas con
sus DLL en `CHIAKI_FFMPEG_DIR` y `CHIAKI_OPUS_DIR`.

## Estilo del código

- **Formato:** usa `rustfmt` solo en archivos que crees o que ya estén formateados. Mucho del
  código viene tal cual de chiaki-rust, y reformatearlo complica traer los cambios de allá.
- **Cambios pequeños en archivos de chiaki-rust.** Pon lo nuevo en su propio módulo o crate
  cuando se pueda, y marca lo que agregues al código original con un comentario `// Extra:`.
- **Textos:** todo texto de la interfaz pasa por `t!("clave")`, con la clave en
  `crates/chiaki-i18n/locales/en` (y en `es-419` si puedes). Una prueba revisa que existan todas.
- **Un tema por pull request**, con un título claro.

## Licencia

Axolot usa la licencia [GNU AGPL v3](LICENSE) (`AGPL-3.0-only`). Al mandar un pull request
aceptas que tu aporte quede con la misma licencia.

Puedes usar herramientas de IA, pero tienes que entender y probar lo que mandas.
