"""Marca de la barra lateral: la cabeza del ajolote sola, sin baldosa, con borde claro y halo rosa.

El logo completo (baldosa con atardecer) se pierde a 36 px sobre la barra oscura; esta versión se
lee a 64 × 40. Salidas: docs/marca/cabeza-1024.png (1024 × 640) y assets/cabeza.png (128 × 80, el
doble de lo que se pinta: gpui reduce sin mipmaps, así que no conviene una imagen mucho mayor).
Uso: python -I docs/marca/cabeza.py
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import diseno
from rutas import ASSETS, kb, marca, proyecto, sesion

ANCHO, ALTO = 1024, 640
# Cabeza con branquias: x ±540, y −400…232 (unidades de diseno.cabeza); con margen para el halo.
S = 0.84
CX, CY = ANCHO / 2, 390


def main():
    pc = sesion()
    try:
        pc.nuevo(ANCHO, ALTO)
        antes = diseno.capas_superiores(pc)
        diseno.cabeza(pc, CX, CY, S)
        grupo = diseno.agrupar(pc, antes, "cabeza")
        diseno.pegatina(pc, grupo, S)
        pc.guardar(proyecto("cabeza.pcraft"))
        pc.guardar(marca("cabeza-1024.png"))
        pc.cerrar_doc()
        pc.abrir(marca("cabeza-1024.png"))
        pc.run("image.imageSize", width=128, height=80, resample="bicubicSharper")
        pc.guardar(os.path.join(ASSETS, "cabeza.png"))
        pc.cerrar_doc()
    finally:
        pc.close()
    for r in (marca("cabeza-1024.png"), os.path.join(ASSETS, "cabeza.png")):
        print(f"{r}  {kb(r)} KB")


if __name__ == "__main__":
    main()
