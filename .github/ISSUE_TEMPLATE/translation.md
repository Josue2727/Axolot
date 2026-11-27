---
name: Translation / Traducción
about: Add a language or fix a text / Agregar un idioma o corregir un texto
title: "[i18n] "
labels: translation
assignees: ''
---

<!--
EN: Thanks for helping translate Axolot! Guide: docs/TRANSLATING.md
    Please describe the issue in English or Spanish; the texts you quote can be in your language.
ES: ¡Gracias por ayudar a traducir Axolot! Guía: docs/TRADUCIR.md
    Describe el issue en inglés o en español; los textos que cites pueden ir en tu idioma.
-->

**Language / Idioma** (BCP 47 code, e.g. `pt-BR`, `fr`, `es-419`):

**What is it? / ¿Qué es?**

- [ ] A new language / Un idioma nuevo
- [ ] A wrong or awkward text / Un texto mal traducido o raro
- [ ] A text that still shows in English / Un texto que todavía sale en inglés

**Where? / ¿Dónde?**
File and key, if you know them (e.g. `home.toml` → `home.welcome`), or the screen where you saw it.
Archivo y clave, si los sabes (p. ej. `home.toml` → `home.welcome`), o la pantalla donde lo viste.

**Current text / Texto actual:**

**Proposed text / Texto propuesto:**

**For a new language / Para un idioma nuevo:**
Attach the `locales/<code>/` folder as a .zip, or open a pull request.
Adjunta la carpeta `locales/<código>/` en un .zip, o abre un pull request.

- [ ] I kept every `{placeholder}` as it was / Dejé todos los `{marcadores}` como estaban
- [ ] `cargo test -p chiaki-i18n` passes / pasa (if you could run it / si pudiste correrlo)
