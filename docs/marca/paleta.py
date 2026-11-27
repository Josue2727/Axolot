"""Paleta «Vice» de Axolot: atardecer de Florida sobre noche índigo.

Fuente única de colores para los scripts de marca. Documentada en paleta.md.
"""

# Interfaz (también para el tema de la app).
NOCHE = "#0D0A1F"          # fondo principal
NOCHE_PROFUNDA = "#08061A" # fondo más hondo: barra lateral, viñetas
NOCHE_2 = "#161130"        # superficie (tarjetas)
NOCHE_3 = "#211947"        # superficie elevada, bordes, pistas
ROSA = "#FF4F9A"           # acento principal (rosa ajolote)
ROSA_SUAVE = "#FF8CC0"     # acento suave, hover, piel de la mascota
NARANJA = "#FF9F45"        # acento cálido, avisos
AMARILLO = "#FFD36E"       # resaltado, sol
VIOLETA = "#8B5CF6"        # acento secundario, foco
TURQUESA = "#22D3EE"       # estado correcto / conectado, agua
TEXTO = "#F3EEFF"          # texto principal
TEXTO_2 = "#B6A9D6"        # texto secundario

# Ilustración (derivados de los anteriores).
CONTORNO = "#2B0F3F"       # contorno de la mascota (ciruela)
TINTA = "#1A0D30"          # ojos y boca
MAGENTA = "#E0287F"        # base de las branquias
PIEL_ALTA = "#FFCFE3"      # piel iluminada
PIEL_BAJA = "#FF8CC0"      # piel en sombra
VIENTRE = "#FFE3EF"        # vientre
CIELO_1 = "#1E1446"        # cielo alto
CIELO_2 = "#4C2380"
CIELO_3 = "#B4358E"
CIELO_4 = "#FF5E8A"        # cielo bajo, junto al horizonte
SILUETA = "#120C2A"        # palmeras y edificios a contraluz

INTERFAZ = [
    ("NOCHE", NOCHE, "Fondo de la ventana y de las imágenes de fondo."),
    ("NOCHE_PROFUNDA", NOCHE_PROFUNDA, "Barra lateral, viñeta de los fondos, sombras."),
    ("NOCHE_2", NOCHE_2, "Superficie de tarjetas y paneles."),
    ("NOCHE_3", NOCHE_3, "Superficie elevada, bordes finos, pistas de deslizadores."),
    ("ROSA", ROSA, "Acento principal: botón primario, selección, enlaces."),
    ("ROSA_SUAVE", ROSA_SUAVE, "Acento en hover o pulsado, texto de acento sobre fondo oscuro."),
    ("NARANJA", NARANJA, "Acento cálido, avisos, grabación."),
    ("AMARILLO", AMARILLO, "Resaltados puntuales, insignias, estrellas."),
    ("VIOLETA", VIOLETA, "Acento secundario y anillo de foco del teclado."),
    ("TURQUESA", TURQUESA, "Estado correcto o conectado, información."),
    ("TEXTO", TEXTO, "Texto principal."),
    ("TEXTO_2", TEXTO_2, "Texto secundario, etiquetas, ayudas."),
]

ILUSTRACION = [
    ("CONTORNO", CONTORNO, "Contorno de la mascota."),
    ("TINTA", TINTA, "Ojos y boca."),
    ("MAGENTA", MAGENTA, "Base de las branquias (degradado hacia NARANJA)."),
    ("PIEL_ALTA", PIEL_ALTA, "Piel iluminada de la mascota."),
    ("PIEL_BAJA", PIEL_BAJA, "Piel en sombra (igual que ROSA_SUAVE)."),
    ("VIENTRE", VIENTRE, "Vientre de la mascota."),
    ("CIELO_1", CIELO_1, "Cielo alto del atardecer."),
    ("CIELO_2", CIELO_2, "Cielo medio."),
    ("CIELO_3", CIELO_3, "Cielo bajo."),
    ("CIELO_4", CIELO_4, "Cielo junto al horizonte, antes del NARANJA."),
    ("SILUETA", SILUETA, "Palmeras, edificios y orillas a contraluz."),
]
