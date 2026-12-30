"""Dibuja lo que se ve por los binoculares.

    python tools/textures/build_binoculars.py

Genera en `assets/textures/hud/`:
  binoculars_rim.png    los dos círculos encimados, con el borde negro
  binoculars_marks.png  la escala, en milésimas de 6400: una raya cada 5 y un número cada 10

Es una RECONSTRUCCIÓN: los Dienstglas 6x30 alemanes y el M3 estadounidense llevaban una escala horizontal en milésimas, pero no apareció
un dibujo con medidas. Los reales se ven como un solo círculo; los dos encimados son una convención del cine, para no confundirlos con la mira.
Si se cambian las constantes, hay que cambiarlas también en `crates/game/src/binoculars.rs`.
"""

import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

OUT = Path(__file__).resolve().parents[2] / "assets" / "textures" / "hud"
INK = (12, 11, 9)
# Ancho del borde respecto de su alto.
SHAPE = 1.5
# Milésimas que abarca la escala, y su alto respecto del ancho.
MARKS_SPAN = 120
MARKS_SHAPE = 0.25
# Cuánto más abajo del centro va la escala: así no tapa lo que se mira, que queda apoyado encima.
BELOW = 5


def rim():
    height = 1024
    width, radius = round(height * SHAPE), height / 2
    away = width / 2 - radius
    image = Image.new("RGBA", (width, height))
    pixels = image.load()
    for y in range(height):
        for x in range(width):
            # Distancia al centro del círculo más cercano.
            r = math.hypot(abs(x + 0.5 - width / 2) - away, y + 0.5 - radius) / radius
            edge = min(max((r - 0.965) / 0.03, 0), 1)
            shade = 0.38 * max((r - 0.70) / 0.28, 0) ** 2.4
            alpha = 1 if edge >= 1 else min(shade + (1 - shade) * edge**1.5, 1)
            pixels[x, y] = (4, 5, 3, round(alpha * 255))
    image.save(OUT / "binoculars_rim.png", optimize=True)


def marks():
    width, scale = 2048, 2
    image = Image.new("L", (width * scale, round(width * scale * MARKS_SHAPE)), 0)
    draw = ImageDraw.Draw(image)
    unit = image.width / MARKS_SPAN
    middle, level = image.width / 2, image.height / 2 + BELOW * unit
    line = 0.17 * unit

    def upright(mils, low, high):
        x = middle + mils * unit
        draw.rectangle((x - line / 2, level - high * unit, x + line / 2, level - low * unit), fill=255)

    for mils in range(-50, 51, 5):
        upright(mils, 0, 2.4 if mils % 10 == 0 else 1.3)
        if mils % 10 == 0 and mils != 0:
            at = (middle + mils * unit, level + 2.2 * unit)
            draw.text(at, str(abs(mils)), font=ImageFont.load_default(round(2.7 * unit)), fill=255, anchor="mm")
    draw.rectangle((middle - 50 * unit, level - line / 2, middle + 50 * unit, level + line / 2), fill=255)
    upright(0, -2.4, 0)
    dot = 0.25 * unit
    draw.ellipse((middle - dot, image.height / 2 - dot, middle + dot, image.height / 2 + dot), fill=255)
    image = image.resize((width, round(width * MARKS_SHAPE)), Image.Resampling.LANCZOS)
    out = Image.new("RGBA", image.size, INK + (0,))
    out.putalpha(image)
    # Un halo claro y tenue, para que no se pierda sobre lo oscuro.
    halo = Image.new("RGBA", image.size, (255, 244, 220, 0))
    halo.putalpha(image.filter(ImageFilter.GaussianBlur(3)).point(lambda a: min(round(a * 1.1), 110)))
    halo.alpha_composite(out)
    halo.save(OUT / "binoculars_marks.png", optimize=True)


rim()
marks()
