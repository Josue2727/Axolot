# Sonidos de «clip guardado»

`clip-destello.wav`, `clip-burbuja.wav` y `clip-cristal.wav` son sonidos originales de
Axolot (misma licencia que el proyecto). Se hicieron con
[SoundCraft](https://github.com/storytold/soundcraft) 0.20.1 (MIT o Apache-2.0), con su
sintetizador sustractivo y su reverb de placa, sin muestras de terceros.

- `fuentes/*.scraft`: las sesiones, para abrirlas en SoundCraft y retocarlas.
- `fuentes/sonidos_clip.py`: el script que arma las sesiones con `soundcraft-cli`, deja el
  pico en −6 dBFS y exporta a WAV de 16 bits y 44,1 kHz.

Burbuja es el de entrada. En Ajustes → Extras → Grabación también se puede usar un sonido
propio: un WAV de hasta 5 MB se copia tal cual y lo demás (MP3, OGG, M4A, el audio de un
video) se convierte con ffmpeg, solo los primeros 5 segundos. La copia queda en
`data\sonido-clip.wav`.
