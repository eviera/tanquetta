"""Dibuja lo que se ve por las miras: la TZF 4 del Panzer II, la TZF 9c del Tiger, el telescopio del Sherman y la mira principal del Abrams.

    python tools/textures/build_sight.py

Genera en `assets/textures/hud/`:
  sight_tube.png    el borde negro del ocular, con el campo de visión transparente
  sight_plate.png   disco giratorio de distancias: escala del cañón y de la ametralladora, en cientos de metros
  sight_plate_long.png  el de la TZF 9c: hasta 4.000 m para el cañón y 1.200 m para la ametralladora
  sight_marks.png   triángulo principal y tres chicos a cada lado
  sight_pointer.png puntero fijo de arriba
  sight_lines.png   retícula del Sherman: una cruz y una raya cada 400 yardas
  sight_laser.png   retícula del Abrams: un punto, un círculo y cuatro rayas

La del Abrams es una RECONSTRUCCIÓN: no apareció un dibujo oficial. La disposición sigue lo que cuentan quienes la simularon (el láser se
apunta con el punto del centro, y la distancia se lee abajo): https://gunnerheatpc.com/news/articles/gunnery-guide-m1ip

La del Sherman sale del dibujo original de la mira M70F, para el cañón de 75 mm y la M61:
  https://www.theshermantank.com/wp-content/uploads/m70frecticle75mmsherman.png (manual TM 9-759, figura 202)
De ahí son la disposición, los largos y los números. La altura de cada raya es la que da la tabla de tiro del juego; el dibujo es un
esquema y difiere hasta un 15 %.

No hay un dibujo publicado de la TZF 4. La disposición sale de la TZF 5b, del mismo fabricante y con el mismo mecanismo:
  https://lonesentry.com/articles/ttt08/coaxial-sighting-telescope.html (informe de 1942, con esquema)
  https://panzerworld.com/german-armor-optics (nombres, y escala de la TZF 4: 0 a 1200 m para las dos armas)
La TZF 9c lleva el mismo mecanismo y los mismos siete triángulos, y el disco marcado cada 100 m hasta 4.000 para la perforante:
  https://id3486.securedata.net/fprado/armorsite/tiger1.htm
La real tenía además una escala para cada munición; acá hay una sola, y el cañón sube lo que necesita la elegida.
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

# Grados que gira el disco en toda la escala del cañón, y dónde empieza la escala de cada arma.
SWEEP = 150
STARTS = {"Kw.K.": 0, "M.G.": 180}
# Radio de los círculos de la escala, respecto del radio del campo.
SCALE_RADIUS = 0.80
# Milésimas (de 6400) que abarca la imagen de los triángulos.
MARKS_SPAN = 64

# Campo del telescopio del Sherman, en minutos de arco: 12°19'.
FIELD = 739
# Raya de cada distancia, en cientos de yardas, y minutos de arco por debajo de la cruz: la elevación que necesita la M61. La prueba
# `the_lines_of_the_sherman_sight_match_its_shells` avisa si dejan de coincidir.
LINES = {4: 16.7, 8: 34.7, 12: 54.1, 16: 75.0, 20: 97.7, 24: 122.3, 28: 149.0, 32: 178.0, 42: 261.5}


def font(size):
    # La incluida en Pillow: da el mismo resultado en cualquier máquina.
    return ImageFont.load_default(size)


def plate(file, longest, scales):
    """`longest`: cientos de metros que abarca el giro completo. `scales`: hasta dónde está marcada cada escala, cada cuánto lleva número."""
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
        last, numbered = scales[name]
        for hundreds in range(last + 1):
            angle = start + SWEEP * hundreds / longest
            a = math.radians(angle)
            x, y = center + radius * math.sin(a), center - radius * math.cos(a)
            r = 9 if hundreds % numbered == 0 or longest == 12 else 5
            draw.ellipse((x - r, y - r, x + r, y + r), outline=INK + (255,), width=4)
            if hundreds % numbered == 0:
                label(str(hundreds), angle, radius - 46, 50)
        label(name, start + SWEEP / 2 + SWEEP / 24 if last == longest else start + SWEEP * last / longest / 2, radius + 46, 42)
    image.save(OUT / file, optimize=True)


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


def lines():
    scale = 2
    image = Image.new("L", (SIDE * scale, SIDE * scale), 0)
    draw = ImageDraw.Draw(image)
    center = image.width / 2
    # Mitad del campo en puntos, y medidas del dibujo original: el radio del círculo son 338.
    unit = center / 338

    def down(minutes):
        return center + center * math.tan(math.radians(minutes / 60)) / math.tan(math.radians(FIELD / 120))

    def dash(x, y, length, width=2.0):
        draw.rectangle((center + (x - length / 2) * unit, y - width / 2 * unit, center + (x + length / 2) * unit, y + width / 2 * unit), fill=255)

    def label(text, x, y):
        draw.text((center + x * unit, y), text, font=font(round(20 * unit)), fill=255, anchor="mm")

    dash(0, center, 30)
    draw.rectangle((center - unit, center - 18 * unit, center + unit, center + 9 * unit), fill=255)
    bottom = down(LINES[42])
    y = center + 17 * unit
    while y < bottom:
        draw.rectangle((center - 0.9 * unit, y, center + 0.9 * unit, min(y + 9 * unit, bottom)), fill=255)
        y += 17 * unit
    for hundreds, minutes in LINES.items():
        level = down(minutes)
        for side in (-1, 1):
            if hundreds < 42:
                dash(side * 44, level, 28)
            if hundreds < 32 and hundreds != 24:
                dash(side * 103, level, 30)
            if hundreds == 4:
                dash(side * 162, level, 28)
        if hundreds in (8, 16, 24, 32, 42):
            x = {8: 153, 16: 153, 24: 101, 32: 101, 42: 36}[hundreds]
            for side in (-1, 1):
                label(str(hundreds), side * x, level)
    label("75 - M61", 0, center - 250 * unit)
    image = image.resize((SIDE, SIDE), Image.Resampling.LANCZOS)
    out = Image.new("RGBA", image.size, INK + (0,))
    out.putalpha(image)
    halo = Image.new("RGBA", image.size, (255, 244, 220, 0))
    halo.putalpha(image.filter(ImageFilter.GaussianBlur(4)).point(lambda a: min(round(a * 1.1), 120)))
    halo.alpha_composite(out)
    halo.save(OUT / "sight_lines.png", optimize=True)


def laser():
    scale = 2
    side = SIDE // 2
    image = Image.new("L", (side * scale, side * scale), 0)
    draw = ImageDraw.Draw(image)
    center = image.width / 2
    unit = center / 100

    def bar(x0, y0, x1, y1):
        draw.rectangle((center + x0 * unit, center + y0 * unit, center + x1 * unit, center + y1 * unit), fill=255)

    draw.ellipse([center + d * 0.42 * unit for d in (-1, -1, 1, 1)], fill=255)
    draw.ellipse([center + d * 4.6 * unit for d in (-1, -1, 1, 1)], outline=255, width=round(0.42 * unit))
    for sign in (-1, 1):
        bar(*sorted((sign * 7, sign * 26))[:1], -0.24, *sorted((sign * 7, sign * 26))[1:], 0.24)
        low, high = sorted((sign * 7, sign * 16))
        bar(-0.24, low, 0.24, high)
    image = image.resize((side, side), Image.Resampling.LANCZOS)
    out = Image.new("RGBA", image.size, INK + (0,))
    out.putalpha(image)
    halo = Image.new("RGBA", image.size, (255, 244, 220, 0))
    halo.putalpha(image.filter(ImageFilter.GaussianBlur(3)).point(lambda a: min(round(a * 1.1), 120)))
    halo.alpha_composite(out)
    halo.save(OUT / "sight_laser.png", optimize=True)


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


plate("sight_plate.png", 12, {"Kw.K.": (12, 2), "M.G.": (12, 2)})
plate("sight_plate_long.png", 40, {"Kw.K.": (40, 4), "M.G.": (12, 4)})
marks()
lines()
laser()
tube()
pointer()
