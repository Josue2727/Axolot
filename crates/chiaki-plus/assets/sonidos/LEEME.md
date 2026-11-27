# Sonidos de «clip guardado»

`clip-destello.wav`, `clip-burbuja.wav` y `clip-cristal.wav` son sonidos originales de
Axolot (misma licencia que el proyecto). Se hicieron con
[SoundCraft](https://github.com/storytold/soundcraft) 0.20.1 (MIT o Apache-2.0), con su
sintetizador sustractivo y su reverb de placa, sin muestras de terceros.

- `fuentes/*.scraft`: las sesiones, para abrirlas en SoundCraft y retocarlas.
- `fuentes/sonidos_clip.py`: el script que arma las sesiones con `soundcraft-cli`, deja el
  pico en −6 dBFS y exporta a WAV de 16 bits y 44,1 kHz.
