"""Dibuja lo que se ve por la mira TZF 4 del Panzer II.

    python tools/textures/build_sight.py

Genera en `assets/textures/hud/`:
  sight_tube.png    el borde negro del ocular, con el campo de visión transparente
  sight_plate.png   disco giratorio de distancias: escala del cañón y de la ametralladora, en cientos de metros
  sight_marks.png   triángulo principal y tres chicos a cada lado
  sight_pointer.png puntero fijo de arriba

No hay un dibujo publicado de la TZF 4. La disposición sale de la TZF 5b, del mismo fabricante y con el mismo mecanismo:
  https://lonesentry.com/articles/ttt08/coaxial-sighting-telescope.html (informe de 1942, con esquema)
  https://panzerworld.com/german-armor-optics (nombres, y escala de la TZF 4: 0 a 1200 m para las dos armas)
La separación de los triángulos es ESTIMADA: 8 milésimas, para que la fila ocupe el mismo 12 % del campo que en el dibujo de la
TZF 5b. El informe de 1942 da menos, 1,5 grados en total.
Si se cambian las constantes, hay que cambiarlas también en `crates/game/src/sight.rs`.
"""

import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

OUT = Path(__file__).resolve().parents[2] / "assets" / "textures" / "hud"
SIDE = 2048
INK = (12, 11, 9)

# Grados que gira el disco entre 0 y 1200 m, y dónde empieza la escala de cada arma.
SWEEP = 150
STARTS = {"Kw.K.": 0, "M.G.": 180}
# Radio de los círculos de la escala, respecto del radio del campo.
SCALE_RADIUS = 0.80
# Milésimas (de 6400) que abarca la imagen de los triángulos.
MARKS_SPAN = 64


def font(size):
    # La incluida en Pillow: da el mismo resultado en cualquier máquina.
    return ImageFont.load_default(size)


def plate():
    image = Image.new("RGBA", (SIDE, SIDE), INK + (0,))
    draw = ImageDraw.Draw(image)
    center, radius = SIDE / 2, SIDE / 2 * SCALE_RADIUS

    def label(text, angle, distance, size):
        """Escribe un texto derecho cuando ese punto del disco queda arriba."""
        tile = Image.new("RGBA", (300, 300), INK + (0,))
        ImageDraw.Draw(tile).text((150, 150), text, font=font(size), fill=INK + (255,), anchor="mm")
        tile = tile.rotate(-angle, Image.Resampling.BICUBIC)
        a = math.radians(angle)
        x, y = center + distance * math.sin(a), center - distance * math.cos(a)
        image.alpha_composite(tile, (round(x - 150), round(y - 150)))

    for name, start in STARTS.items():
        for hundreds in range(13):
            angle = start + SWEEP * hundreds / 12
            a = math.radians(angle)
            x, y = center + radius * math.sin(a), center - radius * math.cos(a)
            r = 9
            draw.ellipse((x - r, y - r, x + r, y + r), outline=INK + (255,), width=4)
            if hundreds % 2 == 0:
                label(str(hundreds), angle, radius - 46, 50)
        label(name, start + SWEEP / 2 + SWEEP / 24, radius + 46, 42)
    image.save(OUT / "sight_plate.png", optimize=True)


def marks():
    side, scale = 1024, 4
    image = Image.new("L", (side * scale // 2, side * scale // 2), 0)
    draw = ImageDraw.Draw(image)
    unit = image.width / MARKS_SPAN
    center = image.width / 2

    def triangle(x, width, height, line):
        # El vértice de arriba es el que apunta.
        cx, top = center + x * unit, center
        points = [(cx, top), (cx + width / 2 * unit, top + height * unit), (cx - width / 2 * unit, top + height * unit)]
        draw.line(points + points[:2], fill=255, width=round(line * unit), joint="curve")

    triangle(0, 8, 8, 0.84)
    for i in (1, 2, 3):
        for side_of in (-1, 1):
            triangle(side_of * 8 * i, 4, 4, 0.68)
    image = image.resize((side // 2, side // 2), Image.Resampling.LANCZOS)
    out = Image.new("RGBA", image.size, INK + (0,))
    out.putalpha(image)
    # Un halo claro y tenue, para que no se pierda sobre un tanque oscuro.
    halo = Image.new("RGBA", image.size, (255, 244, 220, 0))
    halo.putalpha(image.filter(ImageFilter.GaussianBlur(4)).point(lambda a: min(round(a * 1.1), 120)))
    halo.alpha_composite(out)
    halo.save(OUT / "sight_marks.png", optimize=True)


def tube():
    side = 1024
    image = Image.new("RGBA", (side, side))
    pixels = image.load()
    for y in range(side):
        for x in range(side):
            r = math.hypot(x + 0.5 - side / 2, y + 0.5 - side / 2) / (side / 2)
            # Oscurecimiento hacia el borde, y un tinte leve: el vidrio dejaba pasar poca luz.
            edge = min(max((r - 0.972) / 0.02, 0), 1)
            shade = 0.05 + 0.42 * max((r - 0.62) / 0.36, 0) ** 2.4
            alpha = 1 if edge >= 1 else min(shade + (1 - shade) * edge**1.5, 1)
            pixels[x, y] = (4, 5, 3, round(alpha * 255))
    image.save(OUT / "sight_tube.png", optimize=True)


def pointer():
    scale = 4
    image = Image.new("L", (64 * scale, 256 * scale), 0)
    ImageDraw.Draw(image).polygon([(16 * scale, 0), (48 * scale, 0), (32 * scale, 250 * scale)], fill=255)
    out = Image.new("RGBA", (64, 256), INK + (0,))
    out.putalpha(image.resize((64, 256), Image.Resampling.LANCZOS))
    out.save(OUT / "sight_pointer.png", optimize=True)


plate()
marks()
tube()
pointer()
