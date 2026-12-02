# "Clip saved" sounds

`clip-destello.wav`, `clip-burbuja.wav` and `clip-cristal.wav` come from Kenney's
[Interface Sounds](https://kenney.nl/assets/interface-sounds) 1.0 pack, made by people and
released under [CC0](https://creativecommons.org/publicdomain/zero/1.0/) (public domain; credit
is welcome but not required). Its license file is `LICENSE-kenney.txt`.

| Axolot | Kenney |
| --- | --- |
| Destello (flash) | `confirmation_002.ogg` |
| Burbuja (bubble), the default | `drop_004.ogg` |
| Cristal (crystal) | `glass_001.ogg` |

`fuentes/` keeps those three `.ogg` files and `convert.py`, which turns them into 16-bit,
44.1 kHz stereo WAV with the peak at −6 dBFS: `python fuentes/convert.py <ffmpeg>`.

In Settings → Extras → Recording you can also use a sound of your own: a WAV of up to 5 MB is
copied as is, and anything else (MP3, OGG, M4A, the audio of a video) is converted with ffmpeg,
only its first 5 seconds. The copy is kept in `data\sonido-clip.wav`.
