"""Fondos de la app (assets/fondos/*.png, 1920 × 1080, ≤ 600 KB) y assets/bg-swoosh.png (1672 × 941).

Si un PNG pasa del límite se reduce a color indexado (difusión) con cada vez menos colores.
Uso: python -I docs/marca/fondos.py [atardecer xochimilco neon olas pantano baldosa swoosh]
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import escenas
from rutas import ASSETS, FONDOS, kb, proyecto, sesion

LIMITE = 600 * 1024
ESCENAS = {
    "atardecer": escenas.atardecer,
    "xochimilco": escenas.xochimilco,
    "neon": escenas.neon,
    "olas": escenas.olas,
    "pantano": escenas.pantano,
    "baldosa": escenas.baldosa,
}


def exportar(pc, ruta, limite=LIMITE):
    """Guarda el PNG; si pesa demasiado, prueba con paletas indexadas cada vez más cortas."""
    pc.guardar(ruta)
    if os.path.getsize(ruta) <= limite:
        return "color verdadero"
    for colores in (256, 224, 192, 160, 128):
        pc.run("image.mode.indexedColor", palette="selective", colors=colores, forced="none", transparency=False,
               dither="diffusion", amount=60)
        pc.guardar(ruta)
        if os.path.getsize(ruta) <= limite:
            return f"indexado {colores} colores"
        pc.run("edit.undo")
    raise RuntimeError(f"{ruta} sigue pesando {kb(ruta)} KB")


def main(nombres):
    pc = sesion()
    hechos = []
    try:
        for nombre in nombres:
            if nombre == "swoosh":
                pc.nuevo(1672, 941)
                escenas.swoosh(pc)
                pc.guardar(proyecto("bg-swoosh.pcraft"))
                ruta = os.path.join(ASSETS, "bg-swoosh.png")
                modo = exportar(pc, ruta)
            else:
                pc.nuevo(escenas.W, escenas.H, "#0D0A1F")
                ESCENAS[nombre](pc)
                pc.guardar(proyecto(f"fondo-{nombre}.pcraft"))
                ruta = os.path.join(FONDOS, f"{nombre}.png")
                modo = exportar(pc, ruta)
            pc.cerrar_doc()
            hechos.append((ruta, modo))
            print(f"{ruta}  {kb(ruta)} KB  ({modo})", flush=True)
    finally:
        pc.close()
    return hechos


if __name__ == "__main__":
    main(sys.argv[1:] or list(ESCENAS) + ["swoosh"])
