"""Marca de Axolot dibujada con PhotoCraft: ajolote azulejo (cobalto #60A5FA + oro #F9D77E)."""
import math

AZUL_CLARO = "#93C5FD"
AZUL = "#60A5FA"
COBALTO = "#3B82F6"
ORO = "#F9D77E"
ORO_OSCURO = "#E9A93A"
TINTA = "#0B1736"
NOCHE_ARRIBA = "#173B82"
NOCHE_ABAJO = "#0A1A40"
ADORNO = "#2E5CB8"


def suave(puntos, t=1 / 6):
    """Curva cerrada suave (Catmull-Rom → Bézier) por los puntos dados."""
    n = len(puntos)
    nudos = []
    for i, (x, y) in enumerate(puntos):
        a, b = puntos[(i - 1) % n], puntos[(i + 1) % n]
        dx, dy = (b[0] - a[0]) * t, (b[1] - a[1]) * t
        nudos.append({"anchor": [x, y], "in": [x - dx, y - dy], "out": [x + dx, y + dy], "smooth": True})
    return {"closed": True, "knots": nudos}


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


def capsula(p0, r0, p1, r1):
    h = envolvente(circulo_pts(p0, r0, 56) + circulo_pts(p1, r1, 56))
    return {"closed": True, "knots": [[round(x, 2), round(y, 2)] for x, y in h]}


def circulo(c, r):
    return {"closed": True, "knots": [[round(x, 2), round(y, 2)] for x, y in circulo_pts(c, r, 48)]}


def camino(*subs):
    out = []
    for i, s in enumerate(subs):
        s = dict(s)
        if i:
            s["op"] = "combine"
        out.append(s)
    return {"subpaths": out, "fillRule": "nonzero"}


def degradado(arriba, abajo, medio=None):
    # PhotoCraft (como Photoshop): ángulo 90 va de abajo (0) a arriba (1).
    stops = [[0, abajo], [1, arriba]]
    if medio:
        stops = [[0, abajo], [0.5, medio], [1, arriba]]
    return {"gradient": {"stops": stops, "angle": 90, "style": "linear"}}


def rama(base, ang, largo, r0, r1, s):
    """Una branquia: tallo que engorda hacia la punta, con flecos arriba."""
    d = (math.cos(math.radians(ang)), math.sin(math.radians(ang)))
    punta = (base[0] + d[0] * largo * s, base[1] + d[1] * largo * s)
    subs = [capsula(base, r0 * s, punta, r1 * s)]
    # Perpendicular hacia arriba (y negativa).
    n = (-d[1], d[0])
    if n[1] > 0:
        n = (-n[0], -n[1])
    for t in (0.42, 0.62, 0.82):
        r = (r0 + (r1 - r0) * t) * s
        c = (base[0] + d[0] * largo * s * t + n[0] * r * 0.95, base[1] + d[1] * largo * s * t + n[1] * r * 0.95)
        subs.append(circulo(c, r * 0.62))
    return camino(*subs)


def ajolote(pc, cx, cy, s=1.0, sombra=True):
    """Ajolote de frente centrado en (cx, cy); s = escala (1 → cabeza de 560 px de ancho)."""

    def P(x, y):
        return [round(cx + (x - 512) * s, 2), round(cy + (y - 560) * s, 2)]

    # Branquias (detrás de la cabeza): tres por lado, en abanico.
    for lado in (-1, 1):
        for (bx, by), ang, largo, r0, r1 in (
            ((338, 470), -128, 205, 20, 34),
            ((312, 535), -160, 188, 20, 34),
            ((318, 608), 170, 160, 18, 30),
        ):
            base = P(512 + lado * (512 - bx), by)
            a = ang if lado < 0 else 180 - ang
            pc.run("shape.create", kind="path", path=rama(base, a, largo, r0, r1, s),
                   fill=degradado(ORO, ORO_OSCURO), name="branquia")

    cabeza = [(512, 352), (640, 362), (738, 410), (792, 500), (786, 600), (730, 690), (620, 748),
              (512, 760), (404, 748), (294, 690), (238, 600), (232, 500), (286, 410), (384, 362)]
    r = pc.run("shape.create", kind="path", path=camino(suave([P(x, y) for x, y in cabeza])),
               fill=degradado(AZUL_CLARO, COBALTO, AZUL), name="cabeza")
    if sombra:
        pc.run("layer.layerStyle.dropShadow", layer=r["layer"], color="#050B1F", opacity=45,
               angle=90, distance=round(12 * s), size=round(28 * s))

    # Manchitas en la frente.
    for (x, y), rad in (((462, 424), 13), ((512, 404), 16), ((562, 424), 13)):
        pc.run("shape.create", kind="ellipse", rect=[*P(x - rad, y - rad), round(2 * rad * s, 2), round(2 * rad * s, 2)],
               fill="#DBEAFE", name="mancha")
    # Mejillas.
    for x in (372, 652):
        q = pc.run("shape.create", kind="ellipse", rect=[*P(x - 40, 598), round(80 * s, 2), round(38 * s, 2)],
                   fill="#F6A8C8", name="mejilla")
        pc.run("layer.setProps", layer=q["layer"], opacity=0.9)
    # Ojos con brillo.
    for x in (402, 622):
        pc.run("shape.create", kind="ellipse", rect=[*P(x - 30, 510), round(60 * s, 2), round(60 * s, 2)],
               fill=TINTA, name="ojo")
        pc.run("shape.create", kind="ellipse", rect=[*P(x - 19, 518), round(20 * s, 2), round(20 * s, 2)],
               fill="#FFFFFF", name="brillo")
    # Sonrisa.
    sonrisa = {"subpaths": [{"closed": False, "knots": [
        {"anchor": P(456, 612), "in": P(456, 612), "out": P(478, 652), "smooth": False},
        {"anchor": P(568, 612), "in": P(546, 652), "out": P(568, 612), "smooth": False}]}]}
    pc.run("shape.create", kind="path", path=sonrisa, fill=None,
           stroke={"width": round(14 * s, 2), "color": TINTA, "cap": "round", "join": "round"}, name="sonrisa")


def azulejo(pc, x, y, lado, radio):
    """Baldosa de fondo (noche cobalto) con rosetas de azulejo en las esquinas."""
    t = pc.run("shape.create", kind="roundedRect", rect=[x, y, lado, lado], radii=radio,
               fill=degradado(NOCHE_ARRIBA, NOCHE_ABAJO), name="azulejo")
    k = lado / 904
    for ex, ey in ((x, y), (x + lado, y), (x, y + lado), (x + lado, y + lado)):
        for rr, w in ((178, 14), (128, 6)):
            a = pc.run("shape.create", kind="ellipse", rect=[ex - rr * k, ey - rr * k, 2 * rr * k, 2 * rr * k],
                       fill=None, stroke={"width": w * k, "color": ADORNO}, name="roseta")
            pc.run("layer.createClippingMask", layer=a["layer"])
            pc.run("layer.setProps", layer=a["layer"], opacity=0.6)
        # Cuentas entre los dos anillos (el borde las corta).
        for g in range(24):
            ang = math.radians(7.5 + 15 * g)
            c = (ex + math.cos(ang) * 153 * k, ey + math.sin(ang) * 153 * k)
            b = pc.run("shape.create", kind="path", path=camino(circulo(c, 7 * k)), fill=ADORNO, name="cuenta")
            pc.run("layer.createClippingMask", layer=b["layer"])
            pc.run("layer.setProps", layer=b["layer"], opacity=0.6)
    m = 30 * k
    borde = pc.run("shape.create", kind="roundedRect", rect=[x + m, y + m, lado - 2 * m, lado - 2 * m],
                   radii=radio - m, fill=None, stroke={"width": 5 * k, "color": "#4A7BDB"}, name="filete")
    pc.run("layer.setProps", layer=borde["layer"], opacity=0.45)
    return t


def mando(pc, cx, cy, s=1.0):
    """Mando genérico (no es de ninguna marca) sujetado por dos manitas."""
    def P(x, y):
        return [round(cx + (x - 512) * s, 2), round(cy + (y - 780) * s, 2)]
    silueta = [(300, 690), (410, 668), (512, 680), (614, 668), (724, 690), (792, 770), (804, 870), (764, 912),
               (702, 892), (640, 832), (512, 826), (384, 832), (322, 892), (260, 912), (220, 870), (232, 770)]
    r = pc.run("shape.create", kind="path", path=camino(suave([P(x, y) for x, y in silueta])),
               fill=degradado("#1D3F8F", "#0D2050"), stroke={"width": round(6 * s, 2), "color": "#4A7BDB"}, name="mando")
    pc.run("layer.layerStyle.dropShadow", layer=r["layer"], color="#050B1F", opacity=40, angle=90,
           distance=round(10 * s), size=round(22 * s))
    # Cruceta.
    for w, h in ((92, 30), (30, 92)):
        pc.run("shape.create", kind="roundedRect", rect=[*P(384 - w / 2, 762 - h / 2), round(w * s, 2), round(h * s, 2)],
               radii=round(8 * s, 2), fill="#DBEAFE", name="cruceta")
    # Botones.
    for (x, y), c in (((640, 724), ORO), ((684, 762), AZUL), ((640, 800), AZUL_CLARO), ((596, 762), "#F6A8C8")):
        pc.run("shape.create", kind="ellipse", rect=[*P(x - 18, y - 18), round(36 * s, 2), round(36 * s, 2)],
               fill=c, name="boton")
    # Manitas en las empuñaduras.
    for x in (262, 762):
        pc.run("shape.create", kind="ellipse", rect=[*P(x - 46, 816), round(92 * s, 2), round(80 * s, 2)],
               fill=degradado(AZUL, COBALTO), name="mano")


def mascota(pc, cx, cy, s=1.0):
    """Ajolote jugando: cuerpo, cabeza y mando. (cx, cy) = centro del dibujo de 1024."""
    def P(x, y):
        return [round(cx + (x - 512) * s, 2), round(cy + (y - 512) * s, 2)]
    cuerpo = [(512, 600), (650, 640), (720, 760), (700, 900), (512, 950), (324, 900), (304, 760), (374, 640)]
    pc.run("shape.create", kind="path", path=camino(suave([P(x, y) for x, y in cuerpo])),
           fill=degradado(AZUL, COBALTO), name="cuerpo")
    ajolote(pc, P(512, 452)[0], P(512, 452)[1], 0.82 * s)
    mando(pc, P(512, 780)[0], P(512, 780)[1], 0.9 * s)


def fondo_azulejos(pc, ancho, alto, paso=160):
    """Fondo noche con la trama de azulejo: rosetas en cada cruce de baldosas."""
    pc.run("shape.create", kind="rect", rect=[0, 0, ancho, alto], fill=degradado(NOCHE_ARRIBA, NOCHE_ABAJO), name="fondo")
    for i in range(ancho // paso + 1):
        for j in range(alto // paso + 1):
            ex, ey = i * paso, j * paso
            for rr, w in ((56, 6), (34, 3)):
                a = pc.run("shape.create", kind="ellipse", rect=[ex - rr, ey - rr, 2 * rr, 2 * rr], fill=None,
                           stroke={"width": w, "color": ADORNO}, name="roseta")
                pc.run("layer.setProps", layer=a["layer"], opacity=0.16)
            b = pc.run("shape.create", kind="path", path=camino(*[
                capsula((ex, ey), 3, (ex + 22 * math.cos(math.radians(45 + 90 * g)), ey + 22 * math.sin(math.radians(45 + 90 * g))), 9)
                for g in range(4)]), fill=ADORNO, name="flor")
            pc.run("layer.setProps", layer=b["layer"], opacity=0.16)
