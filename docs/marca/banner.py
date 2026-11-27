"""Banners de 1280 × 640 (vista previa social de GitHub y cabecera del README), en inglés y en español.

Uso: python -I docs/marca/banner.py
"""
import os
import random
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import diseno as d
from paleta import (AMARILLO, CIELO_1, CIELO_2, CIELO_3, NARANJA, NOCHE, NOCHE_PROFUNDA, ROSA, SILUETA, TEXTO,
                    TEXTO_2)
from rutas import kb, marca, proyecto, sesion

TEXTOS = {
    "en": ("PS5 & PS4 Remote Play, written in Rust",
           "capture card  ·  clips  ·  live streaming  ·  Discord",
           "Windows  ·  open source"),
    "es": ("Remote Play de PS5 y PS4, hecho en Rust",
           "capturadora  ·  clips  ·  transmisiones en vivo  ·  Discord",
           "Windows  ·  código abierto"),
}

W, H = 1280, 640
HORIZONTE = 486
SOL = (318, 410)


def escena(pc):
    """Cielo nocturno que se enciende alrededor del sol (a la izquierda) y mar."""
    fondo = d.forma(pc, d.rect(0, 0, W, H), d.degradado([[0, CIELO_3], [0.24, CIELO_2], [0.55, CIELO_1],
                                                         [1, NOCHE_PROFUNDA]]), "cielo")
    # Resplandor cálido alrededor del sol, que deja oscura la zona del texto.
    d.luz(pc, d.elipse((SOL[0], HORIZONTE - 30), 520, 330), "#FF4F7A", 120, 0.55, "Screen", nombre="resplandor")
    d.luz(pc, d.elipse((SOL[0], HORIZONTE - 10), 330, 170), NARANJA, 80, 0.5, "Screen", nombre="resplandor")
    d.estrellas(pc, (560, 18, 700, 250), 46, 3, rmax=2.3)
    d.estrellas(pc, (20, 18, 520, 120), 14, 4, rmax=2.0)
    for x, y, r in ((1180, 70, 11), (690, 52, 7), (1010, 150, 6), (120, 64, 8)):
        c = d.forma(pc, d.destello((x, y), r), "#FFF1D6", "destello")
        d.recortar(pc, c)
    # Sol con franjas.
    d.luz(pc, d.circulo(SOL, 250), "#FF7A7A", 60, 0.45, nombre="halo")
    sol = d.forma(pc, d.sol_franjas(SOL, 186, -0.5, 8), d.degradado([[0, "#FF5E8A"], [0.5, NARANJA],
                                                                      [1, "#FFE9A3"]]), "sol")
    d.recortar(pc, sol)
    # Nubes finas.
    for (x0, x1, y, r0, r1, o) in ((40, 300, 300, 2.5, 7, 0.75), (430, 640, 262, 6, 2, 0.6), (90, 230, 352, 2, 5, 0.6),
                                   (470, 600, 380, 4, 1.5, 0.5)):
        n = d.forma(pc, d.capsula((x0, y), r0, (x1, y), r1), "#8A2F95", "nube")
        d.recortar(pc, n)
        d.props(pc, n, opacity=o)
    # Isla lejana con palmeras a la derecha, a contraluz suave.
    isla = d.forma(pc, d.suave([(930, HORIZONTE + 2), (990, HORIZONTE - 10), (1080, HORIZONTE - 16),
                                (1170, HORIZONTE - 9), (1240, HORIZONTE + 2), (1080, HORIZONTE + 6)]), "#2A1550", "isla")
    d.recortar(pc, isla)
    for i, (x, h, inc) in enumerate(((1040, 70, 0.12), (1075, 86, -0.05), (1150, 62, -0.18))):
        d.palmera(pc, (x, HORIZONTE - 8), h, inc, 0.32, "#2A1550", semilla=20 + i, hojas=7, recorte=True, grosor=11)
    # Mar.
    d.forma(pc, d.rect(0, HORIZONTE, W, H - HORIZONTE),
            d.degradado([[0, NOCHE_PROFUNDA], [0.55, "#1E1248"], [0.92, "#4A1E72"], [1, "#8A2F86"]]), "mar")
    d.luz(pc, d.elipse((SOL[0], HORIZONTE + 3), 440, 9), AMARILLO, 8, 0.55, "Screen", nombre="horizonte")
    d.reflejo(pc, lambda x, y: (x, y), HORIZONTE + 22, SOL[0], 330, 7, 11, grosor=5.5, opacidad=0.8)
    rnd = random.Random(5)
    for _ in range(26):
        x = rnd.uniform(560, 1260)
        y = rnd.uniform(HORIZONTE + 14, H - 10)
        w = rnd.uniform(20, 70) * (0.5 + (y - HORIZONTE) / (H - HORIZONTE))
        c = d.forma(pc, d.capsula((x, y), 1.4, (x + w, y), 1.4), "#7B4BC9", "brillo mar")
        d.recortar(pc, c)
        d.props(pc, c, opacity=round(rnd.uniform(0.25, 0.55), 2))
    # Orilla en primer plano con dos palmeras a la izquierda.
    orilla = d.forma(pc, d.suave([(-40, 600), (120, 572), (300, 566), (470, 580), (600, 612), (640, 680),
                                  (-40, 690)]), d.degradado([[0, NOCHE_PROFUNDA], [1, "#1B1036"]]), "orilla")
    d.palmera(pc, (56, 600), 470, 0.16, 1.0, SILUETA, semilla=2, hojas=10)
    d.palmera(pc, (150, 590), 300, 0.32, 0.8, "#1A1138", semilla=9, hojas=8, grosor=12)
    return fondo


def banner(pc, idioma):
    lema, rasgos, pastilla = TEXTOS[idioma]
    pc.nuevo(W, H, NOCHE)
    escena(pc)
    d.mascota(pc, SOL[0] + 10, 350, 0.52, sombra_suelo=False)
    x = 600
    d.wordmark(pc, x, 292, 170)
    d.texto(pc, x + 6, 368, lema, 36, TEXTO, peso=600, ancho_max=W - x - 70, nombre="lema")
    d.texto(pc, x + 6, 416, rasgos, 25, TEXTO_2, peso=500, ancho_max=W - x - 70, nombre="rasgos")
    t = d.texto(pc, x + 30, 476, pastilla, 23, NOCHE, peso=600, nombre="pastilla texto")
    ancho = d.ancho_texto(pc, t) + 48
    p = pc.run("shape.create", kind="roundedRect", rect=[x + 6, 442, round(ancho, 1), 48], radii=24,
               fill=d.degradado([[0, ROSA], [1, NARANJA]], 0), name="pastilla")["layer"]
    pc.run("layer.moveTo", layer=p, target=t, position="below")
    sufijo = "" if idioma == "en" else "-es"
    pc.guardar(proyecto(f"banner{sufijo}.pcraft"))
    ruta = marca(f"banner{sufijo}-1280x640.png")
    pc.guardar(ruta)
    pc.cerrar_doc()
    return ruta


def main():
    pc = sesion()
    try:
        rutas = [banner(pc, "en"), banner(pc, "es")]
    finally:
        pc.close()
    for r in rutas:
        print(f"{r}  {kb(r)} KB")


if __name__ == "__main__":
    main()
