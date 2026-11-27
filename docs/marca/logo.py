"""Logo de Axolot: axolot-1024.png, assets/logo.png (512), logo.ico y docs/marca/axolot.ico.

El .ico lleva 16, 24 y 32 px dibujados aparte (cabeza simplificada que se lee en la barra de
tareas) y 48, 64, 128 y 256 px reducidos del logo completo.
Uso: python -I docs/marca/logo.py
"""
import os
import shutil
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import diseno
import ico
from rutas import ASSETS, kb, marca, proyecto, render_png, sesion


def main():
    pc = sesion()
    try:
        pc.nuevo(1024, 1024)
        diseno.logo(pc)
        pc.guardar(proyecto("logo.pcraft"))
        pc.guardar(marca("axolot-1024.png"))
        pc.cerrar_doc()

        pngs = []
        for n in (512, 256, 128, 64, 48):
            pc.abrir(marca("axolot-1024.png"))
            pc.run("image.imageSize", width=n, height=n, resample="bicubicSharper")
            if n == 512:
                pc.guardar(os.path.join(ASSETS, "logo.png"))
            else:
                pngs.append(render_png(pc))
            pc.cerrar_doc()
        for n in (32, 24, 16):
            pc.nuevo(n, n)
            diseno.icono_chico(pc, n)
            pc.guardar(proyecto(f"icono-{n}.pcraft"))
            pngs.append(render_png(pc))
            pc.cerrar_doc()
        for p in pngs:
            w, h = ico.medidas_png(p)
            assert w == h, (w, h)
        ico.empaquetar(pngs, os.path.join(ASSETS, "logo.ico"))
        shutil.copyfile(os.path.join(ASSETS, "logo.ico"), marca("axolot.ico"))
    finally:
        pc.close()
    for r in (marca("axolot-1024.png"), os.path.join(ASSETS, "logo.png"), os.path.join(ASSETS, "logo.ico")):
        print(f"{r}  {kb(r)} KB")


if __name__ == "__main__":
    main()
