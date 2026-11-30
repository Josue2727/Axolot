# Axolot extensions: a guide for authors

> Leer en español: [EXTENSIONES-GUIA.md](EXTENSIONES-GUIA.md).

An extension is a package (a ZIP file) that adds things to Axolot. It can bring:

- **Color themes**, in the same format as the ones in the themes folder ([THEMES.md](THEMES.md)),
  with their background image if you want.
- Standalone **Home backgrounds**, listed under **Home background** next to the ones Axolot ships.
- **Translations of its own texts** (its name, its description and the names of its themes,
  backgrounds and options). They can't change any text of the app.
- **Code** (since phase 2): a WebAssembly component that hears about what happens (sessions,
  consoles, recording) and can show notifications, keep its own data and have options. Since
  phase 3 it can also add commands to the stream menu and show values on the HUD. See
  [Extensions with code](#extensions-with-code).

No extension can read your accounts, keys, codes or the app's settings, read your files, use the
network or control the console. The ones that only bring themes, backgrounds and texts don't run
anything: Axolot copies their files into their own folder and reads from there. The ones with code
run it isolated, with time and memory limits, and only with what you accepted when installing
them. The full design, with what comes next (a signed catalog, network), is in
[EXTENSIONES.md](EXTENSIONES.md) (Spanish).

## Installing, turning off and removing

In **Settings → Extensions**:

- **Install from file…** opens the file picker. Axolot reads the whole package and checks it
  before writing anything; if it's fine, it shows what it brings and what it will be able to do,
  with the **Not verified** notice (there is no catalog yet: only install what comes from someone
  you trust). With **Install**, its themes and backgrounds show up in **Appearance** right away.
- Each extension has a switch to **turn it off** without removing it, and an **Uninstall**
  button. If you were using one of its themes or backgrounds, the default one comes back (and if
  you turn it on again, yours does). Uninstalling also deletes the data it saved.
- If the extension has **options**, they're below, on its card.
- **Updating**: install the file of a newer version of the same extension (the same `id`). The
  dialog says from which version to which, marks with **New** what it asks for that it didn't
  before, and warns if the author changed. Its data, its options and whether it was on or off are
  kept. A version that is the same as or older than the installed one isn't installed.
- **Open folder** opens the extensions folder (`extensiones` in Axolot's data, next to `temas`).

The state of each one:

| State | What it means |
|---|---|
| **On** | Loaded: its themes and backgrounds are in Appearance. |
| **Off** | Installed but turned off. |
| **Incompatible** | It asks for something this version of Axolot doesn't have (another app version, a newer format, code for another version of the world). The reason is shown. |
| **Damaged** | Something is missing or changed since it was installed. The file is shown. Uninstall it and install it again. |

The ones with code also have a second state: **Starting…**, **Running**, **Didn't start** (its
code isn't valid for this version, or it changed) or **Stopped** (it failed or took too long and
turned itself off; it says why, and you can turn it on again).

Don't copy extensions into the folder by hand: when installing, Axolot records the size and CRC
of every file, and a folder that wasn't installed from the app (or that changed afterwards) shows
as **Damaged** and isn't loaded.

### Safe mode

If an extension keeps Axolot from opening, start it without extensions:

```text
axolot --no-extensions
```

(`--sin-extensiones` works too.) None is loaded, nor its code, but they're listed in Settings →
Extensions so you can remove the one causing trouble.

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
| `capacidades` | Yes | What it asks for: `"temas"` (themes), `"fondos"` (backgrounds) and, with code, the ones in [Extensions with code](#capabilities). A capability this version doesn't know makes it **Incompatible**. |
| `mundo` | With code | Which version of the WIT world its code is for: `"axolot:extension@0.2.0"` (or `@0.1.0`, the phase 2 one, which still works). |
| `[[fondos]]` | No | The standalone backgrounds, one block each (up to 20). |
| `[[ajustes]]` | No | Its options, one block each (up to 20). See [Options](#options). |
| `[[comandos]]` | No | Its stream menu commands, one block each (up to 8). See [Stream menu commands](#stream-menu-commands). |
| `[[widgets]]` | No | Its HUD widgets, one block each (up to 4). See [HUD widgets](#hud-widgets). |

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

The options of an extension with code go in `[ajustes]`: the name under its key, the description
under `"<key>.descripcion"` and the name of each choice of a list under `"<key>.<id>"` (in quotes,
because of the dot):

```toml
[ajustes]
avisar = "Notify every few clips"
"resumen.descripcion" = "How long it lasted and how many clips you saved."
"idioma.es" = "Spanish"
```

The names of its commands go in `[comandos]` (under their `id`) and the names of its widgets in
`[widgets]` (under their `id`; the unit of a number or a bar under `"<id>.unidad"`):

```toml
[comandos]
reiniciar = "Count from zero"

[widgets]
clips = "Clips"
"meta.unidad" = "clips"
```

## Extensions with code

An extension can bring a **WebAssembly component** (`extension.wasm`) made for Axolot's WIT world,
[`crates/extension-sdk/wit/extension.wit`](../crates/extension-sdk/wit/extension.wit) (version
0.2). The code hears about what happens and can answer with what it asked for in `capacidades`,
nothing else. There's a complete example in
[`docs/extensiones/ejemplo-codigo`](extensiones/ejemplo-codigo): it counts the clips of each
session, shows them on the HUD, lets you know every so many, tells you at the end how long you
played and adds **Count from zero** to the stream menu.

Extensions made for version 0.1 (the phase 2 one,
[`wit/v0.1/extension.wit`](../crates/extension-sdk/wit/v0.1/extension.wit), which won't change
anymore) keep working the same: Axolot gives them the version their `mundo` says. Only 0.2 has
the menu and the HUD.

### Capabilities

| Capability | What it can do | What it gets |
|---|---|---|
| `eventos.sesion` | Know when a stream starts and ends. | The type of console (`ps5`, `ps4`, `xbox`), its nickname, the game (if known) and, at the end, how many seconds it lasted. |
| `eventos.consola` | Know when a console on the network turns on, goes into rest mode or stops answering. | The type, the name it announces and the state. |
| `eventos.grabacion` | Know when a recording starts or stops and when a clip is saved. | The clip's file name (without the folder), its length and the game. |
| `notificar` | Show notifications in Axolot. | Up to 5 a minute; the title is cut at 80 characters and the text at 300. |
| `almacen` | Keep its own data between sessions. | Up to 1 MiB, 256 keys and 64 KiB per value. Kept when it's updated and deleted when it's uninstalled. |
| `ajustes` | Have options the user changes on its card. | It can only read the values; it hears when they change. |
| `menu.stream` | Add its commands (`[[comandos]]`) to the stream's quick menu. World 0.2. | Which one the user picked. It can change the text on the right of each row and gray it out. |
| `hud` | Show its widgets (`[[widgets]]`) on the stream HUD. World 0.2. | Nothing: it only sets their values, and Axolot draws them. |

It can always write to Axolot's log (with its `id` in front; up to 30 lines a minute of 500
characters). It never gets the console's address, its MAC, any key or code, or the app's
settings.

What the WIT doesn't have doesn't exist for the extension: there's no WASI (no files, network,
clock, processes or environment variables) and no way to send buttons to the console. Axolot
checks the component when installing it and rejects the package if it imports something that isn't
in the world, uses an interface without asking for its capability, or is for another version of
the world.

### Options

Each `[[ajustes]]` declares an option that shows on the extension's card:

```toml
[[ajustes]]
clave = "cada"
tipo = "numero"
nombre = "Every how many clips"
descripcion = "You're told when the session reaches a multiple of this number."
min = 1
max = 50
defecto = 5
```

| Key | Required? | What it is |
|---|---|---|
| `clave` | Yes | How the code reads it: `a-z`, `0-9`, `.`, `_` and `-`, up to 64. |
| `tipo` | Yes | `interruptor` (switch), `numero` (number), `lista` (list) or `texto` (text). |
| `nombre` | Yes | What's shown. Up to 40 characters. |
| `descripcion` | No | One line below it. Up to 300 characters. |
| `defecto` | No | The default value: `true`/`false`, a number, the `id` of a choice or a text. |
| `min`, `max`, `paso` | No | For `numero` (0, 100 and 1 by default). |
| `opciones` | With `lista` | `[{ id = "es", nombre = "Español" }, …]`, up to 20. |
| `max` | No | For `texto`: how many characters (1 to 200; 200 if missing). |

The code reads the value as text (`"true"`, `"5"`, `"es"`…). It needs the `ajustes` capability.

### Stream menu commands

Each `[[comandos]]` adds a row to the stream's quick menu (H, the ⚙ button or Select + RB on the
controller). The rows of each extension go together, after **Clips and live**, under the title
**Extension · <its name>**, so they're never mistaken for Axolot's. When one is picked, the code
gets `al-comando` with its `id`; the menu stays open so you see the new value.

```toml
[[comandos]]
id = "reiniciar"
nombre = "Count from zero"
icono = "recargar"
```

| Key | Required? | What it is |
|---|---|---|
| `id` | Yes | What the code gets (the rules of a theme's `id`, up to 32). |
| `nombre` | Yes | The row's text. Up to 40 characters. |
| `icono` | No | One of Axolot's icons (see below); `comando` if missing. |

From the code (`extension_sdk::menu`):

- `poner_valor(comando, valor)`: the gray text on the right of the row (up to 24 characters; empty
  to remove it).
- `activar(comando, activo)`: grayed out (`false`), the row can be selected but not used. When
  loaded, all of them can be used.

If the extension isn't running (starting, stopped), its rows are grayed out with the reason. An
`id` it didn't declare is ignored.

### HUD widgets

Each `[[widgets]]` is a value on the stream HUD, in its own row below the statistics, with an
accent-colored border. The widget isn't shown until the code gives it a value.

```toml
[[widgets]]
id = "meta"
tipo = "barra"
nombre = "Goal"
icono = "estrella"
min = 0
max = 10
unidad = "clips"
```

| Key | Required? | What it is |
|---|---|---|
| `id` | Yes | How the code names it (the rules of a theme's `id`, up to 32). |
| `tipo` | Yes | `texto` (text), `numero` (number) or `barra` (a number with a bar that fills from `min` to `max`). |
| `nombre` | Yes | What's shown on the left. Up to 24 characters. |
| `icono` | No | One of Axolot's icons. No icon if missing. |
| `decimales` | No | For `numero` and `barra`: 0 to 3 (0 if missing). |
| `unidad` | No | For `numero` and `barra`: what goes after the number (`clips`, `%`…), up to 8 characters. |
| `min`, `max` | No | For `barra` (0 and 100 if missing; `min` below `max`, up to a billion). |

From the code (`extension_sdk::hud`):

- `poner_texto(widget, texto)`: the value of a `texto` (up to 32 characters).
- `poner_numero(widget, valor)`: the value of a `numero` or a `barra` (on a bar it stays between
  `min` and `max`; `NaN` and infinity are ignored).
- `ocultar(widget)`: hides it until the next value.

An `id` it didn't declare or a value of the other type is ignored. The HUD reads the values again
at most 4 times a second: if they change faster, you see the last one.

The icons are always Axolot's (an extension doesn't bring images for this): `comando`, `estrella`,
`reloj`, `idea`, `pulso`, `grafica`, `marcador`, `clip`, `pelicula`, `grabar`, `mando`, `recargar`,
`destellos`, `sol`, `luna`, `mas`, `listo`, `info`, `editar` and `usuarios`. Texts that come from
the code are cut and lose control characters and the ones that change the text's direction.

### Limits

| What | Limit | If it goes over |
|---|---|---|
| Each event | 100 ms | It's cut. With 3 cuts in 10 minutes it's turned off. |
| `iniciar`, each option change and each command | 1 s | The same. |
| Commands per extension | 8 | The package isn't installed. |
| Widgets per extension | 4 | The package isn't installed. |
| Extension rows in the stream menu, all together | 16 | The extra ones aren't shown (in the order of the extensions list). |
| Widgets on the HUD, all together | 8 | The same. |
| Text on the right of a command | 24 characters | It's cut. |
| Text of a widget | 32 characters | It's cut. |
| HUD reads | 4 times a second | The last value is shown. |
| Memory | 32 MiB | It fails: it's turned off. |
| Stack | 512 KiB | It fails: it's turned off. |
| `extension.wasm` | 8 MB | The package isn't installed. |
| Waiting events | 64 | The oldest ones are dropped (the log counts them). |

If the code fails (a `panic`, an `unreachable`, it runs out of memory or stack), Axolot turns it
off right away, saves what it had in its store and shows a notice; the other extensions keep
going. It stays off the next time too, until you turn it on again. No extension can slow the
stream down: they run on their own thread, with low priority. Picking one of its commands doesn't
wait for it to finish, and if it stops in the middle of a stream, its widgets disappear and its
commands are grayed out; the stream goes on.

Threads, shared memory, `memory64`, GC, exceptions and the component model's async functions
aren't allowed either.

### Making it in Rust

The SDK is [`crates/extension-sdk`](../crates/extension-sdk) (license `MIT OR Apache-2.0`, like
the WIT and the example: your extension can have any license you want). An extension is a type
that implements `Extension` (all its functions are optional):

```rust
use extension_sdk::{avisos, Evento, Extension};

struct Hello;

impl Extension for Hello {
    fn al_evento(e: Evento) {
        if let Evento::ClipGuardado(clip) = e {
            avisos::notificar("Clip saved", &clip.archivo);
        }
    }
}

extension_sdk::exportar!(Hello);
```

With a command and a widget (declared in `extension.toml`, with `menu.stream` and `hud`):

```rust
use extension_sdk::{hud, menu, Evento, Extension};

struct Marks;

impl Extension for Marks {
    fn iniciar() {
        menu::activar("borrar", false);
    }

    fn al_evento(e: Evento) {
        if let Evento::ClipGuardado(_) = e {
            hud::poner_numero("clips", 1.0);
            menu::activar("borrar", true);
        }
    }

    fn al_comando(comando: String) {
        if comando == "borrar" {
            hud::ocultar("clips");
            menu::activar("borrar", false);
        }
    }
}

extension_sdk::exportar!(Marks);
```

To build it (with stable Rust and [`wasm-tools`](https://github.com/bytecodealliance/wasm-tools)):

```text
rustup target add wasm32-unknown-unknown
cargo install wasm-tools
cd docs/extensiones/ejemplo-codigo
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/contador_de_clips.wasm -o paquete/extension.wasm
cargo run -p chiaki-extensiones --example empaquetar -- docs/extensiones/ejemplo-codigo/paquete contador.axolot-ext
```

It's `wasm32-unknown-unknown`, not `wasm32-wasip2`: Axolot doesn't give WASI, and a component that
imports it is rejected. Another language works if it generates a component for the same WIT (for
example, with [wit-bindgen](https://github.com/bytecodealliance/wit-bindgen)).

The package carries the component, never code already compiled for the machine (`.cwasm`): Axolot
compiles it the first time and keeps it in its own cache, signed with a key of this PC, so it only
loads what it compiled itself.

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
| `extension.wasm` | The code: a WebAssembly component (up to 8 MB, at the root). It needs `mundo` in the manifest. |

Anything else and the package isn't installed: executables, libraries, scripts, already compiled
code (`.cwasm`), other `.wasm` files, other folders or folders inside the folders. Also:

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

- **Going back to an older version**: when updating, the old version is deleted.
- **The capture card viewer** uses the default theme if the chosen one comes from an extension
  (it does use the ones from the themes folder), and its sessions and clips don't reach
  extensions with code yet.
- **The capture card viewer** doesn't show extension commands or widgets either: only the Remote
  Play stream does.
- Network, a catalog and signatures come in the next phases ([EXTENSIONES.md](EXTENSIONES.md)).
