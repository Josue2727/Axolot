# Configure controls

*[Español](CONTROLES.md)*

In **Settings › Controls › Configure controls…** you choose which button, stick or trigger of
your controller (or which key) gives each console button. Changes are saved right away.

## Using it

1. At the top, under **Device**, pick the keyboard or one of the connected controllers. Two
   identical ones get a number.
2. Click a part of the drawing or pick a row in the list. A 5-second countdown starts.
3. Press what you want to use:
   - **Controller button or trigger**: assigned when you release it.
   - **Controller stick**: push it to one side for a direction, or pick the whole stick (in
     the drawing) and move it to swap it with the other one.
   - **Key**: assigned when you press it. For sticks, the keyboard asks for the four
     directions in a row.
4. If something else already used it, you are asked: **Swap** (the other one gets what this
   one had), **Use it only here** (the other one is left unassigned) or **Cancel**.

To **remove** an assignment: right-click, **Del** or the row's **×**.

To **cancel** while waiting: **Esc** or a click outside. With a controller, let the time run
out (whatever you press on the controller gets assigned).

### With the keyboard or a controller

| | Keyboard | Controller |
|---|---|---|
| Move | ↑ ↓, Tab, Shift + Tab | D-pad or left stick |
| Assign or pick | Enter or Space | ✕ (A on an Xbox controller) |
| Remove | Del or Backspace | — |
| Lower or raise a value | ← → | D-pad ← → |
| Usual value (dead zone, range) | Enter | ✕ |
| Leave | Esc | **Hold ○** (B on an Xbox controller) for a moment |

Holding ○ while a question is open only closes the question. Tapping ○ without holding it does
not leave, so you can try it in the live view.

## Live view

While the screen is open, what you press lights up in the drawing and in the list. On the
sticks, the grey dot is where the stick is, the colored one is what the console would get, and
the ring marks the dead zone. **Test vibration** rumbles the selected controller.

## Sticks

- **Dead zone**: what is ignored around the center (0–100 %). Unless you change it, the general
  one from Settings › Controls is used.
- **Range**: below 100 % the maximum comes sooner; above, it is softer (50–150 %).
- **Invert up and down**.

## Profiles

A profile stores a mapping under a name, to switch quickly between several. There are keyboard
profiles and controller profiles, and each one can be loaded on any controller.

- **New**: saves the current mapping under another name.
- **Save**: updates the selected profile (it says "unsaved changes" when you touched it).
- **Delete**: asks first; the current mapping stays as it is.
- **Reset**: goes back to that device's factory mapping (asks first).

## When it applies

- **Controller**: right away, also with a stream open.
- **Keyboard**: on the next stream (an open one keeps the previous keys).
- A controller's mapping applies to every controller of the same model.

## Related settings (Settings › Controls)

- **Buttons by position**: face buttons follow where they are (bottom = ✕), not the printed
  letter. Only matters on controllers with A on the right. Applies right away.
- **Background controller input**: keeps sending the controller to the console while the window
  is behind another one.
- **Reset mapping**: removes the custom mapping of every controller (the keyboard stays).

## For developers

- UI-free logic: `crates/chiaki-input/src/asignacion.rs` (1:1 mapping, conflicts, sticks,
  capture). INI read/write: `crates/chiaki-settings/src/asignacion_ajustes.rs`. Screen:
  `crates/chiaki-ui/src/pages/settings/asignacion/`.
- In `settings.ini`:
  - `keymap/<button>`: the keyboard, as always (Qt key names; empty = no key). Only what changes
    is written, so mappings from older versions are read as they are.
  - `asignacion_mandos/<vid-pid>/<target>`: one controller model. Values: `b.cross`, `t.l2`,
    `a.lx+`, `a.ry-` or empty (unassigned); plus `zona_izq`, `zona_der`, `rango_izq`,
    `rango_der` and `perfil`. Without that group, the controller works as from the factory.
  - `perfiles_entrada/<n>/…`: the profiles (`nombre`, `tipo` = `teclado` or `mando`, and the
    same pairs).
  - `asignacion/perfil_teclado`: the last keyboard profile.
- The dead zone is radial per stick (it used to be applied per axis).
- **Buttons by position** uses the button labels from SDL3 (`SDL_GetGamepadButtonLabel`) when
  the library has it; otherwise buttons go by position.
- The drawing (`crates/chiaki-ui/assets/mandos/mandos.svg`) is an SVG template with per-role
  classes (`f-cuerpo`, `s-borde`, …) painted with theme colors: `surface`, `surface2`, `sidebar`,
  `text_secondary`, `text_disabled`, `accent_soft`, and `warn` for the dead zone.
- The way it works (clickable drawing, timed wait, profiles) is inspired by the input settings
  of emulators such as yuzu and Ryujinx; the drawing and the code are our own.
