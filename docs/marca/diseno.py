"""Drawing helpers for Axolot's raster brand art made with PhotoCraft (the backgrounds in
escenas.py and the Steam images in steam.py), "Vice" palette.

Everything is vector (shape layers) except the soft lights and shadows, which are rasterized and
blurred. The axolotl itself is no longer drawn here: it comes from docs/marca/vectorizar.
"""
import math
import random

from paleta import AMARILLO, CONTORNO, NARANJA, ROSA, SILUETA, TEXTO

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


# ---------------------------------------------------------------------------------------------
# Logo (1024 × 1024): ajolote asomado al agua con el sol detrás
# ---------------------------------------------------------------------------------------------

def capas_superiores(pc):
    return [L["id"] for L in pc.call("doc.inspect", {})["layers"]]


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

