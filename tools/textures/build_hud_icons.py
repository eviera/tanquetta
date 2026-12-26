"""Dibuja los iconos que dicen qué hace cada munición del cañón.

    python tools/textures/build_hud_icons.py

Genera `assets/textures/hud/icon_*.png`: una flecha que atraviesa una chapa (perforante), una que atraviesa dos
(tungsteno, perfora más) y un estallido (explosiva). Se ven a unos 22 × 17 puntos, así que las formas son gruesas. Son de un solo
color, a pedido de Emi.
"""

import math
from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parents[2] / "assets" / "textures" / "hud"
WIDTH, HEIGHT = 88, 68
# Se dibuja más grande y se reduce, para suavizar los bordes.
SCALE = 8

CREAM = (255, 240, 212, 255)
# El mismo color, más tenue: separa la chapa de la flecha sin sumar otro tono.
FAINT = (255, 240, 212, 150)
CLEAR = (0, 0, 0, 0)


def save(name, draw_shapes):
    image = Image.new("RGBA", (WIDTH * SCALE, HEIGHT * SCALE), CLEAR)
    draw = ImageDraw.Draw(image)
    draw_shapes(lambda points, color: draw.polygon([(x * SCALE, y * SCALE) for x, y in points], fill=color))
    # Con el alfa premultiplicado al reducir no aparecen bordes oscuros.
    image.convert("RGBa").resize((WIDTH, HEIGHT), Image.Resampling.LANCZOS).convert("RGBA").save(OUT / name)


def box(left, top, right, bottom):
    return [(left, top), (right, top), (right, bottom), (left, bottom)]


def arrow_through(plates):
    def shapes(polygon):
        for left, right in plates:
            polygon(box(left, 1, right, 67), FAINT)
            # Agujero por donde pasa la flecha.
            polygon(box(left - 1, 24, right + 1, 44), CLEAR)
        polygon(box(2, 28, 62, 40), CREAM)
        polygon([(58, 14), (87, 34), (58, 54)], CREAM)

    return shapes


def burst(polygon):
    points = []
    for i in range(20):
        # Puntas largas y cortas alternadas, para que no parezca una estrella de dibujo.
        reach = 11.5 if i % 2 else (29 if i % 4 == 0 else 22)
        angle = math.tau * i / 20 - math.pi / 2
        points.append((44 + 1.25 * reach * math.cos(angle), 34 + reach * math.sin(angle)))
    polygon(points, CREAM)
    polygon([(44 + 7 * math.cos(math.tau * i / 24), 34 + 6 * math.sin(math.tau * i / 24)) for i in range(24)], CLEAR)


save("icon_piercing.png", arrow_through([(28, 42)]))
save("icon_tungsten.png", arrow_through([(14, 26), (38, 50)]))
save("icon_explosive.png", burst)
