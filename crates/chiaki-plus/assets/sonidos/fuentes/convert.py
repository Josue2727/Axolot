"""Makes the three clip sounds from Kenney's CC0 sound packs (the .ogg files next to this script).

Each one becomes a 16-bit, 44.1 kHz stereo WAV with its peak at -6 dBFS (like a custom sound
copied by Axolot) and a short silent tail, so the end is never cut by the audio device.

    python convert.py <ffmpeg>

Writes ../clip-destello.wav, ../clip-burbuja.wav and ../clip-cristal.wav.
"""
import os
import re
import subprocess
import sys

AQUI = os.path.dirname(os.path.abspath(__file__))
SONIDOS = {
    # Axolot's name: Kenney's file (pack).
    "destello": "confirmation_001.ogg",  # Interface Sounds 1.0
    "burbuja": "drop_004.ogg",  # Interface Sounds 1.0
    "cristal": "glass_001.ogg",  # Interface Sounds 1.0
}
PICO_DB = -6.0


def pico(ffmpeg, ruta):
    r = subprocess.run([ffmpeg, "-hide_banner", "-i", ruta, "-af", "volumedetect", "-f", "null", "-"],
                       capture_output=True, text=True, check=True)
    return float(re.search(r"max_volume: (-?[\d.]+) dB", r.stderr).group(1))


def main():
    ffmpeg = sys.argv[1]
    for nombre, origen in SONIDOS.items():
        ruta = os.path.join(AQUI, origen)
        destino = os.path.join(AQUI, "..", f"clip-{nombre}.wav")

        def escribir(ganancia):
            subprocess.run([ffmpeg, "-hide_banner", "-v", "error", "-y", "-i", ruta,
                            "-af", f"volume={ganancia:.2f}dB,apad=pad_dur=0.08",
                            "-ar", "44100", "-ac", "2", "-c:a", "pcm_s16le", "-map_metadata", "-1",
                            "-fflags", "+bitexact", "-flags:a", "+bitexact", destino], check=True)

        # Measured after the conversion: going from mono to stereo lowers the level by 3 dB.
        escribir(0.0)
        ganancia = PICO_DB - pico(ffmpeg, destino)
        escribir(ganancia)
        print(f"{destino}: {origen}, gain {ganancia:+.2f} dB, peak now {pico(ffmpeg, destino):.1f} dB")


main()
