"""Writes a release's notes: the banner, a download table built from the files the release has
(one row per machine, one column per system, like RustDesk's), other ways to install, and then
the changes from docs/releases/<version>.md.

    python3 scripts/release-notes.py <version> <folder with the release files> <changes.md>

Prints the notes. Only links to files that are really in the folder; a missing build leaves its
cell empty.
"""
import os
import re
import sys

REPO = "https://github.com/Josue2727/Axolot"
BANNER = "https://raw.githubusercontent.com/Josue2727/Axolot/main/docs/marca/banner-1280x640.png"

# Rows: (label, x86-64 or Arm names used in the file names).
MAQUINAS = [
    ("x86-64 (64-bit)", {"win": "", "winzip": "win64", "linux": "x86_64", "deb": "amd64"}),
    ("ARM64 (AArch64)", {"win": "arm64-", "winzip": "winarm64", "linux": "aarch64", "deb": "arm64"}),
]
COLUMNAS = ["Windows", "Debian / Ubuntu", "Fedora / openSUSE", "Arch / CachyOS", "Flatpak", "AppImage",
            "Any Linux"]


def celdas(archivos, version, m):
    """The links of one row, column by column."""

    def hay(patron):
        r = re.compile(patron)
        return sorted(a for a in archivos if r.fullmatch(a))

    v = re.escape(version)
    win = [("EXE", rf"axolot-{m['win']}setup-{v}\.exe"), ("MSI", rf"axolot-{m['win']}setup-{v}\.msi"),
           ("Portable", rf"axolot-{m['winzip']}-portable-{v}\.zip")]
    columnas = [
        win,
        [(".deb", rf"axolot_{re.escape(version.replace('-', '~'))}_{m['deb']}\.deb")],
        [(".rpm", rf"axolot-.*\.{m['linux']}\.rpm")],
        [(".pkg.tar.zst", rf"axolot-bin-.*-{m['linux']}\.pkg\.tar\.zst")],
        [(".flatpak", rf"axolot-linux-{m['linux']}\.flatpak")],
        [("AppImage", rf"Axolot-{v}-{m['linux']}\.AppImage")],
        [(".tar.gz", rf"axolot-{v}-linux-{m['linux']}\.tar\.gz")],
    ]
    fila = []
    for enlaces in columnas:
        partes = []
        for texto, patron in enlaces:
            for a in hay(patron)[:1]:
                partes.append(f"[{texto}]({REPO}/releases/download/{version}/{a})")
        fila.append(" · ".join(partes))
    return fila


def main():
    version, carpeta, cambios = sys.argv[1:4]
    archivos = set(os.listdir(carpeta))
    filas = [(etiqueta, celdas(archivos, version, m)) for etiqueta, m in MAQUINAS]
    filas = [(e, c) for e, c in filas if any(c)]
    # Columns that no row has are left out.
    usadas = [i for i in range(len(COLUMNAS)) if any(c[i] for _, c in filas)]

    out = [f'<p align="center"><img src="{BANNER}" width="640" alt="Axolot: Remote Play for PS5, PS4 and Xbox, '
           'plus any console through a capture card"></p>', ""]
    out.append("| Machine | " + " | ".join(COLUMNAS[i] for i in usadas) + " |")
    out.append("| --- " * (len(usadas) + 1) + "|")
    for etiqueta, c in filas:
        out.append(f"| {etiqueta} | " + " | ".join(c[i] for i in usadas) + " |")
    out.append("")

    otras = [f"[pacman repository](https://github.com/Josue2727/pacman-axolot)",
             f"[Scoop](https://github.com/Josue2727/scoop-axolot)"]
    if "instalar.sh" in archivos:
        otras.append(f"[install script]({REPO}#download) for any distribution")
    fuente = f"axolot-{version}-fuente.tar.gz"
    if fuente in archivos:
        otras.append(f"[source code]({REPO}/releases/download/{version}/{fuente}) with its Cargo dependencies")
    out.append("**More ways to install:** " + " · ".join(otras) + ".")
    if "SHA256SUMS.txt" in archivos:
        out.append(f"Check any file against [SHA256SUMS.txt]({REPO}/releases/download/{version}/SHA256SUMS.txt).")
    out += ["", "---", ""]
    out.append(open(cambios, encoding="utf-8").read().strip())
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    print("\n".join(out))


main()
