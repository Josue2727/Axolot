"""Imágenes de la biblioteca de Steam para «Agregar a Steam» (Ajustes → Sistema → Steam).

  assets/steam/portada.png    600 × 900   vertical   (<id>p.png)
  assets/steam/capsula.png    920 × 430   horizontal (<id>.png)
  assets/steam/cabecera.png  1920 × 620   cabecera, sin texto (<id>_hero.png)
  assets/steam/logo.png      1280 × 400   transparente, va encima de la cabecera (<id>_logo.png)

El icono es assets/logo.png. Tamaños de Valve:
https://partner.steamgames.com/doc/store/assets/libraryassets

Uso: python -I docs/marca/steam.py
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import diseno as d
from rutas import ASSETS, FONDOS, kb, marca, sesion

SALIDA = os.path.join(ASSETS, "steam")
FONDO = os.path.join(FONDOS, "atardecer.png")  # 1920 × 1080: sol a la derecha, cielo oscuro a la izquierda
LOGO = marca("axolot-1024.png")


def recorte(pc, x, y, w, h, ancho, alto):
    """Abre el atardecer y deja la zona (x, y, w, h) escalada a ancho × alto."""
    pc.abrir(FONDO)
    pc.run("image.crop", x=x, y=y, width=w, height=h, targetWidth=ancho, targetHeight=alto)


def poner_logo(pc, cx, cy, lado):
    pc.call("doc.place", {"path": LOGO, "scale": round(lado / 1024 * 100, 3), "center": [cx, cy], "smartObject": False})


def wordmark(pc, x, base, tam, centro=None):
    """El wordmark con la línea base en `base`; centrado en `centro` si se da."""
    t = d.wordmark(pc, x, base, tam)
    if centro is not None:
        w = d.ancho_texto(pc, t)
        pc.run("layer.translate", layer=t, dx=round(centro - w / 2 - x), dy=0)
    return t


def guardar(pc, nombre):
    ruta = os.path.join(SALIDA, nombre)
    pc.guardar(ruta)
    pc.cerrar_doc()
    return ruta


def main():
    os.makedirs(SALIDA, exist_ok=True)
    pc = sesion()
    rutas = []
    try:
        # Cabecera: el sol y el horizonte, sin texto (Steam pone el logo encima, abajo a la izquierda).
        recorte(pc, 0, 290, 1920, 620, 1920, 620)
        rutas.append(guardar(pc, "cabecera.png"))

        # Horizontal: logo y nombre en el cielo oscuro de la izquierda, el sol a la derecha.
        recorte(pc, 0, 150, 1920, 897, 920, 430)
        poner_logo(pc, 150, 215, 210)
        wordmark(pc, 272, 252, 112)
        rutas.append(guardar(pc, "capsula.png"))

        # Vertical: logo arriba, el sol y la caseta en medio, el nombre en la arena.
        recorte(pc, 1000, 0, 720, 1080, 600, 900)
        poner_logo(pc, 300, 190, 270)
        wordmark(pc, 0, 830, 120, centro=300)
        rutas.append(guardar(pc, "portada.png"))

        # Logo transparente.
        pc.nuevo(1280, 400)
        poner_logo(pc, 200, 200, 330)
        wordmark(pc, 390, 268, 230)
        rutas.append(guardar(pc, "logo.png"))
    finally:
        pc.close()
    for r in rutas:
        print(f"{r}  {kb(r)} KB")


if __name__ == "__main__":
    main()
