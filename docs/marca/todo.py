"""Regenera las imágenes de marca que todavía son raster: el logo con sus íconos y los fondos.

  logo.py     → docs/marca/axolot-1024.png, assets/logo.png, assets/logo.ico, docs/marca/axolot.ico
  fondos.py   → assets/fondos/{atardecer,xochimilco,neon,olas,pantano,baldosa}.png, assets/bg-swoosh.png
  steam.py    → assets/steam/*.png (se corre aparte, después: usa el atardecer y el logo)

El resto de la marca es SVG y se dibuja con resvg desde Rust: el ajolote de la app
(crates/chiaki-ui/assets/mascota/ajolote.svg), banner.svg e ia.svg. Sus PNG (banner, aviso de IA,
mascota-1024.png y cabeza-1024.png) salen de `cargo run -p chiaki-ui --example marca`.

Los proyectos editables de estos scripts quedan en ../axolot-marca (o en $AXOLOT_MARCA).
Uso: python -I docs/marca/todo.py
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import fondos
import logo

if __name__ == "__main__":
    logo.main()
    fondos.main(list(fondos.ESCENAS) + ["swoosh"])
