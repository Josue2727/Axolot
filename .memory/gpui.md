# Interface (gpui)

## Layout tests

- A layout bug can be reproduced without showing a window: use `#[gpui::test]`, then
  `cx.add_window_view(...)`. Tag elements with `.debug_selector(|| "name".into())`, which needs
  `use gpui::InteractiveElement as _`, and measure them with `vcx.debug_bounds("name")`.
- Example: the test `las_tarjetas_no_se_estiran` in `crates/chiaki-ui/src/pages/portada.rs`.

## Gotchas

- **Grids and `aspect_ratio`:** in a Taffy grid, an item that has both `aspect_ratio` and
  `w_full` sizes its row from the width of the *whole grid*, not from its column. The 16:9 clip
  cards were about 550 px tall, with an invisible click area under the picture. Fix: give the
  item an explicit height, computed from the column width.
- Clicks on a child that should not reach the card under it need `cx.stop_propagation()`.

## Capture mode (seeing the interface without showing it)

- Debug builds only, on Windows: `AXOLOT_CAPTURA=out.png` starts the app with made-up settings
  in a new temporary folder (no accounts, no consoles, no real `settings.ini`). The window is
  hidden, has no taskbar button, and sits off screen with a single pixel inside (DirectX doesn't
  draw a window that is fully off screen). When it has drawn, it writes `out.listo` and waits up
  to 20 s for an outside capturer (Windows.Graphics.Capture) to delete that file.
- `AXOLOT_CAPTURA_PANTALLA` picks the screen, `AXOLOT_CAPTURA_IDIOMA` the language and
  `AXOLOT_CAPTURA_FONDO` the Home background. The list of screens is at the top of
  `crates/chiaki-ui/src/captura_ui.rs`. Add a screen there when a feature needs a visual check.
- Run it only when the app isn't open and nobody is using the PC.
