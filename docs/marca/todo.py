"""Regenera toda la marca de Axolot con PhotoCraft.

  logo.py     → docs/marca/axolot-1024.png, assets/logo.png, assets/logo.ico, docs/marca/axolot.ico
  mascota.py  → docs/marca/mascota-1024.png, assets/ps5.png
  cabeza.py   → docs/marca/cabeza-1024.png, assets/cabeza.png (marca de la barra lateral)
  banner.py   → docs/marca/banner-1280x640.png, docs/marca/banner-es-1280x640.png
  ia.py       → docs/marca/ia-en-1280x320.png, docs/marca/ia-es-1280x320.png
  fondos.py   → assets/fondos/{atardecer,xochimilco,neon,olas,pantano,baldosa}.png, assets/bg-swoosh.png

Los proyectos .pcraft quedan en ../axolot-marca (o en $AXOLOT_MARCA).
Uso: python -I docs/marca/todo.py
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import banner
import cabeza
import fondos
import ia
import logo
import mascota

if __name__ == "__main__":
    logo.main()
    mascota.main()
    cabeza.main()
    banner.main()
    ia.main()
    fondos.main(list(fondos.ESCENAS) + ["swoosh"])
