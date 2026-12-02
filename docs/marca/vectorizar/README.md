# vectorizar

Turns the flat mascot drawings in [`../mascota`](../mascota) into vectors:

- `build`: the app's mascot template, `crates/chiaki-ui/assets/mascota/ajolote.svg`. Its shapes
  carry color classes (`f-piel-alta`, `f-mando-a`…) that `crates/chiaki-ui/src/mascota.rs`
  replaces for each theme and axolotl color.
- `icon`: the app icon, `docs/marca/logo.svg`, and from it `docs/marca/axolot-1024.png`,
  `crates/chiaki-ui/assets/logo.png` (512 px) and the `.ico` files (256 to 16 px; up to 32 px
  they show only the head, so it can still be read in the taskbar).

```sh
cd docs/marca/vectorizar
cargo run --release -- colors ../mascota/icon.png       # the main colors of a drawing
cargo run --release -- build ../mascota ../../../crates/chiaki-ui/assets/mascota/ajolote.svg
cargo run --release -- icon ../mascota ../../..
```

It is not part of the Axolot workspace and has its own `Cargo.lock`. How it works (palette,
cleanup of soft edges, zones, tracing) is described at the top of [`src/main.rs`](src/main.rs).
Previews of each result go to `vectorizar` in the temporary folder.

`build` prints the viewBox of each pose. When a drawing changes, copy them into `Pose::caja` in
`crates/chiaki-ui/src/mascota.rs` and `crates/axolot-setup/src/marca.rs`, run the tests of both
crates and redraw the banners with `cargo run -p chiaki-ui --example marca`.

Dependencies: [vtracer](https://github.com/visioncortex/vtracer) and
[visioncortex](https://github.com/visioncortex/visioncortex) (MIT or Apache-2.0) for the tracing,
[resvg](https://github.com/linebender/resvg) (Apache-2.0 or MIT) for the previews and icons, and
[image](https://github.com/image-rs/image) (MIT or Apache-2.0).
