"""Mascota de Axolot (ajolote con mando, fondo transparente): mascota-1024.png y assets/ps5.png (512).

Uso: python -I docs/marca/mascota.py
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import diseno
from rutas import ASSETS, kb, marca, proyecto, sesion


def main():
    pc = sesion()
    try:
        pc.nuevo(1024, 1024)
        diseno.mascota(pc, 512, 494, 0.95)
        pc.guardar(proyecto("mascota.pcraft"))
        pc.guardar(marca("mascota-1024.png"))
        pc.cerrar_doc()
        pc.abrir(marca("mascota-1024.png"))
        pc.run("image.imageSize", width=512, height=512, resample="bicubicSharper")
        # El nombre viene del prototipo de la interfaz; el código lo usa como imagen de portada.
        pc.guardar(os.path.join(ASSETS, "ps5.png"))
        pc.cerrar_doc()
    finally:
        pc.close()
    for r in (marca("mascota-1024.png"), os.path.join(ASSETS, "ps5.png")):
        print(f"{r}  {kb(r)} KB")


if __name__ == "__main__":
    main()
