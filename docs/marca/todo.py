"""Rebuilds the brand images that are generated, in this order:

  vectorizar build → crates/chiaki-ui/assets/mascota/ajolote.svg (the app's themed mascot)
  vectorizar icon  → docs/marca/logo.svg, axolot-1024.png, axolot.ico, assets/logo.png, assets/logo.ico
  fondos.py        → assets/fondos/{atardecer,xochimilco,neon,olas,pantano,baldosa}.png, assets/bg-swoosh.png

vectorizar (docs/marca/vectorizar, Rust) traces the drawings in docs/marca/mascota; see its
README. The rest of the brand is SVG drawn with resvg from Rust: banner.svg and ia.svg, which embed
ajolote.svg, and steam-*.svg, which embed logo.svg over the sunset. Their PNGs (banner, AI notice,
mascota-1024.png, cabeza-1024.png and assets/steam/*.png) come from
`cargo run -p chiaki-ui --example marca`; run it after this script.

The editable projects of the PhotoCraft scripts go to ../axolot-marca (or $AXOLOT_MARCA).
Usage: python -I docs/marca/todo.py
"""
import os
import subprocess
import sys

sys.dont_write_bytecode = True
MARCA = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, MARCA)

import fondos

REPO = os.path.dirname(os.path.dirname(MARCA))


def vectorizar(*args):
    manifiesto = os.path.join(MARCA, "vectorizar", "Cargo.toml")
    subprocess.run(["cargo", "run", "--release", "--locked", "--manifest-path", manifiesto, "--", *args],
                   check=True)


if __name__ == "__main__":
    mascota = os.path.join(MARCA, "mascota")
    vectorizar("build", mascota, os.path.join(REPO, "crates", "chiaki-ui", "assets", "mascota", "ajolote.svg"))
    vectorizar("icon", mascota, REPO)
    fondos.main(list(fondos.ESCENAS) + ["swoosh"])
