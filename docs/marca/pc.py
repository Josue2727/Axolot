"""Cliente mínimo del servidor de PhotoCraft (photocraft-cli serve, JSON por líneas)."""
import json, subprocess, sys

EXE = r"C:\Program Files\ArtCraft\PhotoCraft\photocraft-cli.exe"


class PC:
    def __init__(self, carpeta):
        self.p = subprocess.Popen(
            [EXE, "serve", "--automation-write-root", carpeta, "--automation-read-root", carpeta],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            text=True, encoding="utf-8", bufsize=1)
        self.n = 0

    def call(self, method, params=None):
        self.n += 1
        self.p.stdin.write(json.dumps({"id": self.n, "method": method, "params": params or {}}) + "\n")
        self.p.stdin.flush()
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise RuntimeError("servidor cerrado: " + self.p.stderr.read()[:2000])
            r = json.loads(line)
            if r.get("id") == self.n:
                if "error" in r and r["error"]:
                    raise RuntimeError(f"{method}: {r['error']}")
                return r.get("result")

    def run(self, cmd, **params):
        return self.call("engine.execute", {"command": cmd, "params": params})

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(10)
        except Exception:
            self.p.kill()


if __name__ == "__main__":
    pc = PC(sys.argv[1])
    print(json.dumps(pc.call("methods"), indent=1)[:4000])
    pc.close()
