"""Cliente mínimo del servidor de PhotoCraft (photocraft-cli serve, JSON por líneas).

Uso: PC(carpeta) abre una sesión que puede leer y escribir en `carpeta`.
PC(escritura, lectura=[...]) permite varias raíces de lectura.
"""
import json, os, subprocess, sys, tempfile

EXE = os.environ.get("PHOTOCRAFT_CLI", r"C:\Program Files\ArtCraft\PhotoCraft\photocraft-cli.exe")


class PC:
    def __init__(self, escritura, lectura=None):
        args = [EXE, "serve", "--automation-write-root", escritura]
        for r in (lectura or [escritura]):
            args += ["--automation-read-root", r]
        # stderr a un archivo temporal: una tubería sin leer podría bloquear el servidor.
        self.err = tempfile.TemporaryFile(mode="w+b")
        self.p = subprocess.Popen(
            args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.err,
            text=True, encoding="utf-8", bufsize=1)
        self.n = 0

    def _stderr(self):
        self.err.seek(0)
        return self.err.read()[-2000:].decode("utf-8", "replace")

    def call(self, method, params=None):
        self.n += 1
        self.p.stdin.write(json.dumps({"id": self.n, "method": method, "params": params or {}}) + "\n")
        self.p.stdin.flush()
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise RuntimeError(f"servidor cerrado durante {method}: {self._stderr()}")
            r = json.loads(line)
            if r.get("id") == self.n:
                if "error" in r and r["error"]:
                    raise RuntimeError(f"{method}: {r['error']}")
                return r.get("result")

    def run(self, cmd, **params):
        return self.call("engine.execute", {"command": cmd, "params": params})

    # Atajos de documento.
    def nuevo(self, ancho, alto, fondo="transparent"):
        return self.call("doc.new", {"width": ancho, "height": alto, "background": fondo})

    def abrir(self, ruta):
        return self.call("doc.open", {"path": ruta})

    def guardar(self, ruta):
        os.makedirs(os.path.dirname(ruta), exist_ok=True)
        return self.call("doc.save", {"path": ruta})

    def cerrar_doc(self):
        return self.call("doc.close", {})

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(30)
        except Exception:
            self.p.kill()


if __name__ == "__main__":
    pc = PC(sys.argv[1])
    print(json.dumps(pc.call("methods"), indent=1)[:4000])
    pc.close()
