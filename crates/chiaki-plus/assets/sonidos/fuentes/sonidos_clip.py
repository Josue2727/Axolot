r"""Sonidos de «clip guardado» para Axolot, hechos con SoundCraft (soundcraft-cli).

Tres versiones originales con el estilo de un aviso de clip: corto, brillante y de
confirmación. Cada una queda como sesión .scraft (para abrirla y retocarla en SoundCraft) y
como WAV de 16 bits a 44,1 kHz con el pico en -6 dBFS.

Uso (SoundCraft 0.20.1, https://github.com/storytold/soundcraft):
    set SOUNDCRAFT_CLI=C:\ruta\a\soundcraft-cli.exe
    python sonidos_clip.py
Los WAV quedan en la carpeta de arriba (assets/sonidos), que es lo que incluye Axolot.
"""

import json
import os
import subprocess
from pathlib import Path

CLI = os.environ.get("SOUNDCRAFT_CLI", "soundcraft-cli")
AQUI = Path(__file__).resolve().parent
SALIDA = AQUI / "salida"
DESTINO = AQUI.parent
PICO = -6.0
# 120 bpm y 480 ticks por negra: 1 tick ≈ 1,04 ms.
MS = 480 / 500


def ticks(ms):
    return round(ms * MS)


VERSIONES = {
    # Dos notas que suben una quinta, seno con un brillo de triángulo una octava arriba.
    "1-destello": {
        "synth": {
            "osc1_wave": 2, "osc2_wave": 3, "osc2_semitones": 12, "osc2_detune": 4,
            "osc_mix": 70, "cutoff": 9000, "resonance": 10, "filter_env_amount": 20,
            "filter_attack": 1, "filter_decay": 120, "filter_sustain": 40, "filter_release": 150,
            "amp_attack": 1, "amp_decay": 150, "amp_sustain": 0, "amp_release": 140,
            "velocity": 40, "level": 80,
        },
        "notas": [(81, 0, 90, 105), (88, 70, 160, 115)],
        "reverb": {"mix": 18, "pre_delay": 10, "decay": 0.8, "size": 45, "damping": 7000,
                   "diffusion": 80, "width": 100, "low_cut": 300},
        "largo": 0.70,
    },
    # Un «bwip» que sube (pulso filtrado con portamento) y un ping alto encima.
    "2-burbuja": {
        "synth": {
            "osc1_wave": 1, "osc2_wave": 2, "osc2_semitones": 12, "osc2_detune": 0,
            "osc_mix": 55, "cutoff": 1400, "resonance": 35, "filter_env_amount": 70,
            "filter_attack": 1, "filter_decay": 90, "filter_sustain": 10, "filter_release": 80,
            "amp_attack": 1, "amp_decay": 120, "amp_sustain": 20, "amp_release": 110,
            "glide": 45, "velocity": 40, "level": 80,
        },
        "notas": [(72, 0, 60, 100), (79, 40, 90, 110), (84, 120, 130, 100)],
        "reverb": {"mix": 12, "pre_delay": 5, "decay": 0.6, "size": 35, "damping": 6000,
                   "diffusion": 75, "width": 100, "low_cut": 250},
        "largo": 0.65,
    },
    # Arpegio rápido de tres notas (do mayor arriba), triángulo con seno, más aire.
    "3-cristal": {
        "synth": {
            "osc1_wave": 3, "osc2_wave": 2, "osc2_semitones": 12, "osc2_detune": 6,
            "osc_mix": 65, "cutoff": 11000, "resonance": 8, "filter_env_amount": 15,
            "filter_attack": 1, "filter_decay": 200, "filter_sustain": 50, "filter_release": 200,
            "amp_attack": 1, "amp_decay": 220, "amp_sustain": 0, "amp_release": 200,
            "velocity": 40, "level": 80,
        },
        "notas": [(84, 0, 120, 100), (88, 45, 140, 108), (91, 90, 220, 118)],
        "reverb": {"mix": 25, "pre_delay": 12, "decay": 1.2, "size": 55, "damping": 8000,
                   "diffusion": 85, "width": 100, "low_cut": 350},
        "largo": 0.85,
    },
}


def correr(args):
    r = subprocess.run([CLI, *args], capture_output=True, text=True, encoding="utf-8", timeout=120)
    if r.returncode != 0:
        raise SystemExit(f"soundcraft-cli falló:\n{r.stdout}\n{r.stderr}")
    return r.stdout


def sesion(v, volumen_db):
    cmds = [
        ("track.new", {"kind": "instrument", "name": "Clip", "format": "stereo",
                       "instrument": "subtractive_synth"}),
        ("mix.instrument", {"track": "Clip", "plugin": "subtractive_synth", "params": v["synth"]}),
        ("mix.insert", {"track": "Clip", "slot": 0, "plugin": "plate_reverb", "params": v["reverb"]}),
        ("mix.volume", {"track": "Clip", "db": volumen_db}),
        ("midi.new_clip", {"track": "Clip", "start": 0, "length": 48000}),
    ]
    for tono, desde, dura, fuerza in v["notas"]:
        cmds.append(("midi.note_add", {"clip": 2, "pitch": tono, "start_ticks": ticks(desde),
                                       "length_ticks": ticks(dura), "velocity": fuerza}))
    args = ["run"]
    for c, p in cmds:
        args += ["--cmd", f"{c}={json.dumps(p)}"]
    return args


def pico_de(salida):
    for linea in salida.splitlines():
        if linea.startswith("{") and "peak_db" in linea:
            return json.loads(linea)["peak_db"]
    raise SystemExit("no encontré el pico del bounce")


def main():
    SALIDA.mkdir(exist_ok=True)
    for nombre, v in VERSIONES.items():
        crudo = SALIDA / f"{nombre}-48k.wav"
        # Primera pasada para medir el pico; la segunda con el volumen que lo deja en PICO.
        pico = pico_de(correr(sesion(v, 0.0) + ["--bounce", str(crudo), "--start", "0",
                                                "--end", str(v["largo"])]))
        ganancia = max(-24.0, min(12.0, PICO - pico))
        salida = correr(sesion(v, ganancia) + ["--bounce", str(crudo), "--start", "0",
                                               "--end", str(v["largo"]),
                                               "--save", str(SALIDA / f"{nombre}.scraft")])
        final = DESTINO / f"clip-{nombre.split('-', 1)[1]}.wav"
        correr(["convert", str(crudo), str(final), "--bit-depth", "16", "--rate", "44100"])
        info = json.loads(correr(["info", str(final)]))
        print(f"{nombre}: pico {pico:.1f} → {pico_de(salida):.1f} dBFS (ganancia {ganancia:+.1f} dB), "
              f"{info['seconds']:.2f} s, {final.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
