# Axolot extensions: a guide for authors

> Leer en español: [EXTENSIONES-GUIA.md](EXTENSIONES-GUIA.md).

An extension is a package (a ZIP file) that adds things to Axolot without building anything. For
now (phase 1) it can bring:

- **Color themes**, in the same format as the ones in the themes folder ([THEMES.md](THEMES.md)),
  with their background image if you want.
- Standalone **Home backgrounds**, listed under **Home background** next to the ones Axolot ships.
- **Translations of its own texts** (its name, its description and the names of its themes and
  backgrounds). They can't change any text of the app.

An extension **doesn't run code** and can't read your accounts, consoles, codes or settings:
Axolot only copies its files into their own folder and reads themes, images and texts from there.
The full design, with what comes next (WebAssembly code, a signed catalog), is in
[EXTENSIONES.md](EXTENSIONES.md) (Spanish).

## Installing, turning off and removing

In **Settings → Extensions**:

- **Install from file…** opens the file picker. Axolot reads the whole package and checks it
  before writing anything; if it's fine, it shows what it brings and what it will be able to do,
  with the **Not verified** notice (there is no catalog yet: only install what comes from someone
  you trust). With **Install**, its themes and backgrounds show up in **Appearance** right away.
- Each extension has a switch to **turn it off** without removing it, and an **Uninstall**
  button. If you were using one of its themes or backgrounds, the default one comes back (and if
  you turn it on again, yours does).
- **Open folder** opens the extensions folder (`extensiones` in Axolot's data, next to `temas`).

The state of each one:

| State | What it means |
|---|---|
| **On** | Loaded: its themes and backgrounds are in Appearance. |
| **Off** | Installed but turned off. |
| **Incompatible** | It asks for something this version of Axolot doesn't have (another app version, a newer format, code). The reason is shown. |
| **Damaged** | Something is missing or changed since it was installed. The file is shown. Uninstall it and install it again. |

Don't copy extensions into the folder by hand: when installing, Axolot records the size and CRC
of every file, and a folder that wasn't installed from the app (or that changed afterwards) shows
as **Damaged** and isn't loaded.

### Safe mode

If an extension keeps Axolot from opening, start it without extensions:

```text
axolot --no-extensions
```

(`--sin-extensiones` works too.) None is loaded, but they're listed in Settings → Extensions so
you can remove the one causing trouble.

## Making one

There's a complete example in [`docs/extensiones/ejemplo`](extensiones/ejemplo): a theme with its
background, a standalone background, and the texts in English and Spanish. The easiest way is to
copy it and change it.

```text
my-extension/
├── extension.toml        ← the manifest (required)
├── icono.png             ← icon for the list (optional)
├── LICENSE               ← the license (recommended)
├── temas/
│   ├── lago.toml         ← a color theme
│   └── lago.png          ← its background image
├── fondos/
│   └── noche.png         ← a standalone background (declared in extension.toml)
└── locales/
    ├── en.toml           ← its texts in English
    └── es-419.toml       ← and in Spanish
```

The folder and key names are in Spanish, like the rest of Axolot's file formats: `temas` =
themes, `fondos` = backgrounds, `nombre` = name, `autor` = author, `licencia` = license,
`descripcion` = description, `fuente` = source, `capacidades` = capabilities, `archivo` = file,
`opacidad` = opacity.

### `extension.toml`

```toml
formato = 1
id = "ejemplo-lago"
nombre = "Sunrise lake"
version = "1.0.0"
autor = "Your name"
licencia = "CC0-1.0"
descripcion = "A color theme with its background, and a night background for Home."
fuente = "https://example.com/my-extension"
app = ">=1.1"
capacidades = ["temas", "fondos"]

[[fondos]]
id = "noche"
nombre = "Lake at night"
archivo = "fondos/noche.png"
opacidad = 0.7
```

| Key | Required? | What it is |
|---|---|---|
| `formato` | Yes | Package format version. Today it's `1`; a newer one needs a newer Axolot. |
| `id` | Yes | Unique identifier: lowercase letters, digits, `_` and `-`, 2 to 40, starting with a letter or digit (and not `con`, `nul`, `com1`… which Windows doesn't allow as folder names). It's the name of its folder: two extensions can't share it. |
| `nombre` | Yes | What the list shows. Up to 60 characters. |
| `version` | Yes | A [semver](https://semver.org/) version (`1.0.0`, `2.1.3-beta.1`…). |
| `autor` | Yes | Who made it. Up to 60 characters. Themes without `autor` use this one. |
| `licencia` | Yes | The license, ideally as an [SPDX identifier](https://spdx.org/licenses/) (`CC0-1.0`, `CC-BY-4.0`, `MIT`…). Up to 60 characters. |
| `descripcion` | No | One or two sentences. Up to 300 characters. |
| `fuente` | No | Where its source files or its page are, with `https://`. |
| `app` | No | Which Axolot versions work, as a semver requirement (`">=1.1"`, `">=1.1, <2"`). With a version that doesn't match it shows as **Incompatible**. |
| `capacidades` | Yes | What it asks for. In phase 1: `"temas"` (themes) and `"fondos"` (backgrounds). A capability this version doesn't know makes it **Incompatible**. |
| `[[fondos]]` | No | The standalone backgrounds, one block each (up to 20). |

Each `[[fondos]]`:

| Key | Required? | What it is |
|---|---|---|
| `id` | Yes | Identifier inside the extension (the rules of a theme `id`, up to 32). |
| `nombre` | Yes | What **Home background** shows. Up to 40 characters. |
| `archivo` | Yes | The image: `fondos/<name>.png`, `.jpg` or `.jpeg`. |
| `opacidad` | No | How much it shows over the theme's background color, from `0.2` to `1` (`0.6` if missing). |

What it brings has to be asked for: themes in `temas/` without `"temas"` in `capacidades`, or
`[[fondos]]` without `"fondos"`, and the package isn't installed.

### Themes

Each `temas/*.toml` is a theme in the usual format ([THEMES.md](THEMES.md)); its background image
(`fondo = "lago.png"`) also goes in `temas/`. Inside Axolot its id becomes `<extension>:<theme>`
(`ejemplo-lago:lago`), so it never clashes with the ones in the themes folder or in other
extensions. Up to 20 themes per extension.

### Backgrounds

The images in `temas/` and `fondos/` follow the same limits as a theme's image: PNG or JPEG, up
to 8 MB and 3840 × 2160 pixels. Axolot checks that the content really is an image, not just the
name.

### Texts in other languages

`locales/<language>.toml`, with the language code (`en`, `es-419`, `pt-BR`, `ja`…):

```toml
nombre = "Sunrise lake"
descripcion = "A color theme with its background, and a night background for Home."

[temas]
lago = "Sunrise lake"

[fondos]
noche = "Lake at night"
```

Everything is optional. Axolot looks for the app's language, then another one of the same
language (`es-MX` → `es-419`), then English and, if there's none, uses what the manifest says.
Other keys are ignored: an extension never changes the app's texts.

## Packaging

Compress **the contents** of the folder (or the whole folder: if everything is inside a single
folder, Axolot removes it) as a ZIP. You can keep the `.zip` extension or rename it to
`.axolot-ext`.

If you have Axolot's source code, this packages it and checks it exactly like the app does when
installing:

```text
cargo run -p chiaki-extensiones --example empaquetar -- docs/extensiones/ejemplo ejemplo.axolot-ext
```

### What the package can contain

| Path | What it is |
|---|---|
| `extension.toml` | The manifest (required). |
| `icono.png` | Icon for the list (PNG, up to 512 KB). |
| `*.txt`, `*.md`, `LICENSE`, `COPYING`, `NOTICE`, `README`, `AUTHORS` | Texts, at the root (up to 256 KB each). |
| `temas/*.toml`, `temas/*.png`, `temas/*.jpg` | Themes and their images. |
| `fondos/*.png`, `fondos/*.jpg` | Standalone backgrounds. |
| `locales/<language>.toml` | Texts in other languages (up to 40). |

Anything else and the package isn't installed: executables, libraries, scripts, other folders or
folders inside the folders. Also:

- File and folder names can only have unaccented letters, digits, `.`, `_` and `-`, up to 64
  characters, not starting with `.` or `-`.
- No paths that leave the folder (`..`, absolute paths, drives like `C:`), symbolic links,
  encrypted files or ZIP64.
- Up to 200 files, 64 MB for the package and 64 MB uncompressed. Each `.toml`, up to 64 KB.
- Texts must be UTF-8.
- What macOS and Windows add when compressing (`__MACOSX/`, `.DS_Store`, `Thumbs.db`,
  `desktop.ini`) is ignored.

If something doesn't fit, Axolot says which file and why (the log has more detail) and writes
nothing.

## What they don't do yet

- **Updating**: to install another version of the same extension, uninstall the old one first.
- **The capture card viewer** uses the default theme if the chosen one comes from an extension
  (it does use the ones from the themes folder).
- Code, events, network, a catalog and signatures come in the next phases
  ([EXTENSIONES.md](EXTENSIONES.md)).
