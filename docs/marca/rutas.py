"""Rutas de la marca y sesión de PhotoCraft con permisos sobre el repo y la carpeta de proyectos."""
import base64
import os
import sys

sys.dont_write_bytecode = True

from pc import PC

AQUI = os.path.dirname(os.path.abspath(__file__))           # docs/marca
REPO = os.path.dirname(os.path.dirname(AQUI))
ASSETS = os.path.join(REPO, "crates", "chiaki-ui", "assets")
FONDOS = os.path.join(ASSETS, "fondos")
# Proyectos .pcraft editables: fuera del repo (pesan), junto a él por defecto.
PROYECTOS = os.environ.get("AXOLOT_MARCA") or os.path.join(os.path.dirname(REPO), "axolot-marca")


def sesion():
    raiz = os.path.commonpath([REPO, os.path.abspath(PROYECTOS)])
    return PC(raiz, [raiz])


def marca(nombre):
    return os.path.join(AQUI, nombre)


def proyecto(nombre):
    return os.path.join(PROYECTOS, nombre)


def render_png(pc):
    """PNG del documento activo, en memoria."""
    return base64.b64decode(pc.call("doc.render", {})["base64"])


def kb(ruta):
    return round(os.path.getsize(ruta) / 1024, 1)
