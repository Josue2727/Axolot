"""Fondos de la app (1920 × 1080) y el «swoosh» de la portada, con la paleta «Vice».

Cada escena deja lo llamativo a la derecha y termina con un velo oscuro que baja el contraste
en el centro y la izquierda, donde la interfaz pone tarjetas y texto claro.
"""
import math
import random

import diseno as d
from paleta import (AMARILLO, CIELO_1, CIELO_2, CIELO_3, CIELO_4, NARANJA, NOCHE, NOCHE_2, NOCHE_PROFUNDA, ROSA,
                    ROSA_SUAVE, SILUETA, TURQUESA, VIOLETA)

W, H = 1920, 1080


# ---------------------------------------------------------------------------------------------
# Piezas comunes
# ---------------------------------------------------------------------------------------------

def cielo(pc, stops, nombre="cielo"):
    return d.forma(pc, d.rect(0, 0, W, H), d.degradado(stops, 90), nombre)


def puntos(pc, pts, color, nombre, opacidad=1.0, brillo=None):
    """Muchos círculos en una sola capa: [(x, y, r), …]."""
    if not pts:
        return None
    capas = d.formas(pc, [d.circulo((x, y), r) for x, y, r in pts], color, nombre, opacidad=opacidad)
    if brillo:
        for capa in capas:
            pc.run("layer.layerStyle.outerGlow", layer=capa, color=brillo[0], opacity=brillo[1], size=brillo[2])
    return capas[-1]


def cielo_estrellado(pc, caja, n, semilla, evitar=None):
    rnd = random.Random(semilla)
    x0, y0, w, h = caja
    tenues, vivas = [], []
    for _ in range(n):
        x, y = x0 + rnd.random() * w, y0 + rnd.random() ** 1.4 * h
        if evitar and evitar(x, y):
            continue
        r = 0.8 + rnd.random() ** 3 * 1.8
        (vivas if rnd.random() < 0.3 else tenues).append((x, y, r))
    puntos(pc, tenues, "#FFFFFF", "estrellas tenues", 0.45)
    puntos(pc, vivas, "#FFF4E0", "estrellas", 0.9)


def trazo(pc, pts, ancho, color, nombre, opacidad=1.0, cerrado=False):
    """Polilínea suave abierta (Catmull-Rom) con trazo redondeado."""
    n = len(pts)
    nudos = []
    for i, (x, y) in enumerate(pts):
        a, b = pts[max(i - 1, 0)], pts[min(i + 1, n - 1)]
        dx, dy = (b[0] - a[0]) / 6, (b[1] - a[1]) / 6
        nudos.append({"anchor": d.r2((x, y)), "in": d.r2((x - dx, y - dy)), "out": d.r2((x + dx, y + dy)),
                      "smooth": True})
    capa = pc.run("shape.create", kind="path", path={"subpaths": [{"closed": cerrado, "knots": nudos}]}, fill=None,
                  stroke={"width": ancho, "color": color, "cap": "round", "join": "round"}, name=nombre)["layer"]
    if opacidad < 1:
        d.props(pc, capa, opacity=opacidad)
    return capa


def brillo_ext(pc, capa, color, opacidad, tam):
    pc.run("layer.layerStyle.outerGlow", layer=capa, color=color, opacity=opacidad, size=tam)


def desenfocar_vertical(pc, capa, distancia):
    try:
        pc.run("layer.rasterize.shape", layer=capa)
    except RuntimeError:
        pass  # ya era de píxeles
    pc.run("layer.select", layer=capa)
    pc.run("filter.blur.motionBlur", angle=90, distance=distancia)


def velo(pc, izq=0.86, centro=0.74, der=0.1, arriba=0.35, abajo=0.5):
    """Oscurece y aplana el centro y la izquierda; deja respirar la derecha."""
    d.forma(pc, d.rect(0, 0, W, H), d.degradado([[0, NOCHE], [1, NOCHE]], 0, opacidades=[
        [0, izq], [0.36, centro], [0.58, (centro + der) / 2 + 0.1], [0.8, der + 0.05], [1, der]]), "velo")
    d.forma(pc, d.rect(0, 0, W, H), d.degradado([[0, NOCHE_PROFUNDA], [1, NOCHE_PROFUNDA]], 90, opacidades=[
        [0, abajo], [0.22, 0], [0.8, 0], [1, arriba]]), "viñeta")


def sol(pc, c, r, franjas=True):
    d.luz(pc, d.circulo(c, r * 1.9), "#FF5E7A", r * 0.6, 0.45, "Screen", recorte=False, nombre="halo")
    d.luz(pc, d.circulo(c, r * 1.25), NARANJA, r * 0.3, 0.4, "Screen", recorte=False, nombre="halo")
    path = d.sol_franjas(c, r, -0.45, 9) if franjas else d.camino(d.circulo(c, r))
    return d.forma(pc, path, d.degradado([[0, "#FF5E8A"], [0.5, NARANJA], [1, "#FFE9A3"]]), "sol")


def mar(pc, y0, stops, nombre="mar"):
    return d.forma(pc, d.rect(0, y0, W, H - y0), d.degradado(stops, 90), nombre)


def destellos_mar(pc, y0, y1, x0, x1, n, semilla, color="#8A5BD8", opacidad=0.45):
    rnd = random.Random(semilla)
    subs = []
    for _ in range(n):
        y = y0 + (y1 - y0) * rnd.random() ** 1.3
        p = (y - y0) / max(1, y1 - y0)
        x = rnd.uniform(x0, x1)
        w = rnd.uniform(18, 80) * (0.4 + 1.2 * p)
        g = 0.9 + 1.6 * p
        subs.append(d.capsula((x, y), g, (x + w, y), g, n=10))
    return d.formas(pc, subs, color, "destellos", opacidad=opacidad)


def nubes(pc, lista, color, nombre="nubes"):
    """Nubes finas de atardecer: [(x0, x1, y, r0, r1), …] en una capa."""
    return d.forma(pc, d.camino(*[d.capsula((x0, y), r0, (x1, y), r1) for x0, x1, y, r0, r1 in lista]), color, nombre)


def pajaros(pc, lista, color=SILUETA):
    subs = []
    for x, y, s in lista:
        izq = d.tubo_pts(lambda t: d.bez2((x, y), (x - 9 * s, y - 8 * s), (x - 20 * s, y - 2 * s), t),
                         lambda t: (1.6 - 1.0 * t) * s, 10)
        der = d.tubo_pts(lambda t: d.bez2((x, y), (x + 9 * s, y - 8 * s), (x + 20 * s, y - 2 * s), t),
                         lambda t: (1.6 - 1.0 * t) * s, 10)
        subs += [d.poligono(izq), d.poligono(der)]
    return d.forma(pc, d.camino(*subs), color, "pájaros")


# ---------------------------------------------------------------------------------------------
# 1. Atardecer en la playa
# ---------------------------------------------------------------------------------------------

def atardecer(pc):
    hz = 700
    cielo(pc, [[0, NARANJA], [0.33, CIELO_4], [0.45, CIELO_3], [0.62, CIELO_2], [0.82, CIELO_1], [1, NOCHE_PROFUNDA]])
    cielo_estrellado(pc, (0, 0, W, 330), 160, 1)
    s = sol(pc, (1450, 610), 230)
    nubes(pc, [(1080, 1500, 470, 3, 9), (1380, 1860, 430, 8, 3), (1180, 1420, 530, 2, 6), (1560, 1780, 520, 5, 2),
               (700, 1100, 360, 2, 7), (1600, 1920, 340, 6, 3)], "#8A2F95", "nubes")
    nubes(pc, [(1250, 1700, 575, 3, 6), (980, 1200, 600, 2, 4), (1640, 1900, 590, 4, 2)], "#C23A8C", "nubes bajas")
    pajaros(pc, [(1250, 380, 1.4), (1290, 400, 1.0), (1215, 410, 0.9), (1660, 300, 1.1)], "#2A1446")
    # Mar con reflejo.
    mar(pc, hz, [[0, NOCHE_PROFUNDA], [0.5, "#1E1248"], [0.88, "#5A2385"], [1, "#B03A88"]])
    d.luz(pc, d.elipse((1450, hz + 3), 700, 10), AMARILLO, 10, 0.6, "Screen", recorte=False, nombre="horizonte")
    d.reflejo(pc, lambda x, y: (x, y), hz + 22, 1450, 420, 9, 4, grosor=7, recorte=False, opacidad=0.85)
    destellos_mar(pc, hz + 10, 900, 300, 1920, 90, 2)
    # Arena y orilla mojada.
    arena = d.forma(pc, d.suave([(-60, 905), (400, 880), (900, 872), (1400, 884), (1980, 860), (1980, 1140),
                                 (-60, 1140)]), d.degradado([[0, "#120A22"], [1, "#2A1338"]]), "arena")
    d.forma(pc, d.camino(d.capsula((380, 884), 2, (1900, 866), 3)), ROSA_SUAVE, "orilla")
    d.props(pc, d.capas_superiores(pc)[0], opacity=0.35)
    # Caseta de socorrista (silueta genérica) y palmeras a la derecha.
    caseta(pc, 1230, 880, 1.0)
    d.palmera(pc, (1790, 905), 600, -0.1, 1.25, SILUETA, semilla=3, hojas=11, grosor=15)
    d.palmera(pc, (1900, 925), 470, -0.24, 1.1, "#150D2E", semilla=8, hojas=10, grosor=14)
    d.palmera(pc, (1610, 895), 340, 0.16, 0.9, "#1B1036", semilla=5, hojas=9, grosor=12)
    d.palmera(pc, (130, 910), 420, 0.15, 1.0, SILUETA, semilla=12, hojas=10)
    velo(pc)


def caseta(pc, x, y, s):
    """Caseta de socorrista sobre pilotes, en silueta."""
    subs = []
    for dx in (-48, -18, 18, 48):
        subs.append(d.rect(x + dx * s - 4 * s, y - 120 * s, 8 * s, 120 * s))
    subs.append(d.rect(x - 70 * s, y - 132 * s, 140 * s, 14 * s))
    subs.append(d.poligono([(x - 58 * s, y - 132 * s), (x + 58 * s, y - 132 * s), (x + 52 * s, y - 210 * s),
                            (x - 52 * s, y - 210 * s)]))
    subs.append(d.poligono([(x - 74 * s, y - 210 * s), (x + 74 * s, y - 210 * s), (x + 40 * s, y - 248 * s),
                            (x - 40 * s, y - 248 * s)]))
    subs.append(d.poligono([(x + 66 * s, y - 128 * s), (x + 76 * s, y - 128 * s), (x + 170 * s, y),
                            (x + 156 * s, y)]))
    capa = d.forma(pc, d.camino(*subs), "#160C2C", "caseta")
    # Ventanita encendida.
    v = d.forma(pc, d.rect(x - 30 * s, y - 190 * s, 60 * s, 30 * s), ROSA_SUAVE, "ventana")
    d.props(pc, v, opacity=0.8)
    brillo_ext(pc, v, ROSA, 60, round(18 * s))
    return capa


# ---------------------------------------------------------------------------------------------
# 2. Xochimilco: canal con trajineras al anochecer
# ---------------------------------------------------------------------------------------------

NOMBRES = ("Lupita", "Xóchitl", "Ajolotita")


def ahuejote(cx, base, alto, ancho, rnd):
    """Ahuejote: árbol alto y estrecho, en silueta."""
    pts = []
    n = 28
    for i in range(n):
        a = 2 * math.pi * i / n
        rx = ancho * (1 + rnd.uniform(-0.18, 0.18))
        ry = alto / 2 * (1 + rnd.uniform(-0.04, 0.04))
        x = cx + math.cos(a) * rx * (0.75 + 0.25 * math.sin(a))
        y = base - alto / 2 + math.sin(a) * ry
        pts.append((x, min(y, base)))
    return d.suave(pts, 0.12)


def trajinera(pc, x, y, k, colores, nombre):
    """Trajinera de perfil con la proa a la izquierda. (x, y) = proa en la línea de flotación."""
    arco_c, techo_c, franja_c = colores

    def T(a, b):
        return (x + a * k, y + b * k)

    L = 620
    # Reflejo en el agua (bajo el casco): manchas de color estiradas en vertical.
    for (a0, a1, c, o) in ((40, 170, arco_c, 0.3), (120, L - 80, "#FFC867", 0.18), (10, L - 10, franja_c, 0.25)):
        r = d.luz(pc, d.rect(*T(a0, 48), (a1 - a0) * k, 60 * k), c, 14 * k, o, recorte=False, nombre="reflejo")
        desenfocar_vertical(pc, r, max(2, round(90 * k)))
    # Casco.
    casco = d.forma(pc, d.poligono([T(0, -8), T(L, -8), T(L - 26, 40), T(40, 40)]),
                    d.degradado([[0, "#1A0C24"], [1, "#3A1A40"]]), "casco")
    d.forma(pc, d.poligono([T(0, -8), T(L, -8), T(L - 6, 6), T(8, 6)]), franja_c, "franja")
    # Interior en penumbra con la luz cálida de los foquitos y una mesa larga.
    interior = d.forma(pc, d.rect(*T(40, -150), (L - 70) * k, 142 * k), "#150A22", "interior")
    d.luz(pc, d.elipse(T(L / 2, -130), (L / 2 - 40) * k, 40 * k), "#FFB867", 22 * k, 0.45, "Screen", nombre="calidez")
    d.luz(pc, d.rect(*T(110, -60), (L - 200) * k, 12 * k), "#2A1238", 0, 1.0, nombre="mesa")
    d.luz(pc, d.camino(*[d.rect(*T(a, -60), 6 * k, 52 * k) for a in (130, L - 110)]), "#2A1238", 0, 1.0, nombre="patas")
    # Postes y techo.
    postes = [d.rect(*T(a, -150), 7 * k, 145 * k) for a in (44, 190, 340, 490, L - 40)]
    d.forma(pc, d.camino(*postes), "#2A1440", "postes")
    techo = d.forma(pc, d.poligono([T(50, -150), T(L - 30, -150), T(L - 40, -170), T(60, -170)]), techo_c, "techo")
    d.forma(pc, d.camino(*[d.circulo(T(a, -146), 6.5 * k) for a in range(60, L - 30, 22)]), techo_c, "fleco")
    # Arco del frente con el nombre pintado.
    arco = d.forma(pc, d.camino(d.suave([T(14, -150), T(14, -232), T(40, -276), T(100, -296), T(160, -276),
                                         T(186, -232), T(186, -150)], 0.14)), arco_c, "arco")
    pc.run("layer.layerStyle.stroke", layer=arco, size=max(1, round(6 * k)), position="inside", color=AMARILLO
           if arco_c != AMARILLO else ROSA)
    for (a, b, c) in ((44, -262, NARANJA), (156, -262, TURQUESA), (100, -282, ROSA if arco_c != ROSA else VIOLETA)):
        d.forma(pc, d.circulo(T(a, b), 9 * k), c, "flor")
    t = d.texto(pc, *T(100, -196), nombre, round(36 * k, 1), NOCHE, "Rubik", 700, nombre="nombre")
    w = d.ancho_texto(pc, t)
    pc.run("layer.translate", layer=t, dx=round(-w / 2), dy=0)
    pc.run("layer.setProps", layer=t, opacity=0.9)
    # Foquitos.
    luces = [(T(a, -156)[0], T(a, -156)[1] + 6 * k * math.sin(a / 40), 3.2 * k) for a in range(70, L - 30, 34)]
    puntos(pc, luces, "#FFE7A8", "foquitos", 1.0, ("#FFC867", 80, max(1, round(16 * k))))
    return casco


def papel_picado(pc, p0, p1, comba, n, semilla):
    rnd = random.Random(semilla)
    colores = (ROSA, NARANJA, AMARILLO, TURQUESA, VIOLETA)
    c = ((p0[0] + p1[0]) / 2, (p0[1] + p1[1]) / 2 + comba)
    trazo(pc, [d.bez2(p0, c, p1, t / 20) for t in range(21)], 2, "#2A1A40", "cordel")
    por_color = {col: [] for col in colores}
    for i in range(n):
        t = (i + 0.5) / n
        x, y = d.bez2(p0, c, p1, t)
        w, h = 46, 58
        pts = [(x - w / 2, y), (x + w / 2, y)]
        for k in range(7):
            pts.append((x + w / 2 - k * w / 6, y + h - (6 if k % 2 else 0)))
        subs = por_color[colores[i % len(colores)]]
        subs.append(d.poligono(pts))
        # Calado: rombo central, dos gotas y una fila de puntos.
        cy = y + h * 0.45
        subs.append(d.poligono([(x, cy - 10), (x + 8, cy), (x, cy + 10), (x - 8, cy)], op="subtract"))
        for dx in (-13, 13):
            subs.append(d.circulo((x + dx, cy), 4, op="subtract"))
        for dx in (-14, -5, 5, 14):
            subs.append(d.circulo((x + dx, y + 9), 2.2, op="subtract"))
    for col, subs in por_color.items():
        capa = d.forma(pc, d.camino(*subs), col, "papel picado")
        d.props(pc, capa, opacity=0.85)


def xochimilco(pc):
    hz = 600
    cielo(pc, [[0, "#C8457F"], [0.3, CIELO_3], [0.48, CIELO_2], [0.72, CIELO_1], [1, NOCHE_PROFUNDA]])
    cielo_estrellado(pc, (0, 0, W, 380), 170, 5)
    # Luna creciente.
    luna = d.forma(pc, d.camino(d.circulo((1640, 190), 54), d.circulo((1668, 172), 50, op="subtract")), "#FFEBC8",
                   "luna")
    brillo_ext(pc, luna, "#FFD9A8", 55, 40)
    papel_picado(pc, (1080, 70), (1940, 150), 70, 15, 3)
    # Agua del canal (refleja el cielo).
    mar(pc, hz, [[0, NOCHE_PROFUNDA], [0.55, "#1C1145"], [0.9, "#5B2380"], [1, "#A2367F"]], "canal")
    # Orilla lejana con ahuejotes y su reflejo.
    rnd = random.Random(11)
    arboles, reflejos = [], []
    x = -20
    while x < W + 40:
        alto = rnd.uniform(150, 260) * (1.15 if x > 1000 else 0.85)
        ancho = rnd.uniform(18, 30)
        arboles.append(ahuejote(x, hz + 4, alto, ancho, rnd))
        reflejos.append(ahuejote(x, hz + 4 + alto * 0.55, alto * 0.55, ancho, rnd))
        x += rnd.uniform(48, 90)
    r = d.forma(pc, d.camino(*reflejos), "#1A1238", "reflejo árboles")
    d.props(pc, r, opacity=0.55)
    desenfocar_vertical(pc, r, 30)
    d.forma(pc, d.camino(d.rect(-20, hz - 8, W + 40, 14), *arboles), "#1A1236", "ahuejotes")
    destellos_mar(pc, hz + 20, 1000, 200, 1920, 70, 9, "#7A4BC8", 0.35)
    # Trajineras: lejana, media y cercana.
    trajinera(pc, 1180, 660, 0.42, (TURQUESA, ROSA, AMARILLO), NOMBRES[1])
    trajinera(pc, 1420, 760, 0.62, (AMARILLO, TURQUESA, ROSA), NOMBRES[0])
    trajinera(pc, 1250, 930, 0.92, (ROSA, AMARILLO, TURQUESA), NOMBRES[2])
    # Tule en la orilla cercana (izquierda).
    tule = []
    rnd = random.Random(4)
    for i in range(60):
        bx = rnd.uniform(-20, 520)
        h = rnd.uniform(80, 220)
        inc = rnd.uniform(-30, 30)
        tule.append(d.poligono(d.tubo_pts(lambda t, bx=bx, h=h, inc=inc: d.bez2((bx, 1090), (bx + inc * 0.2, 1090 - h * 0.6),
                                                                           (bx + inc, 1090 - h), t),
                                          lambda t: 4 * (1 - t) + 0.6, 10)))
    d.forma(pc, d.camino(*tule), SILUETA, "tule")
    velo(pc)


# ---------------------------------------------------------------------------------------------
# 3. Ciudad costera de noche con neones
# ---------------------------------------------------------------------------------------------

def edificio(pc, x, base, w, h, rnd, estilo, ventanas):
    """Edificio art déco: cuerpo, remate escalonado o redondeado; las ventanas se acumulan aparte."""
    subs = [d.rect(x, base - h, w, h)]
    if estilo == "escalonado":
        subs.append(d.rect(x + w * 0.15, base - h - 40, w * 0.7, 42))
        subs.append(d.rect(x + w * 0.32, base - h - 80, w * 0.36, 42))
        subs.append(d.rect(x + w * 0.48, base - h - 140, w * 0.04, 62))
    elif estilo == "redondo":
        subs.append(d.elipse((x + w / 2, base - h), w / 2, 60))
    elif estilo == "aleta":
        subs.append(d.rect(x + w * 0.44, base - h - 120, w * 0.12, 122))
    for fila in range(int((h - 50) // 26)):
        for col in range(int((w - 16) // 18)):
            if rnd.random() < 0.3:
                c = rnd.choices(("calida", "rosa", "turquesa"), (0.6, 0.25, 0.15))[0]
                ventanas[c].append(d.rect(x + 12 + col * 18, base - h + 30 + fila * 26, 8, 12))
    return subs


def neon_texto(pc, x, y, txt, tam, color, vertical=False):
    if vertical:
        capas = []
        for i, ch in enumerate(txt):
            capas.append(d.texto(pc, x, y + i * tam * 1.02, ch, tam, "#FFFFFF", "Rubik", 700, nombre="neón " + ch))
        ids = capas
    else:
        ids = [d.texto(pc, x, y, txt, tam, "#FFFFFF", "Rubik", 700, nombre="neón " + txt)]
    for t in ids:
        pc.run("layer.layerStyle.stroke", layer=t, size=3, position="outside", color=color)
        pc.run("layer.layerStyle.outerGlow", layer=t, color=color, opacity=90, size=round(tam * 0.5))
    return ids


def neon(pc):
    hz = 760
    cielo(pc, [[0, "#5B2380"], [0.25, "#2E1660"], [0.55, CIELO_1], [1, NOCHE_PROFUNDA]])
    cielo_estrellado(pc, (0, 0, W, 420), 140, 21)
    d.luz(pc, d.elipse((1450, hz - 60), 700, 260), ROSA, 140, 0.35, "Screen", recorte=False, nombre="bruma ciudad")
    luna = d.forma(pc, d.circulo((1220, 170), 38), "#FFE9D0", "luna")
    brillo_ext(pc, luna, "#FFC9E0", 50, 36)
    rnd = random.Random(7)
    # Edificios lejanos (más claros, sin detalle).
    lejos = []
    x = -10
    while x < W:
        w = rnd.uniform(60, 140)
        h = rnd.uniform(90, 260) * (1.0 if x > 900 else 0.6)
        lejos.append(d.rect(x, hz - h, w, h + 2))
        x += w + rnd.uniform(-10, 20)
    d.forma(pc, d.camino(*lejos), "#2A1754", "edificios lejanos")
    # Edificios cercanos: altos a la derecha.
    ventanas = {"calida": [], "rosa": [], "turquesa": []}
    subs = []
    x = 40
    estilos = ("escalonado", "redondo", "plano", "aleta")
    while x < W:
        derecha = x > 900
        w = rnd.uniform(110, 200) if derecha else rnd.uniform(90, 150)
        h = rnd.uniform(260, 520) if derecha else rnd.uniform(80, 220)
        subs += edificio(pc, x, hz, w, h, rnd, rnd.choice(estilos), ventanas)
        x += w + rnd.uniform(6, 30)
    d.forma(pc, d.camino(*subs), d.degradado([[0, "#120C28"], [1, "#1F1542"]]), "edificios")
    for clave, col, o in (("calida", "#FFD9A0", 0.75), ("rosa", ROSA_SUAVE, 0.75), ("turquesa", TURQUESA, 0.6)):
        if ventanas[clave]:
            d.formas(pc, ventanas[clave], col, "ventanas", opacidad=o)
    # Neones: hotel vertical, taquería, palmera y ola.
    panel = d.forma(pc, d.rect(1520, 300, 70, 330), "#0D0820", "panel")
    neon_texto(pc, 1530, 352, "HOTEL", 54, ROSA, vertical=True)
    neon_texto(pc, 1066, 428, "TACOS 24H", 40, TURQUESA)
    sol_neon = pc.run("shape.create", kind="ellipse", rect=[1700, 330, 120, 120], fill=None,
                      stroke={"width": 5, "color": NARANJA}, name="neón sol")["layer"]
    brillo_ext(pc, sol_neon, NARANJA, 90, 26)
    ola = trazo(pc, [(1660 + i * 12, 490 + 14 * math.sin(i / 1.6)) for i in range(18)], 5, TURQUESA, "neón ola")
    brillo_ext(pc, ola, TURQUESA, 90, 22)
    linea = trazo(pc, [(920, hz - 4), (1920, hz - 4)], 3, ROSA, "neón paseo")
    brillo_ext(pc, linea, ROSA, 90, 24)
    # Bahía con reflejos.
    mar(pc, hz, [[0, NOCHE_PROFUNDA], [0.6, "#160E36"], [1, "#2A1558"]], "bahía")
    reflejos = [(1555, 0.5, ROSA, 60), (1180, 0.4, TURQUESA, 200), (1760, 0.4, NARANJA, 90),
                (1765, 0.35, TURQUESA, 180), (1400, 0.25, "#FFD9A0", 180), (1000, 0.2, "#FFD9A0", 160)]
    for (cx, o, col, w) in reflejos:
        r = d.luz(pc, d.rect(cx - w / 2, hz + 8, w, 300), col, 8, o, "Screen", recorte=False, nombre="reflejo neón")
        desenfocar_vertical(pc, r, 60)
    destellos_mar(pc, hz + 10, 1060, 700, 1920, 110, 22, "#B27BE8", 0.4)
    # Palmeras de paseo en primer plano.
    d.palmera(pc, (1300, 1010), 400, 0.05, 1.0, NOCHE_PROFUNDA, semilla=41, hojas=11, grosor=13)
    d.palmera(pc, (1890, 1030), 430, -0.12, 1.05, NOCHE_PROFUNDA, semilla=42, hojas=11, grosor=14)
    d.forma(pc, d.rect(0, 1000, W, 80), d.degradado([[0, NOCHE_PROFUNDA], [1, "#120A26"]]), "paseo")
    velo(pc)


# ---------------------------------------------------------------------------------------------
# 4. Olas synthwave
# ---------------------------------------------------------------------------------------------

def olas(pc):
    hz = 560
    cielo(pc, [[0, CIELO_3], [0.2, CIELO_2], [0.5, CIELO_1], [1, NOCHE_PROFUNDA]])
    cielo_estrellado(pc, (0, 0, W, 470), 220, 33)
    sol(pc, (1460, 500), 250)
    nubes(pc, [(1060, 1420, 430, 3, 8), (1500, 1900, 395, 7, 3), (1150, 1350, 470, 2, 5)], "#5B2486", "nubes")
    mar(pc, hz, [[0, NOCHE_PROFUNDA], [0.7, "#120B30"], [1, "#2A1456"]])
    d.luz(pc, d.elipse((1460, hz + 2), 760, 8), ROSA, 10, 0.7, "Screen", recorte=False, nombre="horizonte")
    rnd = random.Random(3)
    n = 18
    for j in range(n):
        p = (j + 1) / n
        y = hz + 6 + p ** 1.9 * (H - hz + 60)
        amp = 2 + 26 * p ** 1.4
        lam = 120 + 380 * p
        fase = rnd.uniform(0, 6.28)
        pts = [(x, y + amp * math.sin(2 * math.pi * x / lam + fase)) for x in range(-40, W + 60, 24)]
        col = VIOLETA if p < 0.35 else (ROSA if p < 0.7 else NARANJA)
        capa = trazo(pc, pts, round(1.2 + 4.5 * p, 2), col, "ola", round(0.55 + 0.4 * p, 2))
        brillo_ext(pc, capa, col, 70, round(6 + 18 * p))
    # Reflejo del sol en columna.
    d.reflejo(pc, lambda x, y: (x, y), hz + 18, 1460, 470, 11, 6, grosor=6, recorte=False, opacidad=0.7)
    velo(pc)


# ---------------------------------------------------------------------------------------------
# 5. Manglar al anochecer
# ---------------------------------------------------------------------------------------------

def mangle(pc, cx, base, s, rnd, color=SILUETA, reflejo=True):
    """Mangle: copa ancha y densa, troncos torcidos, raíces zancudas en arco y raíces aéreas colgando."""
    copa = []
    for _ in range(48):
        a = rnd.uniform(0, 2 * math.pi)
        rr = rnd.uniform(0, 1) ** 0.5
        x = cx + math.cos(a) * rr * 260 * s
        y = base - 440 * s + math.sin(a) * rr * 92 * s * (0.7 if math.sin(a) > 0 else 1.0)
        copa.append(d.circulo((x, y), rnd.uniform(22, 50) * s * (1.2 - 0.45 * rr)))
    troncos = []
    for dx, top in ((-70, -60), (0, 10), (55, 90)):
        troncos.append(d.poligono(d.tubo_pts(lambda t, dx=dx, top=top: d.bez2(
            (cx + dx * 0.25 * s, base - 200 * s), (cx + dx * 0.4 * s, base - 300 * s), (cx + top * s, base - 420 * s), t),
            lambda t: (13 - 6 * t) * s, 16)))
    raices = []
    n = 11
    for i in range(n):
        u = -1 + 2 * (i + rnd.uniform(0.2, 0.8)) / n
        x1 = cx + u * 290 * s
        alto = 140 + 120 * abs(u) + rnd.uniform(-20, 20)
        x0 = cx + u * 40 * s + rnd.uniform(-12, 12) * s
        y0 = base - alto * s
        c = (x0 + (x1 - x0) * 0.35, y0 - rnd.uniform(30, 80) * s)
        raices.append(d.poligono(d.tubo_pts(lambda t, x0=x0, y0=y0, x1=x1, c=c: d.bez2((x0, y0), c, (x1, base), t),
                                            lambda t: (6.5 - 3 * t) * s, 22)))
        if rnd.random() < 0.5:  # raíz secundaria que sale de la primera
            m = d.bez2((x0, y0), c, (x1, base), 0.45)
            x2 = x1 + (x1 - cx) * 0.25 + rnd.uniform(-20, 20) * s
            c2 = (m[0] + (x2 - m[0]) * 0.5, m[1] - rnd.uniform(10, 40) * s)
            raices.append(d.poligono(d.tubo_pts(lambda t, m=m, c2=c2, x2=x2: d.bez2(m, c2, (x2, base), t),
                                                lambda t: (4 - 1.8 * t) * s, 18)))
    aereas = []
    for _ in range(7):
        x = cx + rnd.uniform(-200, 200) * s
        y0 = base - 380 * s
        largo = rnd.uniform(0.55, 1.0) * 380 * s
        aereas.append(d.poligono(d.tubo_pts(lambda t, x=x, y0=y0, largo=largo: (x + math.sin(t * 3) * 4 * s,
                                                                                y0 + t * largo),
                                            lambda t: 1.6 * s, 10)))
    capa = d.forma(pc, d.camino(*copa, *troncos, *raices, *aereas), color, "mangle")
    if reflejo:
        sub = []
        for r in raices:
            sub.append(d.poligono([(p[0], 2 * base - p[1]) for p in r["knots"]]))
        rc = d.forma(pc, d.camino(*sub), color, "reflejo mangle")
        d.props(pc, rc, opacity=0.45)
        desenfocar_vertical(pc, rc, 14)
    return capa


def garza(pc, x, y, s, color=SILUETA):
    cuerpo = d.elipse((x, y - 120 * s), 46 * s, 22 * s, -18)
    cuello = d.poligono(d.tubo_pts(lambda t: d.bez3((x + 34 * s, y - 132 * s), (x + 70 * s, y - 160 * s),
                                                    (x + 20 * s, y - 200 * s), (x + 52 * s, y - 232 * s), t),
                                   lambda t: (9 - 4 * t) * s, 20))
    cabeza = d.elipse((x + 58 * s, y - 236 * s), 13 * s, 9 * s)
    pico = d.poligono([(x + 66 * s, y - 240 * s), (x + 118 * s, y - 230 * s), (x + 66 * s, y - 230 * s)])
    cola = d.poligono([(x - 40 * s, y - 128 * s), (x - 78 * s, y - 108 * s), (x - 36 * s, y - 112 * s)])
    patas = [d.rect(x - 8 * s, y - 104 * s, 3.5 * s, 104 * s), d.rect(x + 8 * s, y - 104 * s, 3.5 * s, 104 * s)]
    return d.forma(pc, d.camino(cuerpo, cuello, cabeza, pico, cola, *patas), color, "garza")


def pantano(pc):
    hz = 650
    cielo(pc, [[0, "#FF8A5C"], [0.22, CIELO_4], [0.36, CIELO_3], [0.58, CIELO_2], [0.8, CIELO_1],
               [1, NOCHE_PROFUNDA]])
    cielo_estrellado(pc, (0, 0, W, 330), 120, 44)
    d.luz(pc, d.elipse((1480, hz), 520, 120), AMARILLO, 70, 0.4, "Screen", recorte=False, nombre="último sol")
    # Manglar lejano en el horizonte.
    rnd = random.Random(12)
    copas = []
    x = -40
    while x < W + 40:
        copas.append((x, hz - 30 - rnd.uniform(0, 40), rnd.uniform(26, 60)))
        x += rnd.uniform(30, 70)
    d.forma(pc, d.camino(d.rect(-20, hz - 30, W + 40, 34), *[d.circulo((x, y), r) for x, y, r in copas]), "#2A1550",
            "manglar lejano")
    # Agua quieta que refleja el cielo y el manglar lejano.
    mar(pc, hz, [[0, NOCHE_PROFUNDA], [0.5, "#24124E"], [0.85, "#7A2C80"], [1, "#C8457F"]], "agua")
    r = d.forma(pc, d.camino(d.rect(-20, hz, W + 40, 30), *[d.circulo((x, 2 * hz - y), r) for x, y, r in copas]),
                "#2A1550", "reflejo lejano")
    d.props(pc, r, opacity=0.6)
    desenfocar_vertical(pc, r, 24)
    d.luz(pc, d.elipse((1480, hz + 4), 600, 8), AMARILLO, 8, 0.5, "Screen", recorte=False, nombre="horizonte")
    destellos_mar(pc, hz + 30, 1060, 500, 1920, 60, 8, "#C06AB0", 0.35)
    # Niebla baja.
    for (cx, cy, rx, ry, o) in ((1400, hz + 20, 700, 30, 0.25), (500, hz + 10, 600, 24, 0.2)):
        d.luz(pc, d.elipse((cx, cy), rx, ry), "#C9A6FF", 30, o, "Screen", recorte=False, nombre="niebla")
    # Mangles: grandes a la derecha, uno chico a la izquierda.
    rnd = random.Random(30)
    mangle(pc, 1700, 830, 1.1, rnd)
    mangle(pc, 1260, 760, 0.7, rnd, "#1A1038")
    mangle(pc, 220, 790, 0.8, rnd, "#140C2C")
    garza(pc, 1420, 860, 1.0)
    # Luciérnagas.
    rnd = random.Random(77)
    luces = [(rnd.uniform(1050, 1900), rnd.uniform(380, 900), rnd.uniform(2.2, 4.4)) for _ in range(46)]
    puntos(pc, [p for i, p in enumerate(luces) if i % 3], "#FFF1B8", "luciérnagas", 1.0, (AMARILLO, 95, 22))
    puntos(pc, [p for i, p in enumerate(luces) if not i % 3], "#C9F8FF", "luciérnagas", 1.0, (TURQUESA, 95, 22))
    velo(pc)


# ---------------------------------------------------------------------------------------------
# 6. Baldosa: azulejo moderno (recuerda la marca anterior)
# ---------------------------------------------------------------------------------------------

def baldosa(pc, paso=216):
    """Azulejo de cuartos de círculo: cada pieza lleva cuatro cuartos que forman círculos en las juntas."""
    d.forma(pc, d.rect(0, 0, W, H), NOCHE_2, "fondo")
    oy = (H - paso * (H // paso)) / 2 - paso / 2  # centra la retícula en vertical
    ox = W - paso * (W // paso) - paso / 2
    circulos, anillos, cuentas, flores, centros, rombos, biseles, juntas = [], [], [], [], [], [], [], []
    cols, filas = W // paso + 3, H // paso + 3
    for i in range(cols):
        for j in range(filas):
            ex, ey = ox + i * paso, oy + j * paso
            circulos.append(d.circulo((ex, ey), paso * 0.5))
            anillos.append(d.circulo((ex, ey), paso * 0.36))
            for g in range(12):
                a = 2 * math.pi * (g + 0.5) / 12
                cuentas.append(d.circulo((ex + math.cos(a) * paso * 0.43, ey + math.sin(a) * paso * 0.43), 4.2))
            for g in range(4):
                a = math.pi / 2 * g + math.pi / 4
                flores.append(d.elipse((ex + math.cos(a) * paso * 0.12, ey + math.sin(a) * paso * 0.12), paso * 0.12,
                                       paso * 0.05, math.degrees(a)))
            centros.append(d.circulo((ex, ey), paso * 0.045))
            cx, cy = ex + paso / 2, ey + paso / 2
            rombos.append(d.poligono([(cx, cy - paso * 0.11), (cx + paso * 0.11, cy), (cx, cy + paso * 0.11),
                                      (cx - paso * 0.11, cy)]))
            biseles.append(d.rect(ex + 7, ey + 7, paso - 14, paso - 14))
    for i in range(cols):
        juntas.append(d.rect(ox + i * paso - 2, 0, 4, H))
    for j in range(filas):
        juntas.append(d.rect(0, oy + j * paso - 2, W, 4))
    d.formas(pc, circulos, "#2E2068", "círculos")
    d.formas(pc, anillos, None, "anillos", {"width": 5, "color": ROSA}, 0.55)
    d.formas(pc, cuentas, NARANJA, "cuentas", opacidad=0.7)
    d.formas(pc, flores, ROSA, "flores", opacidad=0.75)
    d.formas(pc, centros, AMARILLO, "centros", opacidad=0.85)
    d.formas(pc, rombos, VIOLETA, "rombos", opacidad=0.7)
    d.formas(pc, biseles, None, "bisel", {"width": 2, "color": "#FFFFFF"}, 0.06)
    d.forma(pc, d.camino(*juntas), "#07051A", "juntas")
    # Luz de atardecer que entra por la derecha.
    d.luz(pc, d.elipse((1900, 300), 700, 600), ROSA, 160, 0.35, "Screen", recorte=False, nombre="luz rosa")
    d.luz(pc, d.elipse((1950, 900), 500, 400), NARANJA, 160, 0.25, "Screen", recorte=False, nombre="luz naranja")
    velo(pc, izq=0.88, centro=0.8, der=0.25)


# ---------------------------------------------------------------------------------------------
# bg-swoosh: cintas de luz desenfocadas (portada), 1672 × 941
# ---------------------------------------------------------------------------------------------

def swoosh(pc, w=1672, h=941):
    d.forma(pc, d.rect(0, 0, w, h), NOCHE, "fondo")
    cintas = [
        (((-100, 560), (420, 300), (1050, 820), (1800, 420)), 80, 130, [[0, VIOLETA], [0.5, ROSA], [1, VIOLETA]], 0.6),
        (((-100, 470), (500, 650), (1100, 260), (1800, 520)), 50, 85, [[0, ROSA_SUAVE], [0.5, ROSA],
                                                                         [1, ROSA_SUAVE]], 0.5),
        (((-100, 640), (600, 520), (1200, 700), (1800, 600)), 40, 70, [[0, "#3A1C7A"], [0.6, VIOLETA],
                                                                         [1, TURQUESA]], 0.6),
    ]
    for (p0, c0, c1, p1), r0, r1, stops, o in cintas:
        capa = d.forma(pc, d.poligono(d.tubo_pts(lambda t, p0=p0, c0=c0, c1=c1, p1=p1: d.bez3(p0, c0, c1, p1, t),
                                                 lambda t, r0=r0, r1=r1: r0 + (r1 - r0) * math.sin(math.pi * t), 60)),
                       d.degradado(stops, 0), "cinta")
        d.props(pc, capa, opacity=o, blend="Screen")
    for (p0, c0, c1, p1), col, o in ((((-100, 520), (460, 420), (1100, 640), (1800, 430)), "#FFD3E8", 0.8),
                                     (((-100, 600), (600, 560), (1150, 520), (1800, 610)), TURQUESA, 0.5)):
        t = trazo(pc, [d.bez3(p0, c0, c1, p1, k / 40) for k in range(41)], 4, col, "hilo", o)
    pc.run("layer.flattenImage")
    pc.run("filter.blur.gaussianBlur", radius=22)
