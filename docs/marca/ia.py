"""Banner de uso de IA para el final del README (1280 × 320), en inglés y en español.

Uso: python -I docs/marca/ia.py
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import diseno as d
from paleta import AMARILLO, NARANJA, NOCHE, NOCHE_2, ROSA, ROSA_SUAVE, TEXTO, TURQUESA, VIOLETA
from rutas import kb, marca, proyecto, sesion

TEXTOS = {
    "en": ("Made with the help of AI",
           "Code, art and text with Claude Code (Anthropic), and images with PhotoCraft.",
           "Directed and tested by a human."),
    "es": ("Hecho con ayuda de IA",
           "Código, arte y textos con Claude Code (Anthropic), e imágenes con PhotoCraft.",
           "Dirigido y probado por una persona."),
}

W, H = 1280, 320


def ia(pc, idioma):
    titulo, linea1, linea2 = TEXTOS[idioma]
    pc.nuevo(W, H)
    m = 8
    tarjeta = pc.run("shape.create", kind="roundedRect", rect=[m, m, W - 2 * m, H - 2 * m], radii=30,
                     fill=d.degradado([[0, NOCHE], [0.6, NOCHE_2], [1, "#1E1640"]], 90), name="tarjeta")
    contorno_tarjeta = tarjeta["path"]["subpaths"][0]
    # Atardecer contenido detrás de la mascota.
    d.luz(pc, d.elipse((165, 250), 260, 150), "#FF4F7A", 70, 0.55, "Screen", nombre="resplandor")
    sol = d.forma(pc, d.sol_franjas((165, 205), 96, -0.4, 6), d.degradado([[0, "#FF5E8A"], [0.5, NARANJA],
                                                                           [1, "#FFE9A3"]]), "sol")
    d.recortar(pc, sol)
    d.estrellas(pc, (380, 22, 880, 70), 20, 8, rmax=1.8)
    d.palmera(pc, (1232, 330), 250, -0.2, 0.6, "#1A1240", semilla=31, hojas=9, recorte=True)
    d.palmera(pc, (1168, 330), 170, -0.05, 0.5, "#150F33", semilla=12, hojas=8, recorte=True)
    # Mascota pequeña (solo la cabeza, asomada al agua).
    d.cabeza(pc, 165, 214, 0.27)
    # Agua delante: tapa la barbilla y se desvanece hacia el texto.
    d.forma(pc, d.camino(contorno_tarjeta, d.rect(0, 254, W, 60, op="intersect")),
            d.degradado([[0, "#160F36"], [1, "#160F36"]], 0, opacidades=[[0, 1], [0.2, 1], [0.36, 0]]),
            "agua delante")
    d.reflejo(pc, lambda x, y: (x, y), 268, 165, 150, 3, 3, grosor=3.5, opacidad=0.7)
    d.luz(pc, d.elipse((165, 255), 170, 4), AMARILLO, 3, 0.5, "Screen", nombre="horizonte")
    d.forma(pc, d.camino(contorno_tarjeta, d.rect(0, H - m - 6, W, 6, op="intersect")),
            d.degradado([[0, VIOLETA], [0.35, ROSA], [0.7, NARANJA], [1, AMARILLO]], 0), "franja")
    # Borde fino de la tarjeta.
    pc.run("shape.create", kind="roundedRect", rect=[m, m, W - 2 * m, H - 2 * m], radii=30, fill=None,
               stroke={"width": 2, "color": "#3A2C70", "align": "inside"}, name="borde")["layer"]
    # Texto.
    x = 362
    d.forma(pc, d.destello((x + 18, 98), 18, 0.3), d.degradado([[0, ROSA], [1, AMARILLO]]), "chispa")
    d.forma(pc, d.destello((x + 44, 76), 8, 0.3), AMARILLO, "chispa")
    t = d.texto(pc, x + 66, 116, titulo, 50, TEXTO, "Rubik", 700, tracking=-6, nombre="titulo")
    pc.run("layer.layerStyle.gradientOverlay", layer=t, stops=[[0, ROSA], [0.55, NARANJA], [1, AMARILLO]], angle=90)
    d.texto(pc, x + 2, 178, linea1, 27, TEXTO, peso=500, ancho_max=W - x - 60, nombre="linea 1")
    # Persona: icono sencillo antes de la segunda línea.
    d.forma(pc, d.circulo((x + 13, 220), 7), TURQUESA, "persona cabeza")
    d.forma(pc, d.camino(d.suave([(x + 1, 244), (x + 4, 233), (x + 13, 229), (x + 22, 233), (x + 25, 244)], 0.12)),
            TURQUESA, "persona cuerpo")
    d.texto(pc, x + 38, 242, linea2, 27, ROSA_SUAVE, peso=600, ancho_max=W - x - 60, nombre="linea 2")
    sufijo = "en" if idioma == "en" else "es"
    pc.guardar(proyecto(f"ia-{sufijo}.pcraft"))
    ruta = marca(f"ia-{sufijo}-1280x320.png")
    pc.guardar(ruta)
    pc.cerrar_doc()
    return ruta


def main():
    pc = sesion()
    try:
        rutas = [ia(pc, "en"), ia(pc, "es")]
    finally:
        pc.close()
    for r in rutas:
        print(f"{r}  {kb(r)} KB")


if __name__ == "__main__":
    main()
