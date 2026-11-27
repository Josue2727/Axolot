"""Empaqueta PNG en un .ico multi-tamaño (entradas PNG de 32 bits, como acepta Windows Vista+)."""
import struct


def medidas_png(datos):
    if datos[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("no es PNG")
    return struct.unpack(">II", datos[16:24])


def empaquetar(pngs, destino):
    """pngs: lista de bytes PNG cuadrados. Se ordenan de mayor a menor."""
    entradas = sorted(((medidas_png(p)[0], p) for p in pngs), reverse=True)
    for lado, p in entradas:
        w, h = medidas_png(p)
        if w != h or not 1 <= w <= 256:
            raise ValueError(f"tamaño no válido para .ico: {w}x{h}")
    cab = struct.pack("<HHH", 0, 1, len(entradas))
    desp = 6 + 16 * len(entradas)
    dirs, datos = b"", b""
    for lado, p in entradas:
        b = 0 if lado == 256 else lado
        dirs += struct.pack("<BBBBHHII", b, b, 0, 0, 1, 32, len(p), desp + len(datos))
        datos += p
    with open(destino, "wb") as f:
        f.write(cab + dirs + datos)
