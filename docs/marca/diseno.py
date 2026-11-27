"""Marca de Axolot dibujada con PhotoCraft: ajolote rosa (leucístico) al atardecer, paleta «Vice».

Todo es vectorial (capas de forma) salvo las luces y sombras suaves, que se rasterizan y
desenfocan. Las coordenadas del ajolote van en un espacio local donde la cabeza mide
600 unidades de ancho con el origen en su centro; `s` convierte a píxeles.
"""
import math
import random

from paleta import (AMARILLO, CIELO_1, CIELO_2, CIELO_3, CIELO_4, CONTORNO, MAGENTA, NARANJA, NOCHE, NOCHE_3,
                    PIEL_ALTA, PIEL_BAJA, ROSA, ROSA_SUAVE, SILUETA, TEXTO, TINTA, TURQUESA, VIENTRE, VIOLETA)

# ---------------------------------------------------------------------------------------------
# Geometría
# ---------------------------------------------------------------------------------------------

K = 0.5522847498  # brazo de Bézier para un cuarto de círculo


def r2(p):
    return [round(p[0], 2), round(p[1], 2)]


def suave(puntos, t=1 / 6, op=None):
    """Curva cerrada suave (Catmull-Rom → Bézier) por los puntos dados."""
    n = len(puntos)
    nudos = []
    for i, (x, y) in enumerate(puntos):
        a, b = puntos[(i - 1) % n], puntos[(i + 1) % n]
        dx, dy = (b[0] - a[0]) * t, (b[1] - a[1]) * t
        nudos.append({"anchor": r2((x, y)), "in": r2((x - dx, y - dy)), "out": r2((x + dx, y + dy)), "smooth": True})
    sub = {"closed": True, "knots": nudos}
    if op:
        sub["op"] = op
    return sub


def poligono(pts, op=None):
    sub = {"closed": True, "knots": [r2(p) for p in pts]}
    if op:
        sub["op"] = op
    return sub


def camino(*subs, regla="nonzero"):
    out = []
    for i, s in enumerate(subs):
        s = dict(s)
        if i and "op" not in s:
            s["op"] = "combine"
        out.append(s)
    return {"subpaths": out, "fillRule": regla}


def elipse(c, rx, ry, ang=0.0, op=None):
    """Elipse de cuatro nudos Bézier, girada `ang` grados."""
    ca, sa = math.cos(math.radians(ang)), math.sin(math.radians(ang))

    def T(x, y):
        return (c[0] + x * ca - y * sa, c[1] + x * sa + y * ca)

    nudos = []
    for (ax, ay), (ix, iy), (ox, oy) in (
        ((rx, 0), (rx, -ry * K), (rx, ry * K)),
        ((0, ry), (rx * K, ry), (-rx * K, ry)),
        ((-rx, 0), (-rx, ry * K), (-rx, -ry * K)),
        ((0, -ry), (-rx * K, -ry), (rx * K, -ry)),
    ):
        nudos.append({"anchor": r2(T(ax, ay)), "in": r2(T(ix, iy)), "out": r2(T(ox, oy)), "smooth": True})
    sub = {"closed": True, "knots": nudos}
    if op:
        sub["op"] = op
    return sub


def circulo(c, r, op=None):
    return elipse(c, r, r, 0, op)


def rect(x, y, w, h, op=None):
    return poligono([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], op)


def envolvente(pts):
    pts = sorted(set(pts))
    if len(pts) <= 2:
        return pts

    def giro(o, a, b):
        return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])

    abajo, arriba = [], []
    for p in pts:
        while len(abajo) >= 2 and giro(abajo[-2], abajo[-1], p) <= 0:
            abajo.pop()
        abajo.append(p)
    for p in reversed(pts):
        while len(arriba) >= 2 and giro(arriba[-2], arriba[-1], p) <= 0:
            arriba.pop()
        arriba.append(p)
    return abajo[:-1] + arriba[:-1]


def circulo_pts(c, r, n=40):
    return [(c[0] + r * math.cos(2 * math.pi * k / n), c[1] + r * math.sin(2 * math.pi * k / n)) for k in range(n)]


def capsula(p0, r0, p1, r1, op=None, n=48):
    """Envolvente de dos círculos: cápsula que cambia de grosor."""
    return poligono(envolvente(circulo_pts(p0, r0, n) + circulo_pts(p1, r1, n)), op)


def bez2(p0, c, p1, t):
    u = 1 - t
    return (u * u * p0[0] + 2 * u * t * c[0] + t * t * p1[0], u * u * p0[1] + 2 * u * t * c[1] + t * t * p1[1])


def bez3(p0, c0, c1, p1, t):
    u = 1 - t
    return (u ** 3 * p0[0] + 3 * u * u * t * c0[0] + 3 * u * t * t * c1[0] + t ** 3 * p1[0],
            u ** 3 * p0[1] + 3 * u * u * t * c0[1] + 3 * u * t * t * c1[1] + t ** 3 * p1[1])


def unit(v):
    l = math.hypot(v[0], v[1]) or 1.0
    return (v[0] / l, v[1] / l)


def tubo_pts(curva, radio, n=32, tapas=True):
    """Contorno de un tubo de grosor variable a lo largo de curva(t), t ∈ [0, 1]."""
    ps = [curva(i / n) for i in range(n + 1)]
    izq, der, tang = [], [], []
    for i, p in enumerate(ps):
        a, b = ps[max(i - 1, 0)], ps[min(i + 1, n)]
        d = unit((b[0] - a[0], b[1] - a[1]))
        nx, ny = -d[1], d[0]
        r = radio(i / n)
        izq.append((p[0] + nx * r, p[1] + ny * r))
        der.append((p[0] - nx * r, p[1] - ny * r))
        tang.append(d)
    pts = list(izq)
    if tapas:
        d, p, r = tang[-1], ps[-1], radio(1.0)
        base = math.atan2(d[0], -d[1])  # ángulo de la normal izquierda
        for k in range(1, 12):
            a = base - math.pi * k / 12
            pts.append((p[0] + math.cos(a) * r, p[1] + math.sin(a) * r))
    pts += list(reversed(der))
    if tapas:
        d, p, r = tang[0], ps[0], radio(0.0)
        base = math.atan2(-d[0], d[1])  # normal derecha
        for k in range(1, 12):
            a = base - math.pi * k / 12
            pts.append((p[0] + math.cos(a) * r, p[1] + math.sin(a) * r))
    return pts


def angulo(p0, p1):
    """Ángulo de degradado (convención de PhotoCraft: 90 = de abajo arriba) de p0 hacia p1."""
    return math.degrees(math.atan2(-(p1[1] - p0[1]), p1[0] - p0[0]))


def degradado(stops, ang=90, estilo="linear", opacidades=None):
    g = {"stops": stops, "angle": ang, "style": estilo}
    if opacidades:
        g["opacityStops"] = opacidades
    return {"gradient": g}


def vertical(arriba, abajo, medio=None):
    """Degradado vertical; con PhotoCraft el stop 0 es el de abajo."""
    stops = [[0, abajo], [1, arriba]]
    if medio:
        stops = [[0, abajo], [0.5, medio], [1, arriba]]
    return degradado(stops, 90)


# ---------------------------------------------------------------------------------------------
# Capas
# ---------------------------------------------------------------------------------------------

def forma(pc, path, fill, nombre, trazo=None):
    if "subpaths" not in path:
        path = camino(path)
    return pc.run("shape.create", kind="path", path=path, fill=fill, stroke=trazo, name=nombre)["layer"]


def formas(pc, subs, fill, nombre, trazo=None, opacidad=1.0, maximo=4000):
    """Como forma(), pero reparte muchos subtrazados en varias capas (PhotoCraft admite 4096 nudos)."""
    capas, lote, nudos = [], [], 0
    for s in subs + [None]:
        k = len(s["knots"]) if s else 0
        if s is None or (lote and nudos + k > maximo):
            if lote:
                c = pc.run("shape.create", kind="path", path=camino(*lote), fill=fill, stroke=trazo, name=nombre)["layer"]
                if opacidad < 1:
                    props(pc, c, opacity=opacidad)
                capas.append(c)
            lote, nudos = [], 0
        if s is not None:
            lote.append({k2: v for k2, v in s.items() if k2 != "op"})
            nudos += k
    return capas


def props(pc, capa, **kw):
    pc.run("layer.setProps", layer=capa, **kw)


def recortar(pc, capa):
    pc.run("layer.createClippingMask", layer=capa)


def difuminar(pc, capa, radio):
    pc.run("layer.rasterize.shape", layer=capa)
    pc.run("layer.select", layer=capa)
    pc.run("filter.blur.gaussianBlur", radius=max(0.3, radio))


def luz(pc, path, color, radio=0, opacidad=1.0, modo=None, recorte=True, nombre="luz"):
    """Mancha de color (luz o sombra) difuminada y recortada a la capa de debajo."""
    capa = forma(pc, path, color, nombre)
    if radio:
        difuminar(pc, capa, radio)
    if recorte:
        recortar(pc, capa)
    kw = {"opacity": opacidad}
    if modo:
        kw["blend"] = modo
    props(pc, capa, **kw)
    return capa


def contorno(pc, capa, ancho, color=CONTORNO):
    pc.run("layer.layerStyle.stroke", layer=capa, size=max(1, round(ancho, 1)), position="outside",
           color=color, opacity=100)


def volumen(pc, capa, s, oscuro, claro="#FFF2DC", fuerza=1.0):
    """Sombra interior abajo (multiplicar) y luz de borde arriba (trama). Ángulo 90 = borde inferior."""
    pc.run("layer.layerStyle.innerShadow", layer=capa, color=oscuro, blend="multiply",
           opacity=round(55 * fuerza), angle=90, distance=max(1, round(16 * s)), size=max(1, round(34 * s)), choke=0)
    pc.run("layer.layerStyle.innerShadow", layer=capa, color=claro, blend="screen",
           opacity=round(70 * fuerza), angle=-90, distance=max(1, round(9 * s)), size=max(1, round(14 * s)),
           choke=0, add=True)


def sombra(pc, capa, s, color=NOCHE, opacidad=45, distancia=14, tam=26):
    pc.run("layer.layerStyle.dropShadow", layer=capa, color=color, opacity=opacidad, angle=90,
           distance=max(1, round(distancia * s)), size=max(1, round(tam * s)), blend="multiply")


# ---------------------------------------------------------------------------------------------
# Ajolote
# ---------------------------------------------------------------------------------------------

CABEZA = [(0, -212), (122, -206), (216, -180), (280, -126), (305, -48), (300, 42), (270, 122), (208, 180),
          (110, 212), (0, 222), (-110, 212), (-208, 180), (-270, 122), (-300, 42), (-305, -48), (-280, -126),
          (-216, -180), (-122, -206)]

# Branquias del lado izquierdo: base (oculta tras la cabeza), punta y comba hacia abajo.
BRANQUIAS = [
    ((-288, -12), (-492, -40), 34, 0.92),
    ((-262, -84), (-468, -214), 40, 1.0),
    ((-196, -150), (-322, -352), 46, 1.0),
]


def branquia_camino(P, base, punta, comba, s, largo=1.0, lobulos=True):
    b = P(*base)
    pt = P(*punta)
    pt = (b[0] + (pt[0] - b[0]) * largo, b[1] + (pt[1] - b[1]) * largo)
    d = unit((pt[0] - b[0], pt[1] - b[1]))
    n = (-d[1], d[0])
    if n[1] < 0:
        n = (-n[0], -n[1])
    m = ((b[0] + pt[0]) / 2 + n[0] * comba * s, (b[1] + pt[1]) / 2 + n[1] * comba * s)

    def curva(t):
        return bez2(b, m, pt, t)

    def radio(t):
        return (27 - 10 * t) * s

    subs = [poligono(tubo_pts(curva, radio, 36))]
    if lobulos:
        for t, lg, rr in ((0.30, 20, 11), (0.47, 25, 12.5), (0.64, 27, 13), (0.80, 25, 12.5), (0.93, 18, 11)):
            p = curva(t)
            q = curva(min(1, t + 0.02))
            tg = unit((q[0] - p[0], q[1] - p[1]))
            for lado in (-1, 1):
                nn = (-tg[1] * lado, tg[0] * lado)
                a = math.radians(42)
                dl = unit((nn[0] * math.cos(a) + tg[0] * math.sin(a), nn[1] * math.cos(a) + tg[1] * math.sin(a)))
                r = radio(t)
                p0 = (p[0] + dl[0] * r * 0.2, p[1] + dl[1] * r * 0.2)
                p1 = (p[0] + dl[0] * (r + lg * s), p[1] + dl[1] * (r + lg * s))
                subs.append(capsula(p0, 8.5 * s, p1, rr * s))
    return camino(*subs), b, pt, curva


def branquias(pc, P, s, simple=False, contorno_px=None):
    """Seis branquias en abanico, de magenta (base) a naranja (punta), detrás de la cabeza."""
    cw = contorno_px if contorno_px is not None else 8.5 * s
    for lado in (-1, 1):
        for base, punta, comba, largo in BRANQUIAS:
            bx, by = base
            px_, py_ = punta
            if lado > 0:
                bx, px_ = -bx, -px_
            path, b, pt, curva = branquia_camino(P, (bx, by), (px_, py_), comba, s, largo, lobulos=not simple)
            capa = forma(pc, path, degradado([[0, MAGENTA], [0.45, ROSA], [1, NARANJA]], angulo(b, pt)), "branquia")
            contorno(pc, capa, cw)
            if simple:
                continue
            volumen(pc, capa, s * 0.7, "#9E0F5A", "#FFE7C2", 0.9)
            # Vena clara a lo largo del tallo: da brillo y volumen.
            vena = poligono(tubo_pts(lambda t: curva(0.18 + 0.74 * t), lambda t: (6.5 - 2.5 * t) * s, 24))
            luz(pc, vena, "#FFD9B0", 2.5 * s, 0.55, "Screen", nombre="vena")


def cara(pc, P, s, detalle=True):
    # Ojos: base oscura, reflejo violeta abajo, dos brillos.
    for ex in (-118, 118):
        ojo = forma(pc, elipse(P(ex, -8), 41 * s, 45 * s), vertical("#4A2675", TINTA), "ojo")
        if detalle:
            luz(pc, elipse(P(ex, 24), 30 * s, 17 * s), VIOLETA, 6 * s, 0.85, "Screen", nombre="iris")
        luz(pc, circulo(P(ex - 13, -25), 15 * s), "#FFFFFF", 0, 1.0, nombre="brillo")
        luz(pc, circulo(P(ex + 15, 12), 6.5 * s), "#FFFFFF", 0, 0.9, nombre="brillo")
    # Orificios nasales y sonrisa.
    if detalle:
        for nx in (-24, 24):
            c = forma(pc, elipse(P(nx, 40), 6.5 * s, 4.5 * s), "#D9468C", "nariz")
            props(pc, c, opacity=0.75)
    sonrisa = {"subpaths": [{"closed": False, "knots": [
        {"anchor": r2(P(-66, 66)), "in": r2(P(-66, 66)), "out": r2(P(-40, 106)), "smooth": False},
        {"anchor": r2(P(66, 66)), "in": r2(P(40, 106)), "out": r2(P(66, 66)), "smooth": False}]}]}
    pc.run("shape.create", kind="path", path=sonrisa, fill=None,
           stroke={"width": round(11 * s, 2), "color": TINTA, "cap": "round", "join": "round"}, name="sonrisa")


def cabeza(pc, cx, cy, s, con_branquias=True):
    """Cabeza completa: branquias, cabeza con volumen, mejillas, brillos y cara."""
    def P(x, y):
        return (cx + x * s, cy + y * s)

    if con_branquias:
        branquias(pc, P, s)
    capa = forma(pc, camino(suave([P(x, y) for x, y in CABEZA])), vertical(PIEL_ALTA, PIEL_BAJA), "cabeza")
    contorno(pc, capa, 10 * s)
    volumen(pc, capa, s, "#D63D86")
    # Sombra suave abajo, luz arriba, mejillas y brillo especular (recortados a la cabeza).
    luz(pc, elipse(P(0, 190), 330 * s, 110 * s), "#EE4F98", 42 * s, 0.5, "Multiply", nombre="sombra")
    luz(pc, elipse(P(-10, -150), 215 * s, 62 * s), "#FFFFFF", 30 * s, 0.5, "Screen", nombre="luz alta")
    for mx in (-172, 172):
        luz(pc, elipse(P(mx, 62), 52 * s, 29 * s), ROSA, 13 * s, 0.6, nombre="mejilla")
    luz(pc, elipse(P(-150, -146), 50 * s, 19 * s, -18), "#FFFFFF", 3 * s, 0.85, nombre="especular")
    luz(pc, circulo(P(-88, -170), 9 * s), "#FFFFFF", 2 * s, 0.75, nombre="especular")
    cara(pc, P, s)
    return capa


# ---------------------------------------------------------------------------------------------
# Logo (1024 × 1024): ajolote asomado al agua con el sol detrás
# ---------------------------------------------------------------------------------------------

def capas_superiores(pc):
    return [L["id"] for L in pc.call("doc.inspect", {})["layers"]]


def agrupar(pc, antes, nombre):
    """Agrupa las capas de primer nivel creadas después de `antes` (lista de ids)."""
    nuevas = [i for i in capas_superiores(pc) if i not in antes]
    pc.run("layer.select", layer=nuevas[0])
    for i in nuevas[1:]:
        pc.run("layer.select", layer=i, mode="add")
    return pc.run("layer.groupLayers", name=nombre)["layer"]


def pegatina(pc, grupo, s, borde=PIEL_ALTA, brillo=ROSA):
    """Borde claro fino por fuera del contorno y un halo rosa: despega la figura de fondos oscuros."""
    pc.run("layer.layerStyle.stroke", layer=grupo, size=max(1, round(5 * s, 1)), position="outside", color=borde,
           opacity=85)
    pc.run("layer.layerStyle.outerGlow", layer=grupo, color=brillo, opacity=45, size=max(1, round(34 * s)),
           spread=0)


def trazo(pc, pts, color, ancho, opacidad=1.0, recorte=True, nombre="trazo", cerrado=False, guiones=None):
    """Línea suave (abierta) por los puntos, recortada a la capa de debajo; `guiones` la hace punteada
    (en múltiplos del ancho)."""
    nudos = []
    n = len(pts)
    for i, (x, y) in enumerate(pts):
        a, b = pts[max(0, i - 1)], pts[min(n - 1, i + 1)]
        dx, dy = (b[0] - a[0]) / 6, (b[1] - a[1]) / 6
        nudos.append({"anchor": r2((x, y)), "in": r2((x - dx, y - dy)), "out": r2((x + dx, y + dy)), "smooth": True})
    capa = pc.run("shape.create", kind="path", path={"subpaths": [{"closed": cerrado, "knots": nudos}]}, fill=None,
                  stroke={"width": round(ancho, 2), "color": color, "cap": "round", "join": "round",
                          **({"dashes": guiones} if guiones else {})},
                  name=nombre)["layer"]
    if recorte:
        recortar(pc, capa)
    if opacidad < 1:
        props(pc, capa, opacity=opacidad)
    return capa


# Silueta del mando (mitad derecha, de arriba al centro de abajo); la izquierda es su espejo.
MANDO_DERECHA = [(512, 662), (600, 659), (684, 668), (742, 686), (784, 714), (810, 756), (824, 806), (828, 856),
                 (816, 900), (784, 926), (742, 928), (708, 906), (682, 868), (650, 836), (596, 826)]


def mando_silueta(M):
    der = MANDO_DERECHA
    izq = [(1024 - x, y) for x, y in reversed(der[1:])]
    return [M(x, y) for x, y in der + [(512, 824)] + izq]


def boton_3d(pc, M, s, c, r, claro, oscuro, nombre="boton"):
    """Botón redondo con volumen: degradado, contorno fino, sombra, borde oscuro abajo y brillos."""
    b = forma(pc, circulo(M(*c), r * s), vertical(claro, oscuro), nombre)
    contorno(pc, b, 2.6 * s, "#120C2A")
    sombra(pc, b, s, "#05030F", 70, 3.5, 4)
    luz(pc, elipse(M(c[0] + r * 0.1, c[1] + r * 0.62), r * 0.95 * s, r * 0.5 * s), "#3A0A2A", 2.5 * s, 0.35, "Multiply",
        nombre="borde")
    luz(pc, elipse(M(c[0] - r * 0.22, c[1] - r * 0.36), r * 0.55 * s, r * 0.34 * s, -20), "#FFFFFF", 1.8 * s, 0.75,
        nombre="brillo")
    luz(pc, circulo(M(c[0] + r * 0.42, c[1] - r * 0.05), r * 0.13 * s), "#FFFFFF", 0, 0.6, nombre="destello")
    return b


def hueco(pc, M, s, c, r, nombre="hueco"):
    """Cavidad redonda en la carcasa: más oscura, con sombra interior arriba y reflejo abajo."""
    h = forma(pc, circulo(M(*c), r * s), vertical("#0E0A22", "#1E1748"), nombre)
    pc.run("layer.layerStyle.innerShadow", layer=h, color="#000000", blend="multiply", opacity=80, angle=90,
           distance=max(1, round(4 * s)), size=max(1, round(9 * s)), choke=0)
    luz(pc, elipse(M(c[0], c[1] + r * 0.78), r * 0.8 * s, r * 0.22 * s), "#9C8AF0", 3 * s, 0.45, "Screen",
        nombre="reflejo")
    pc.run("layer.layerStyle.stroke", layer=h, size=max(1, round(2.2 * s, 1)), position="outside",
           color="#6A58C8", opacity=55)
    return h


def mando(pc, M, s):
    """Mando genérico (de ninguna marca) con volumen: carcasa índigo con gatillos, cruceta y botones en sus
    huecos, palancas cóncavas, barra de luz rosa y botones de menú."""
    # Gatillos (L/R) asomando por detrás.
    for lado in (-1, 1):
        g = [(512 + lado * (512 - x), y) for x, y in ((262, 704), (270, 672), (304, 650), (360, 641), (408, 646),
                                                      (424, 664), (418, 690))]
        gat = forma(pc, camino(suave([M(x, y) for x, y in g])), vertical("#6656B8", "#2C2268"), "gatillo")
        contorno(pc, gat, 8 * s)
        luz(pc, elipse(M(512 + lado * 168, 652), 50 * s, 7 * s), "#FFFFFF", 2.5 * s, 0.45, "Screen",
            nombre="brillo gatillo")
    # Carcasa.
    cuerpo = forma(pc, camino(suave(mando_silueta(M))), vertical("#4A3BA2", "#1E1650", "#33287E"), "mando")
    contorno(pc, cuerpo, 9 * s)
    pc.run("layer.layerStyle.innerShadow", layer=cuerpo, color="#07041A", blend="multiply", opacity=75, angle=90,
           distance=max(1, round(12 * s)), size=max(1, round(30 * s)), choke=0)
    pc.run("layer.layerStyle.innerShadow", layer=cuerpo, color="#C9B8FF", blend="screen", opacity=60, angle=-90,
           distance=max(1, round(5 * s)), size=max(1, round(8 * s)), choke=0, add=True)
    # Empuñaduras más oscuras y un brillo largo en el canto de arriba.
    for lado in (-1, 1):
        luz(pc, elipse(M(512 + lado * 262, 900), 80 * s, 52 * s, lado * 20), "#07041A", 16 * s, 0.55, "Multiply",
            nombre="empuñadura")
    brillo = [(300, 694), (392, 676), (512, 670), (632, 676), (724, 694), (700, 706), (512, 688), (324, 706)]
    luz(pc, suave([M(x, y) for x, y in brillo]), "#FFFFFF", 4 * s, 0.3, "Screen", nombre="canto")
    luz(pc, elipse(M(512, 742), 150 * s, 60 * s), "#8B78F0", 30 * s, 0.25, "Screen", nombre="panel")
    # Cruceta en su hueco.
    hueco(pc, M, s, (372, 754), 54, "hueco cruceta")
    cx_, cy_ = M(372, 754)
    brazo, ancho = 42 * s, 15.5 * s
    cruz = pc.run("shape.create", kind="roundedRect", rect=[round(cx_ - brazo, 2), round(cy_ - ancho, 2),
                                                            round(2 * brazo, 2), round(2 * ancho, 2)],
                  radii=round(6 * s, 2), fill=vertical("#F2EDFF", "#AE9CEB"), name="cruceta")["layer"]
    pc.run("shape.create", kind="roundedRect", rect=[round(cx_ - ancho, 2), round(cy_ - brazo, 2),
                                                     round(2 * ancho, 2), round(2 * brazo, 2)],
           radii=round(6 * s, 2), addTo=cruz, op="combine")
    contorno(pc, cruz, 2.6 * s, "#120C2A")
    sombra(pc, cruz, s, "#05030F", 75, 4, 5)
    volumen(pc, cruz, s * 0.35, "#5B48B8", "#FFFFFF", 0.9)
    for ang in (0, 90, 180, 270):
        a = math.radians(ang)
        d = (math.cos(a), math.sin(a))
        n = (-d[1], d[0])
        p = (372 + d[0] * 30, 754 + d[1] * 30)
        tri = [M(p[0] + d[0] * 6, p[1] + d[1] * 6), M(p[0] - d[0] * 3 + n[0] * 6, p[1] - d[1] * 3 + n[1] * 6),
               M(p[0] - d[0] * 3 - n[0] * 6, p[1] - d[1] * 3 - n[1] * 6)]
        t = forma(pc, poligono(tri), "#7E6BD0", "flecha")
        props(pc, t, opacity=0.8)
    luz(pc, circulo(M(372, 754), 7 * s), "#7E6BD0", 2 * s, 0.7, "Multiply", nombre="centro cruceta")
    # Botones de colores (sin símbolos) en su hueco.
    hueco(pc, M, s, (652, 754), 66, "hueco botones")
    for (dx, dy), (claro, oscuro) in (((0, -36), ("#8FF0FC", "#0FA2C2")), ((36, 0), ("#FFA3CC", "#D81F76")),
                                      ((0, 36), ("#FFEAB0", "#EFA92F")), ((-36, 0), ("#FFC892", "#EC7618"))):
        boton_3d(pc, M, s, (652 + dx, 754 + dy), 17.5, claro, oscuro)
    # Palancas: hueco, base y casquete cóncavo con anillo.
    for x in (446, 578):
        hueco(pc, M, s, (x, 814), 42, "hueco palanca")
        luz(pc, elipse(M(x + 2, 826), 30 * s, 14 * s), "#000000", 6 * s, 0.6, recorte=False, nombre="sombra palanca")
        base = forma(pc, circulo(M(x, 808), 32 * s), vertical("#7766D2", "#2A2068"), "palanca")
        contorno(pc, base, 2.6 * s, "#120C2A")
        tapa = forma(pc, circulo(M(x, 805), 23 * s), vertical("#271E62", "#6A59C6"), "palanca tapa")
        pc.run("layer.layerStyle.innerShadow", layer=tapa, color="#05030F", blend="multiply", opacity=70,
               angle=90, distance=max(1, round(3 * s)), size=max(1, round(6 * s)), choke=0)
        anillo = pc.run("shape.create", kind="ellipse", rect=[*r2(M(x - 27.5, 780.5)), round(55 * s, 2),
                                                              round(55 * s, 2)], fill=None,
                        stroke={"width": round(2.2 * s, 2), "color": "#A898F5", "dashes": [1.2, 1.6],
                                "cap": "round"}, name="estrías")["layer"]
        props(pc, anillo, opacity=0.55)
        luz(pc, elipse(M(x - 12, 790), 13 * s, 6 * s, -30), "#FFFFFF", 2 * s, 0.6, recorte=False,
            nombre="brillo palanca")
    # Centro: barra de luz, dos botones de menú, botón central y rejilla del altavoz.
    f = forma(pc, capsula(M(484, 698), 5 * s, M(540, 698), 5 * s), "#FF7AB4", "barra de luz")
    pc.run("layer.layerStyle.outerGlow", layer=f, color=ROSA, opacity=85, size=max(1, round(16 * s)))
    for lado in (-1, 1):
        x0 = 512 + lado * 62
        m = forma(pc, capsula(M(x0 - lado * 9, 734 - 4), 5 * s, M(x0 + lado * 9, 734 + 4), 5 * s),
                  vertical("#D9CCFF", "#8E7CD6"), "menú")
        contorno(pc, m, 2 * s, "#120C2A")
        sombra(pc, m, s, "#05030F", 70, 2, 3)
    h = forma(pc, circulo(M(512, 758), 13 * s), vertical("#2A2068", "#120C2A"), "botón central")
    pc.run("layer.layerStyle.stroke", layer=h, size=max(1, round(2.5 * s, 1)), position="outside", color=VIOLETA,
           opacity=90)
    pc.run("layer.layerStyle.outerGlow", layer=h, color=VIOLETA, opacity=55, size=max(1, round(8 * s)))
    luz(pc, circulo(M(512, 758), 5 * s), "#FFB8D8", 1.5 * s, 0.9, recorte=False, nombre="luz central")
    for i, dx in enumerate((-14, -4.7, 4.7, 14)):
        for dy in (0, 9):
            if dy and i in (0, 3):
                continue
            d = forma(pc, circulo(M(512 + dx, 786 + dy), 2.6 * s), "#0A0720", "altavoz")
            props(pc, d, opacity=0.85)
    return cuerpo


def gorro(pc, P, s, ang=6.0):
    """Gorrito de hélice: copa de gajos azul, rojo y amarillo con costuras, y encima una hélice de dos
    aspas (azul y roja) con centro amarillo. Un poco ladeado; las branquias asoman por los lados.
    `P` es el espacio de la cabeza (ancho 600, origen en su centro)."""
    ca, sa = math.cos(math.radians(ang)), math.sin(math.radians(ang))
    piv = (0, -160)

    def G(x, y):
        x, y = x - piv[0], y - piv[1]
        return P(piv[0] + x * ca - y * sa, piv[1] + x * sa + y * ca)

    # Copa: media esfera vista de frente y un poco desde arriba. phi = azimut (0 = de frente),
    # th = altura (0 = borde, 90 = cima).
    R, H, yb, ry = 254, 178, -150, 24

    def local(phi, th):
        f, t = math.radians(phi), math.radians(th)
        return (R * math.sin(f) * math.cos(t), yb + ry * math.cos(f) * math.cos(t) - H * math.sin(t))

    def punto(phi, th):
        return G(*local(phi, th))

    def meridiano(phi, desde=0, hasta=90, n=24):
        return [punto(phi, desde + (hasta - desde) * i / n) for i in range(n + 1)]

    def borde(a, b, n=24):
        return [punto(a + (b - a) * i / n, 0) for i in range(n + 1)]

    silueta = meridiano(-90) + meridiano(90, 90, 0)[1:] + borde(90, -90)[1:-1]
    copa = forma(pc, poligono(silueta), "#1A1340", "gorro")
    contorno(pc, copa, 8.5 * s)
    gajos = (((-90, -30), ("#6FA8FF", "#1F55C9")), ((-30, 30), ("#FF7C82", "#D21F3C")),
             ((30, 90), ("#FFEC94", "#F7BC28")))
    for (a, b), (claro, oscuro) in gajos:
        pts = borde(a, b) + meridiano(b)[1:] + meridiano(a, 90, 0)[1:-1]
        g = forma(pc, poligono(pts), vertical(claro, oscuro), "gajo")
        recortar(pc, g)
    # Costuras: línea oscura y pespunte claro al lado.
    for phi in (-30, 30):
        trazo(pc, meridiano(phi, 0, 88, 16), CONTORNO, 4 * s, 0.85, nombre="costura")
        lado = 1 if phi > 0 else -1
        p = meridiano(phi + lado * 7, 4, 80, 16)
        trazo(pc, p, "#FFFFFF", 2.6 * s, 0.7, nombre="pespunte", guiones=[2.2, 2.6])
    # Volumen: sombra abajo y a la derecha, luz arriba a la izquierda.
    luz(pc, elipse(G(0, -138), 300 * s, 46 * s), "#2B0F3F", 22 * s, 0.3, "Multiply", nombre="sombra gorro")
    luz(pc, elipse(G(210, -220), 70 * s, 130 * s, 20), "#7A2A10", 40 * s, 0.14, "Multiply", nombre="sombra lado")
    luz(pc, elipse(G(-96, -282), 74 * s, 30 * s, -28), "#FFFFFF", 14 * s, 0.55, "Screen", nombre="luz gorro")
    luz(pc, elipse(G(-120, -262), 22 * s, 8 * s, -30), "#FFFFFF", 2 * s, 0.8, nombre="especular gorro")

    # Hélice: botón en la cima, eje, aspas y centro.
    cima = local(0, 90)
    boton = forma(pc, elipse(G(cima[0], cima[1] + 4), 22 * s, 9 * s), vertical("#FFE47A", "#E39A12"), "botón")
    contorno(pc, boton, 5.5 * s)
    eje = forma(pc, capsula(G(cima[0], cima[1] + 2), 8 * s, G(cima[0], cima[1] - 44), 7 * s),
                vertical("#F4F1FA", "#9C94B4"), "eje")
    contorno(pc, eje, 5 * s)
    hub = (cima[0], cima[1] - 50)
    giro = -10.0  # las aspas no van del todo horizontales: parece que giran
    cg, sg = math.cos(math.radians(giro)), math.sin(math.radians(giro))

    def H_(u, v):
        return G(hub[0] + u * cg - v * sg, hub[1] + u * sg + v * cg)

    # Estela del giro: dos arcos que rodean las puntas de las aspas.
    for a0, a1 in ((148, 206), (-28, 30)):
        arco = [H_(204 * math.cos(math.radians(a)), 40 * math.sin(math.radians(a))) for a in range(a0, a1 + 1, 4)]
        trazo(pc, arco, "#FFFFFF", 4.5 * s, 0.6, recorte=False, nombre="giro")
    aspa = [(12, -5), (56, -14), (108, -20), (150, -17), (172, -3), (166, 9), (140, 15), (100, 17), (56, 12),
            (12, 5)]
    for lado, (claro, oscuro) in ((-1, ("#7DB3FF", "#1F55C9")), (1, ("#FF8A8F", "#C81E36"))):
        pts = [H_(lado * u, v) for u, v in aspa]
        a = forma(pc, suave(pts), vertical(claro, oscuro), "aspa")
        contorno(pc, a, 6 * s)
        luz(pc, suave([H_(lado * u, v) for u, v in ((40, -8), (100, -14), (150, -11), (100, -6))]), "#FFFFFF",
            2 * s, 0.6, nombre="brillo aspa")
        luz(pc, suave([H_(lado * u, v) for u, v in ((40, 8), (110, 14), (160, 6), (110, 6))]), "#2B0F3F",
            3 * s, 0.3, "Multiply", nombre="sombra aspa")
    centro = forma(pc, elipse(H_(0, 0), 19 * s, 14 * s), vertical("#FFE47A", "#E39A12"), "centro hélice")
    contorno(pc, centro, 6 * s)
    luz(pc, elipse(H_(-5, -5), 7 * s, 4 * s), "#FFFFFF", 1.5 * s, 0.85, nombre="brillo centro")
    return copa


def mascota(pc, cx, cy, s=1.0, sombra_suelo=True):
    """Ajolote de cuerpo entero con un mando. (cx, cy) = centro del dibujo de 1024; s = escala."""
    def M(x, y):
        return (cx + (x - 512) * s, cy + (y - 512) * s)

    piel = vertical(PIEL_ALTA, PIEL_BAJA)
    antes = capas_superiores(pc)
    # Cola con aleta: sale por detrás del cuerpo y se curva hacia arriba.
    def cola(t):
        return bez3(M(590, 900), M(720, 985), M(880, 960), M(905, 790), t)

    aleta = forma(pc, poligono(tubo_pts(cola, lambda t: (76 - 50 * t) * s, 40)),
                  degradado([[0, "#FFE6F1"], [1, "#FFC4DD"]], 90), "aleta")
    contorno(pc, aleta, 7 * s)
    # Radios de la aleta.
    for i in range(1, 9):
        t = i / 9.5
        p = cola(t)
        q = cola(min(1, t + 0.01))
        tg = unit((q[0] - p[0], q[1] - p[1]))
        nn = (-tg[1], tg[0])
        w0, w1 = (54 - 50 * t) * s, (74 - 50 * t) * s
        for lado in (-1, 1):
            a = (p[0] + nn[0] * w0 * lado, p[1] + nn[1] * w0 * lado)
            b = (p[0] + nn[0] * (w1 - 3 * s) * lado + tg[0] * 6 * s, p[1] + nn[1] * (w1 - 3 * s) * lado + tg[1] * 6 * s)
            r = forma(pc, capsula(a, 1.6 * s, b, 1.2 * s), ROSA_SUAVE, "radio")
            recortar(pc, r)
            props(pc, r, opacity=0.7)
    c = forma(pc, poligono(tubo_pts(cola, lambda t: (54 - 48 * t) * s, 40)), piel, "cola")
    volumen(pc, c, s * 0.8, "#D63D86")
    # Patas traseras con dedos.
    for lado in (-1, 1):
        x = 512 + lado * 104
        for dx in (-30, -10, 10, 30):
            d = forma(pc, elipse(M(x + dx * 1.1 + lado * 6, 968 + abs(dx) * 0.2), 12 * s, 15 * s), PIEL_BAJA, "dedo")
            contorno(pc, d, 6 * s)
        p = forma(pc, elipse(M(x, 940), 60 * s, 38 * s), piel, "pata")
        contorno(pc, p, 8 * s)
    # Cuerpo en forma de pera.
    cuerpo = [(0, -236), (108, -222), (172, -160), (200, -56), (204, 52), (180, 134), (112, 182), (0, 198),
              (-112, 182), (-180, 134), (-204, 52), (-200, -56), (-172, -160), (-108, -222)]
    cu = forma(pc, camino(suave([M(512 + x, 760 + y) for x, y in cuerpo])), piel, "cuerpo")
    contorno(pc, cu, 10 * s)
    volumen(pc, cu, s, "#D63D86")
    luz(pc, elipse(M(512, 835), 120 * s, 105 * s), VIENTRE, 20 * s, 0.85, nombre="vientre")
    luz(pc, elipse(M(512, 575), 220 * s, 70 * s), "#D63D86", 24 * s, 0.45, "Multiply", nombre="sombra cabeza")
    # El mando va a la altura de la barriga.
    e = 0.78

    def Mc(x, y):
        return M(512 + (x - 512) * e, 806 + (y - 780) * e)

    # Brazos: salen de los hombros, se abren en el codo y bajan a las empuñaduras (por detrás del mando).
    for lado in (-1, 1):
        h0, cc, h1 = M(512 + lado * 170, 628), M(512 + lado * 270, 742), Mc(512 + lado * 262, 866)
        b = forma(pc, poligono(tubo_pts(lambda t: bez2(h0, cc, h1, t), lambda t: (34 - 6 * t) * s, 30)), piel, "brazo")
        contorno(pc, b, 8 * s)
        volumen(pc, b, s * 0.6, "#D63D86")
    # Cabeza (con branquias) y el gorrito de hélice encima.
    hx, hy = M(512, 405)
    hs = 0.78 * s
    cabeza(pc, hx, hy, hs)
    gorro(pc, lambda x, y: (hx + x * hs, hy + y * hs), hs)
    mando(pc, Mc, s * e)
    # Manos: agarran las empuñaduras por fuera; el pulgar descansa junto a la cruceta y a los botones.
    for lado in (-1, 1):
        gx, gy = Mc(512 + lado * 268, 874)
        p0, p1 = Mc(512 + lado * 252, 846), Mc(512 + lado * 204, 806)
        pulgar = forma(pc, capsula(p0, 17 * s, p1, 14.5 * s), vertical(PIEL_ALTA, PIEL_BAJA), "pulgar")
        contorno(pc, pulgar, 6.5 * s)
        volumen(pc, pulgar, s * 0.4, "#D63D86")
        luz(pc, elipse((p1[0] - lado * 3 * s, p1[1] - 4 * s), 7 * s, 5 * s, -lado * 40), "#FFFFFF", 1.5 * s, 0.75,
            nombre="uña")
        mano = forma(pc, elipse((gx, gy), 41 * s, 36 * s, lado * 18), piel, "mano")
        contorno(pc, mano, 8 * s)
        volumen(pc, mano, s * 0.6, "#D63D86")
        for k in (-1, 0, 1):
            y0 = gy + k * 13 * s + 6 * s
            trazo(pc, [(gx - lado * 42 * s, y0), (gx - lado * 30 * s, y0 - 1 * s), (gx - lado * 20 * s, y0 - 3 * s)],
                  "#C2306F", 3.6 * s, 0.7, nombre="dedo")
    grupo = agrupar(pc, antes, "mascota")
    pegatina(pc, grupo, s)
    if sombra_suelo:
        luz(pc, elipse(M(512, 990), 240 * s, 18 * s), NOCHE, 12 * s, 0.35, recorte=False, nombre="sombra suelo")
        pc.run("layer.moveTo", layer=capas_superiores(pc)[0], target=grupo, position="below")
    return grupo


def estrellas(pc, caja, n, semilla, evitar=None, rmax=2.6):
    rnd = random.Random(semilla)
    x0, y0, w, h = caja
    for _ in range(n):
        for _intento in range(20):
            x, y = x0 + rnd.random() * w, y0 + rnd.random() * h
            if not evitar or not evitar(x, y):
                break
        r = 0.9 + rnd.random() ** 2 * (rmax - 0.9)
        c = forma(pc, circulo((x, y), r), "#FFFFFF", "estrella")
        recortar(pc, c)
        props(pc, c, opacity=round(0.35 + rnd.random() * 0.55, 2))


def destello(c, r, grosor=0.22):
    """Estrella de cuatro puntas (brillo)."""
    pts = []
    for k in range(8):
        a = math.pi / 4 * k - math.pi / 2
        rr = r if k % 2 == 0 else r * grosor
        pts.append((c[0] + math.cos(a) * rr, c[1] + math.sin(a) * rr))
    return suave(pts, 0.08)


def icono_chico(pc, n, sol=None):
    """Icono simplificado para 16–32 px, dibujado en su tamaño real (retícula de 32)."""
    u = n / 32
    sol = (n >= 32) if sol is None else sol

    def U(x, y):
        return (x * u, y * u)

    linea = {16: 1.0, 24: 1.2, 32: 1.4}.get(n, 1.4 * u)
    base = pc.run("shape.create", kind="roundedRect", rect=[0, 0, n, n], radii=round(7.5 * u, 2),
                  fill=degradado([[0, "#C2388F"], [0.45, "#5B2486"], [1, "#24154F"]]), name="baldosa")
    if sol:
        c = forma(pc, circulo(U(16, 15), 9.5 * u), degradado([[0, "#FF6A8E"], [0.5, NARANJA], [1, AMARILLO]]), "sol")
        recortar(pc, c)
    # Branquias: tres cápsulas por lado con la punta más gruesa.
    for lado in (-1, 1):
        for (x0, y0), (x1, y1), r0, r1 in (((8.5, 20.5), (1.9, 20.0), 1.3, 2.0),
                                           ((8.5, 17.5), (2.4, 13.4), 1.3, 2.0),
                                           ((10.0, 15.0), (5.6, 8.2), 1.3, 2.0)):
            if lado > 0:
                x0, x1 = 32 - x0, 32 - x1
            g = forma(pc, capsula(U(x0, y0), r0 * u, U(x1, y1), r1 * u),
                      degradado([[0, MAGENTA], [1, NARANJA]], angulo(U(x0, y0), U(x1, y1))), "branquia")
            contorno(pc, g, linea)
    s = 23.5 * u / 610

    def P(x, y):
        return (16 * u + x * s, 20.6 * u + y * s)

    cab = forma(pc, camino(suave([P(x, y) for x, y in CABEZA])), vertical(PIEL_ALTA, ROSA_SUAVE), "cabeza")
    contorno(pc, cab, linea)
    ojo_r = {16: 1.3, 24: 1.8, 32: 2.3}.get(n, 2.3 * u)
    for ex in (-6.0, 6.0):
        forma(pc, circulo(U(16 + ex, 20.2), ojo_r), TINTA, "ojo")
        if n >= 24:
            forma(pc, circulo(U(16 + ex - 0.7, 19.4), 0.85 * u), "#FFFFFF", "brillo")
    if n >= 24:
        for ex in (-8.6, 8.6):
            m = forma(pc, elipse(U(16 + ex, 23.2), 1.6 * u, 0.9 * u), ROSA, "mejilla")
            props(pc, m, opacity=0.8)
        sonrisa = {"subpaths": [{"closed": False, "knots": [
            {"anchor": r2(U(14.2, 23.2)), "in": r2(U(14.2, 23.2)), "out": r2(U(14.9, 24.6)), "smooth": False},
            {"anchor": r2(U(17.8, 23.2)), "in": r2(U(17.1, 24.6)), "out": r2(U(17.8, 23.2)), "smooth": False}]}]}
        pc.run("shape.create", kind="path", path=sonrisa, fill=None,
               stroke={"width": round(0.95 * u, 2), "color": TINTA, "cap": "round"}, name="sonrisa")
    return base["layer"]


# ---------------------------------------------------------------------------------------------
# Escenario: palmeras, texto
# ---------------------------------------------------------------------------------------------

def hoja_palma(p0, c, p1, ancho, dientes=11):
    """Hoja de palmera a contraluz: borde superior liso y foliolos colgando por debajo."""
    n = dientes * 2
    arriba, abajo = [], []
    for i in range(n + 1):
        t = i / n
        p = bez2(p0, c, p1, t)
        q = bez2(p0, c, p1, min(1, t + 0.01)) if t < 1 else p
        if t >= 1:
            q2 = bez2(p0, c, p1, 0.99)
            tg = unit((p[0] - q2[0], p[1] - q2[1]))
        else:
            tg = unit((q[0] - p[0], q[1] - p[1]))
        nn = (-tg[1], tg[0])
        if nn[1] < 0:
            nn = (-nn[0], -nn[1])  # normal hacia abajo
        w = ancho * math.sin(math.pi * min(t, 0.999)) ** 0.7
        arriba.append((p[0] - nn[0] * w * 0.45, p[1] - nn[1] * w * 0.45))
        f = 2.3 if i % 2 else 0.5
        adelante = ancho * 0.9 if i % 2 else 0
        abajo.append((p[0] + nn[0] * w * f + tg[0] * adelante, p[1] + nn[1] * w * f + tg[1] * adelante))
    return arriba + list(reversed(abajo))


def fronda(p0, c, p1, largo, rnd, foliolos=20):
    """Hoja de palmera: nervio que se afina y foliolos finos que cuelgan hacia la punta."""
    subs = [poligono(tubo_pts(lambda t: bez2(p0, c, p1, t), lambda t: largo * (0.016 - 0.012 * t), 16, tapas=False))]
    for i in range(foliolos):
        t = 0.1 + 0.86 * (i + 0.5) / foliolos
        p = bez2(p0, c, p1, t)
        q = bez2(p0, c, p1, min(1.0, t + 0.01))
        tg = unit((q[0] - p[0], q[1] - p[1]))
        nn = (-tg[1], tg[0])
        if nn[1] < 0:
            nn = (-nn[0], -nn[1])
        perfil = math.sin(math.pi * min(0.98, t)) ** 0.6
        for lado, peso in ((1, 1.0), (-1, 0.62)):
            L = largo * 0.2 * perfil * peso * rnd.uniform(0.85, 1.1)
            v = unit((nn[0] * lado * 0.75 + tg[0] * 0.55, nn[1] * lado * 0.75 + tg[1] * 0.55 + 0.55))
            ancho = largo * 0.011 * (1.2 - 0.5 * t)
            punta = (p[0] + v[0] * L, p[1] + v[1] * L)
            subs.append(poligono([(p[0] - tg[0] * ancho * 1.6, p[1] - tg[1] * ancho * 1.6),
                                  (p[0] + tg[0] * ancho * 1.6, p[1] + tg[1] * ancho * 1.6), punta]))
    return subs


def palmera_camino(base, alto, inclina, s=1.0, semilla=0, hojas=9, grosor=13):
    rnd = random.Random(semilla)
    cima = (base[0] + inclina * alto, base[1] - alto)
    ctrl = (base[0] + inclina * alto * 0.1, base[1] - alto * 0.55)
    subs = [poligono(tubo_pts(lambda t: bez2(base, ctrl, cima, t), lambda t: (grosor - grosor * 0.45 * t) * s, 30))]
    for i in range(hojas):
        a = math.radians(-196 + 212 * (i + 0.5) / hojas + rnd.uniform(-9, 9))
        L = alto * rnd.uniform(0.40, 0.54)
        d = (math.cos(a), math.sin(a))
        caida = L * (0.22 + 0.42 * abs(d[0]))
        tip = (cima[0] + d[0] * L, cima[1] + d[1] * L * 0.75 + caida)
        c = (cima[0] + d[0] * L * 0.55, cima[1] + d[1] * L * 0.55 - L * 0.16)
        subs += fronda(cima, c, tip, L, rnd, 16 if alto < 250 else 22)
    for k in range(3):
        subs.append(circulo((cima[0] + (k - 1) * 9 * s, cima[1] + 10 * s + (k % 2) * 5 * s), 7 * s))
    return camino(*subs)


def palmera(pc, base, alto, inclina, s=1.0, color=SILUETA, semilla=0, hojas=9, opacidad=1.0, recorte=False,
            grosor=13):
    capas = formas(pc, palmera_camino(base, alto, inclina, s, semilla, hojas, grosor)["subpaths"], color, "palmera")
    for capa in capas:
        if recorte:
            recortar(pc, capa)
        if opacidad < 1:
            props(pc, capa, opacity=opacidad)
    return capas[-1]


def texto(pc, x, y, txt, tam, color, fuente="Inter", peso=None, ancho_max=None, tracking=None, nombre=None):
    """Texto de una línea con la línea base en y; se reduce si pasa de ancho_max."""
    t = pc.run("type.create", x=x, y=y, text=txt, font=fuente, size=tam, color=color, name=nombre or txt[:24])["layer"]
    estilo = {}
    if peso:
        estilo["weight"] = peso
    if tracking is not None:
        estilo["tracking"] = tracking
    if estilo:
        pc.run("type.setStyle", layer=t, **estilo)
    if ancho_max:
        w = ancho_texto(pc, t)
        if w > ancho_max:
            pc.run("type.setStyle", layer=t, size=round(tam * ancho_max / w, 2))
    return t


def ancho_texto(pc, capa):
    info = pc.run("type.info", layer=capa)
    return max(l["x1"] - l["x0"] for l in info["lines"]) * info.get("pxPerPt", 1.0)


def wordmark(pc, x, y, tam, nombre="Axolot"):
    """«Axolot» en Rubik con degradado de atardecer, relieve ciruela y halo rosa."""
    t = texto(pc, x, y, nombre, tam, TEXTO, "Rubik", 700, tracking=-12, nombre="wordmark")
    pc.run("layer.layerStyle.gradientOverlay", layer=t, stops=[[0, ROSA], [0.5, NARANJA], [1, AMARILLO]], angle=90)
    pc.run("layer.layerStyle.stroke", layer=t, size=max(1, round(tam * 0.025, 1)), position="outside", color=CONTORNO)
    pc.run("layer.layerStyle.dropShadow", layer=t, color=CONTORNO, opacity=100, angle=90, blend="normal",
           distance=max(1, round(tam * 0.055)), size=0, spread=0)
    pc.run("layer.layerStyle.outerGlow", layer=t, color=ROSA, opacity=40, size=max(1, round(tam * 0.22)))
    return t


def sol_franjas(c, r, desde=-0.55, n=7):
    """Sol de atardecer con franjas horizontales huecas en la mitad baja."""
    subs = [circulo(c, r)]
    for i in range(n):
        f = desde + (1 - desde) * (i / n) ** 0.85
        h = r * (0.022 + 0.014 * i)
        subs.append(rect(c[0] - r - 2, c[1] + f * r, 2 * r + 4, h, op="subtract"))
    return camino(*subs)


def reflejo(pc, Q, y0, cx, ancho, filas, semilla, grosor=5.0, recorte=True, opacidad=0.85):
    """Reflejo del sol en el agua: trazos horizontales rotos que se estrechan hacia abajo."""
    rnd = random.Random(semilla)
    y = y0
    for i in range(filas):
        w = ancho * (1 - 0.82 * i / max(1, filas - 1))
        g = grosor * (1 - 0.45 * i / max(1, filas - 1))
        col = AMARILLO if i < 2 else (NARANJA if i < filas * 0.55 else ROSA)
        x = cx - w / 2 + rnd.uniform(-8, 8)
        fin = cx + w / 2 + rnd.uniform(-8, 8)
        cortes = sorted(rnd.uniform(x + 20, fin - 20) for _ in range(rnd.choice((1, 2))))
        tramos, a = [], x
        for c in cortes:
            tramos.append((a, c - rnd.uniform(5, 14)))
            a = c + rnd.uniform(5, 14)
        tramos.append((a, fin))
        for a, b in tramos:
            if b - a < 6:
                continue
            f = forma(pc, capsula(Q(a, y), g / 2 * Q(1, 0)[0], Q(b, y), g / 2 * Q(1, 0)[0]), col, "reflejo")
            if recorte:
                recortar(pc, f)
            props(pc, f, opacity=round(opacidad - 0.5 * opacidad * i / max(1, filas - 1), 2))
        y += 15 + 2.6 * i


def logo(pc, lado=1024):
    """Dibuja el logo en un documento abierto de lado × lado."""
    k = lado / 1024

    def Q(x, y):
        return (x * k, y * k)

    m, L, rad = 60 * k, 904 * k, 208 * k
    horizonte = 742 * k
    cielo = degradado([[0, "#FFB35C"], [0.25, NARANJA], [0.36, CIELO_4], [0.52, CIELO_3], [0.74, CIELO_2],
                       [1, CIELO_1]])
    base = pc.run("shape.create", kind="roundedRect", rect=[m, m, L, L], radii=rad, fill=cielo, name="baldosa")
    baldosa = base["path"]["subpaths"][0]
    # Halo y sol con franjas (los huecos dejan ver el cielo).
    luz(pc, circulo(Q(512, 480), 300 * k), "#FF7A7A", 70 * k, 0.4, nombre="halo")
    sol = forma(pc, sol_franjas(Q(512, 470), 222 * k, -0.6, 8), degradado([[0, "#FF6A8E"], [0.45, NARANJA],
                                                                              [1, "#FFE9A3"]]), "sol")
    recortar(pc, sol)
    # Nubes finas a los lados.
    for (x0, x1, y, r0, r1, c, o) in ((96, 330, 352, 3, 8, "#8A2F95", 0.8), (720, 940, 330, 7, 2.5, "#8A2F95", 0.75),
                                      (150, 290, 404, 2, 5, "#B6378F", 0.6), (760, 900, 416, 5, 2, "#B6378F", 0.6)):
        n = forma(pc, camino(capsula(Q(x0, y), r0 * k, Q(x1, y), r1 * k)), c, "nube")
        recortar(pc, n)
        props(pc, n, opacity=o)
    estrellas(pc, (90 * k, 90 * k, 844 * k, 230 * k), 34, 7,
              evitar=lambda x, y: math.hypot(x - 512 * k, y - 470 * k) < 270 * k)
    for (x, y, r) in ((196, 186, 13), (838, 236, 10), (700, 128, 8)):
        d = forma(pc, camino(destello(Q(x, y), r * k)), "#FFF1D6", "destello")
        recortar(pc, d)
        props(pc, d, opacity=0.9)
    # Brillo del horizonte.
    luz(pc, elipse(Q(512, horizonte / k), 470 * k, 34 * k), AMARILLO, 26 * k, 0.55, "Screen", nombre="horizonte")

    # El ajolote.
    cabeza(pc, 512 * k, 604 * k, 0.75 * k)

    # Agua delante (baldosa ∩ franja inferior), algo translúcida arriba para ver la barbilla.
    forma(pc, camino(baldosa, rect(0, horizonte, lado, lado, op="intersect")),
          degradado([[0, "#0E0926"], [0.5, "#24145A"], [0.86, "#5B2482"], [1, "#A2368A"]], 90,
                    opacidades=[[0, 1], [0.8, 0.97], [1, 0.9]]), "agua")
    # Línea de luz en el horizonte, resplandor bajo el sol y reflejo en trazos rotos.
    luz(pc, elipse(Q(512, horizonte / k + 4), 470 * k, 14 * k), AMARILLO, 12 * k, 0.5, "Screen", nombre="brillo agua")
    luz(pc, elipse(Q(512, horizonte / k + 110), 190 * k, 120 * k), NARANJA, 50 * k, 0.28, "Screen", nombre="resplandor")
    reflejo(pc, Q, horizonte / k + 40, 512, 380, 9, 5, grosor=6)
    # Ondas alrededor de la barbilla.
    for rx, ry, w, o in ((248, 15, 5, 0.9), (300, 26, 3.5, 0.5)):
        arco = {"subpaths": [{"closed": False, "knots": [
            {"anchor": r2(Q(512 - rx, horizonte / k)), "in": r2(Q(512 - rx, horizonte / k)),
             "out": r2(Q(512 - rx, horizonte / k + ry * 1.33)), "smooth": True},
            {"anchor": r2(Q(512 + rx, horizonte / k)), "in": r2(Q(512 + rx, horizonte / k + ry * 1.33)),
             "out": r2(Q(512 + rx, horizonte / k)), "smooth": True}]}]}
        a = pc.run("shape.create", kind="path", path=arco, fill=None,
                   stroke={"width": round(w * k, 2), "color": ROSA_SUAVE, "cap": "round"}, name="onda")["layer"]
        recortar(pc, a)
        props(pc, a, opacity=o)
    # Borde de cristal de la baldosa.
    borde = pc.run("shape.create", kind="roundedRect", rect=[m, m, L, L], radii=rad, fill=None,
                   stroke={"width": round(4 * k, 2), "color": "#FFFFFF", "align": "inside"}, name="borde")["layer"]
    props(pc, borde, opacity=0.16)
    return base["layer"]
