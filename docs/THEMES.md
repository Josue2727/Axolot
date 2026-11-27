# Axolot themes

> Leer en español: [TEMAS.md](TEMAS.md).

Axolot comes with 15 color themes, and you can add your own or ones shared by the community
without building anything. A theme is a `.toml` text file with a name and some hex colors, plus
an optional background picture for Home.

The keys are in Spanish (`formato`, `nombre`, `autor`, `colores`…) because that's how the format
was born; the tables below explain each one.

## Where they go

In **Settings → Extras → Appearance → Themes folder**, the **Open** button opens the folder (and
creates it if needed). It's the `temas` folder inside Axolot's data:

- Installed or portable on Windows: `data\temas` next to `axolot.exe` (with the installer,
  `%LOCALAPPDATA%\Axolot\data\temas`).
- If that folder can't be written: `%APPDATA%\Axolot\temas`.
- Linux: `~/.local/share/axolot/temas`.

Copy the `.toml` there (and its picture, if it has one) and **restart Axolot**: themes are read
at startup. They show up at the end of the **Color theme** list, with their author's name.

## Making one

The easiest way is to start from an existing theme:

1. Pick the closest one in **Color theme**.
2. Press **Export** in **Export current theme** and save the file in the themes folder. The file
   name becomes its `id`.
3. Open it with any text editor (Notepad is fine), change `nombre`, `autor` and the colors, save
   it and restart Axolot.

Exporting is also how you share a theme: the file (and its picture) is all anyone needs.

## The format

```toml
# Axolot color theme.
formato = 1
id = "lago_amanecer"
nombre = "Lake at dawn"
autor = "Your name"
ajolote = "lavanda"
fondo = "lago_amanecer.png"

[colores]
bg = "#0B0D1A"
sidebar = "#070812"
surface = "#141729"
surface2 = "#1D2140"
accent = "#F08A5D"
accent_text = "#0B0D1A"
accent_soft = "#FFC9A8"
text_primary = "#F4F1FF"
text_secondary = "#ABA8C8"
text_disabled = "#615E80"
success = "#3DD68C"
warn = "#F0B35A"
danger = "#FF6161"
info = "#7DA7FF"
```

| Key | Required? | What it is |
|---|---|---|
| `formato` | Yes | Format version. Today it's `1`. A file with a higher number needs a newer Axolot. |
| `id` | Yes | Unique identifier: lowercase letters, digits, `_` and `-`, up to 32, starting with a letter or digit. It can't be a built-in theme's id (`vice`, `azulejo`…). |
| `nombre` | Yes | Name shown in the list. Up to 40 characters. |
| `autor` | No | Who made it. Up to 40 characters. |
| `ajolote` | No | Mascot color with this theme: `rosa` (pink, the default), `azul` (blue), `jade`, `lavanda` (lavender), `dorado` (golden) or `blanco` (white). |
| `fondo` | No | Home background picture, in the same folder as the `.toml` (see below). |
| `[colores]` | Yes | The colors, as `"#RRGGBB"`. |

### Colors

| Color | Required? | Where it shows |
|---|---|---|
| `bg` | Yes | Window background. |
| `sidebar` | Yes | Sidebar (usually a bit darker than `bg`). |
| `surface` | Yes | Cards and panels. |
| `surface2` | Yes | Fields, selected rows and hover highlights. |
| `accent` | Yes | Main buttons, the active section, switches that are on and the focus ring. |
| `accent_text` | Yes | Text and icons **on top of** `accent`. With a light accent, use dark text. |
| `accent_soft` | Yes | Accent details and icons on cards. |
| `text_primary` | Yes | Main text. |
| `text_secondary` | Yes | Secondary text and descriptions. |
| `text_disabled` | No | Text of things you can't use. If missing, it's `text_secondary` mixed with `bg`. |
| `success` | No | Ready, connected (`#3DD68C` if missing). |
| `warn` | No | Warnings and consoles in rest mode (`#F0B35A` if missing). |
| `danger` | No | Errors and dangerous actions (`#FF6161` if missing). |
| `info` | No | Information (`#7DA7FF` if missing). |

To keep things readable, Axolot checks its own themes against the
[WCAG 2](https://www.w3.org/TR/WCAG21/#contrast-minimum) contrast ratios, and we recommend the
same:

- `accent_text` on `accent`: 4.5:1 or more.
- `text_primary` on `bg` and on `surface`: 7:1 or more.
- `text_secondary` on `bg`: 4.5:1 or more.

A community theme with low contrast still loads, but the log notes it.

### Background picture

- It goes in the same folder as the `.toml`, and `fondo` is just the file name, with no folders.
- PNG or JPEG, up to 8 MB and 3840 × 2160 pixels (or the same number of pixels in another shape;
  no side over 8192).
- It shows behind Home, dimmed so text stays readable, when **Home background** is set to **Same
  as the theme** (the default). Themes without a picture use the usual Swoosh there.
- When you export a theme with a picture, the picture is copied next to the `.toml` with the same
  name.

## When something goes wrong

A broken file never breaks Axolot: it's skipped, and when the app opens a notice shows the file
name and the reason (the log has more detail, in English). The usual reasons:

- **Invalid TOML**: a missing quote or `=`. The notice says which line.
- **Missing `formato = 1`**, or another number.
- **The `id` is invalid or already taken**: use only lowercase letters, digits, `_` and `-`, and
  not another theme's id. If two files share an `id`, the first one in alphabetical order loads.
- **A color is missing or isn't `#RRGGBB`**.
- **Background not used** (not found, not PNG or JPEG, or too big): the theme still loads, without
  the picture.

Keys Axolot doesn't know are ignored, so extra data for other tools won't stop a theme from
loading. For notes, comments (`# …`) are better.

Up to 100 community themes are loaded, and each `.toml` can be up to 64 KB.
