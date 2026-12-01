# Translating Axolot

> Leer en español: [TRADUCIR.md](TRADUCIR.md).

Axolot's interface comes complete in English, Latin American Spanish, German, French, Japanese,
Brazilian Portuguese and Simplified Chinese, and as a draft in 33 more languages. Adding a new
language only takes a folder of text files. You don't need to know Rust.

## How the translations are stored

Every language is a folder in `crates/chiaki-i18n/locales/`, named with its
[BCP 47 code](https://www.w3.org/International/articles/language-tags/): `en`, `es-419`, `pt-BR`,
`fr`, `de`… Inside it there is one `.toml` file per part of the app, so several people can work at
the same time without stepping on each other:

| File | What it covers |
|---|---|
| `general.toml` | The language's own name |
| `common.toml` | Buttons, navigation, theme names, startup messages |
| `home.toml` | Home page |
| `consoles.toml` | Consoles page and the registration wizard |
| `info.toml` | About page |
| `settings.toml`, `video.toml` | Settings |
| `stream.toml` | Stream view, HUD, menu and connection messages |
| `psn.toml` | PSN sign-in |
| `extras.toml` | Recording, clips, OBS, Discord and the Extras settings |
| `capture.toml` | Capture card viewer |
| `setup.toml` | The Windows installer and uninstaller |

Each file has tables (`[home]`, `[settings.video]`…) and lines like this:

```toml
[home]
welcome = "Welcome back! Your PS5 is one click away."
```

The part before `=` is the key. The app looks texts up by key, so **never change keys or table
names**. Only translate the text between quotes.

English (`en`) is the reference: every key exists there. If your language is missing a key, the app
shows the English text, so a half-finished translation still works.

## Drafts

The languages in `crates/chiaki-i18n/locales-borrador/` (Arabic, Korean, Hebrew, Hindi, Italian,
Polish, Russian, Swedish, Turkish…) are machine translations that no native speaker has reviewed
yet. The app loads them and you can choose them, but they may sound off. If you speak one, the
most useful help is reviewing it: every folder has a `glosario.md` with the choices made, and
[`REVISION.md`](../crates/chiaki-i18n/locales-borrador/REVISION.md) (in Spanish) says what to
check first. Once a language is fully reviewed, its folder moves to `locales/`.

Technical notes (right to left, fonts, installers), in Spanish: [IDIOMAS.md](IDIOMAS.md).

## Add a language

1. Copy the folder `crates/chiaki-i18n/locales/en/` to `crates/chiaki-i18n/locales/<code>/`, for
   example `locales/pt-BR/`.
2. In `general.toml`, set `name` under `[language]` to the language's name in that same language
   (`"Português (Brasil)"`, `"Français"`…).
3. Translate the text between quotes, file by file. You can delete lines you haven't translated yet;
   they'll show up in English. Don't add keys that aren't in `en`.
4. Test it (see below) and open a pull request, or send it with the
   [translation issue template](../.github/ISSUE_TEMPLATE/translation.md).

## Rules for the text

- **Keep the `{placeholders}` exactly as they are**: `{n}`, `{name}`, `{error}`… The app replaces
  them with a number, a console name or an error. You can move them inside the sentence, but don't
  translate, rename or remove them.
  `consoles.visible = "{shown} of {total} consoles visible"` can become
  `"{shown} de {total} consolas a la vista"`.
- `\n` is a line break and `\"` is a quote mark inside the text: keep them.
- Leave product and key names as they are: PS5, PSN, Remote Play, OBS, Discord, HDR, F9, Tab, Ctrl+Q…
- Keep it short. Many texts sit on buttons or narrow columns.
- Use the quote marks your language uses (“ ”, « », „ “…).

## Test your translation

From the repository folder:

```sh
cargo test -p chiaki-i18n
```

The tests check that:

- every `.toml` file can be read,
- your language has no keys that English doesn't have,
- every text has the same `{placeholders}` as in English,
- every key the code uses exists in English.

Then build and open Axolot, go to **Settings → Extras → Appearance → Language** and choose your
language. The interface switches right away, with no restart. **Automatic** follows the Windows
display language and picks the closest match (Windows in `es-MX` uses `es-419`).

## For developers

- Show texts with `chiaki_i18n::t!("table.key")`, which returns a `&'static str`. For texts with
  values, use `t!("table.key", n = 3, name = x)`, which returns a `String`.
- Add every new key to `locales/en/` and to every complete translation (`COMPLETOS` in
  `crates/chiaki-i18n/src/lib.rs`: `es-419`, `de`, `fr`, `ja`, `pt-BR`, `zh-CN`). The tests require
  them all to have the same keys and placeholders as English.
- Log and error messages are English only.
- The language can change while the app is open, so never keep a translated text in a `const` or
  `static`. Ask for it with `t!` when you paint.
- Don't translate log or error messages (`tracing::*`, `Err(...)`), settings keys, ids or file names.
