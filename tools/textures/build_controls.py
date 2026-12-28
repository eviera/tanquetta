"""Dibuja el control de Xbox y el mouse que se ven en la ayuda.

    python tools/textures/build_controls.py TIPOGRAFÍAS

TIPOGRAFÍAS es la misma carpeta que usa `build_title.py`. Genera en `assets/textures/menu/`:

- `gamepad.png` y `mouse.png`: los aparatos, apagados.
- `pad_*.png` y `mouse_*.png`: cada botón que se usa, en gris claro. El juego les pone color y los ilumina.
- `parts.ron`: dónde va cada pieza, en las unidades de cada dibujo: (izquierda, arriba, ancho, alto).

Es un dibujo propio, sin marcas ni logotipos.
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import gaussian_filter

OUT = Path(__file__).resolve().parents[2] / "assets" / "textures" / "menu"
# Se dibuja al triple y se guarda a razón de un píxel y medio por unidad.
SCALE, SAVED = 3, 1.5
PAD, MOUSE = (1000, 690), (260, 400)


def curve(points, steps=24):
    """Bézier cúbicas encadenadas: el primer punto y después de a tres."""
    out = [points[0]]
    for i in range(1, len(points), 3):
        a, b, c, d = (np.array(p, float) for p in (out[-1], *points[i : i + 3]))
        for t in np.linspace(0, 1, steps + 1)[1:]:
            out.append(tuple((1 - t) ** 3 * a + 3 * (1 - t) ** 2 * t * b + 3 * (1 - t) * t * t * c + t**3 * d))
    return out


class Sheet:
    def __init__(self, size, font):
        self.size, self.font, self.parts = size, font, {}
        self.color = np.zeros((size[1] * SCALE, size[0] * SCALE, 3))
        self.alpha = np.zeros((size[1] * SCALE, size[0] * SCALE))

    def mask(self, draw_shape):
        image = Image.new("L", (self.size[0] * SCALE, self.size[1] * SCALE))
        draw_shape(ImageDraw.Draw(image))
        return np.asarray(image, float) / 255

    def polygon(self, points):
        return self.mask(lambda d: d.polygon([(x * SCALE, y * SCALE) for x, y in points], fill=255))

    def disc(self, x, y, r):
        return self.mask(lambda d: d.ellipse([(x - r) * SCALE, (y - r) * SCALE, (x + r) * SCALE, (y + r) * SCALE], fill=255))

    def box(self, x, y, w, h, r):
        return self.mask(lambda d: d.rounded_rectangle([x * SCALE, y * SCALE, (x + w) * SCALE, (y + h) * SCALE], r * SCALE, fill=255))

    def text(self, x, y, text, size):
        font = ImageFont.truetype(self.font, size * SCALE)
        return self.mask(lambda d: d.text((x * SCALE, y * SCALE), text, font=font, fill=255, anchor="mm"))

    def lit(self, mask, bevel, strength=1.0):
        """Cuánta luz recibe cada punto de una forma de cantos redondeados, con la luz arriba."""
        height = gaussian_filter(mask, bevel * SCALE / 2) * mask
        dy, dx = np.gradient(height)
        return np.clip(1 + strength * bevel * SCALE * (1.5 * dy + 0.4 * dx), 0.35, 2.2)

    def paint(self, mask, tone, bevel, strength=1.0, shadow=0.0):
        if shadow:
            dark = np.roll(gaussian_filter(mask, 5 * SCALE), 3 * SCALE, 0) * shadow * (self.alpha > 0)
            self.color *= (1 - dark * (1 - mask))[..., None]
        shade = self.lit(mask, bevel, strength)[..., None] * np.array(tone)
        keep = mask[..., None]
        self.color = self.color * (1 - keep) + np.clip(shade, 0, 1) * keep
        self.alpha = np.maximum(self.alpha, mask)

    def part(self, name, mask, bevel=3, engraved=None, ink=0.12):
        """Un botón que se ilumina. Va apagado en el dibujo y, aparte, en claro."""
        self.paint(mask, (0.17, 0.17, 0.18), bevel, shadow=0.6)
        tone = np.clip(0.80 * self.lit(mask, bevel, 0.8), 0, 1)
        if engraved is not None:
            tone = tone * (1 - engraved) + ink * engraved
        image = np.dstack([tone, tone, tone, mask])
        rows, cols = np.where(mask.max(1) > 0)[0], np.where(mask.max(0) > 0)[0]
        # Márgenes enteros en las unidades del dibujo, para que la pieza calce justo.
        left, top = cols[0] // SCALE - 1, rows[0] // SCALE - 1
        width, height = 2 * ((cols[-1] // SCALE + 3 - left) // 2 + 1), 2 * ((rows[-1] // SCALE + 3 - top) // 2 + 1)
        cut = image[top * SCALE : (top + height) * SCALE, left * SCALE : (left + width) * SCALE]
        self.save(cut, f"{name}.png")
        self.parts[name] = (int(left), int(top), int(width), int(height))

    @staticmethod
    def save(pixels, name):
        image = Image.fromarray((np.clip(pixels, 0, 1) * 255 + 0.5).astype(np.uint8), "RGBA")
        size = (round(image.width / SCALE * SAVED), round(image.height / SCALE * SAVED))
        image.convert("RGBa").resize(size, Image.Resampling.LANCZOS).convert("RGBA").save(OUT / name, optimize=True)

    def finish(self, name):
        self.save(np.dstack([self.color, self.alpha]), name)
        return self.parts


def mirrored(points):
    return [(1000 - x, y) for x, y in points]


def gamepad(font):
    sheet = Sheet(PAD, font)
    dark = (0.115, 0.118, 0.125)

    trigger = curve([(668, 128), (664, 84), (676, 34), (722, 28), (768, 24), (800, 62), (812, 132), (770, 126), (716, 122), (668, 128)])
    # Asoman por detrás de los botones de arriba.
    trigger = [(738 + (x - 738) * 0.92, 134 - (128 - y) * 0.78) for x, y in trigger]
    sheet.part("pad_lt", sheet.polygon(mirrored(trigger)), 9, sheet.text(262, 92, "LT", 32))
    sheet.part("pad_rt", sheet.polygon(trigger), 9, sheet.text(738, 92, "RT", 32))
    bumper = curve([(588, 158), (596, 130), (640, 116), (704, 118), (772, 120), (832, 140), (858, 190), (800, 168), (700, 156), (588, 158)])
    sheet.part("pad_lb", sheet.polygon(mirrored(bumper)), 6, sheet.text(292, 142, "LB", 25))
    sheet.part("pad_rb", sheet.polygon(bumper), 6, sheet.text(708, 142, "RB", 25))

    right = [
        (500, 156), (560, 156), (600, 156), (650, 158), (720, 160), (800, 164), (846, 200),
        (888, 244), (924, 420), (944, 540), (956, 626), (912, 664), (860, 656),
        (800, 646), (770, 560), (726, 516), (696, 488), (650, 484), (600, 484), (566, 484), (534, 484), (500, 484),
    ]  # fmt: skip
    outline = curve(right)
    body = sheet.polygon(outline + mirrored(outline)[::-1])
    sheet.paint(body, (0.165, 0.168, 0.178), 26, 1.0)
    # Placa central, apenas más clara, y la unión con las empuñaduras.
    sheet.paint(sheet.disc(500, 206, 27) * body, (0.24, 0.24, 0.25), 5, shadow=0.5)
    sheet.paint(sheet.disc(500, 206, 21) * body, dark, 3)

    for name, x, y in [("pad_left_stick", 322, 268), ("pad_right_stick", 604, 398)]:
        sheet.paint(sheet.disc(x, y, 69), (0.08, 0.08, 0.085), 4, shadow=0.4)
        cap = sheet.disc(x, y, 50)
        groove = np.clip(sheet.disc(x, y, 38) - sheet.disc(x, y, 35), 0, 1)
        sheet.part(name, cap, 7, groove * 0.6, 0.25)

    x, y = 396, 398
    sheet.paint(sheet.disc(x, y, 60), (0.10, 0.10, 0.105), 4, shadow=0.3)
    cross = np.maximum(sheet.box(x - 17, y - 50, 34, 100, 6), sheet.box(x - 50, y - 17, 100, 34, 6))
    tips = [sheet.polygon([(x + a * 41, y + b * 41), (x + a * 31 + b * 8, y + b * 31 + a * 8), (x + a * 31 - b * 8, y + b * 31 - a * 8)]) for a, b in [(1, 0), (-1, 0), (0, 1), (0, -1)]]  # fmt: skip
    sheet.part("pad_cross", cross, 4, np.clip(sum(tips), 0, 1))

    for name, letter, x, y in [("pad_y", "Y", 684, 218), ("pad_b", "B", 734, 268), ("pad_a", "A", 684, 318), ("pad_x", "X", 634, 268)]:
        sheet.paint(sheet.disc(x, y, 28), (0.09, 0.09, 0.095), 2)
        letters = sheet.text(x, y, letter, 32)
        sheet.part(name, sheet.disc(x, y, 24), 6, letters)
        # También se lee apagado.
        sheet.paint(letters, (0.40, 0.40, 0.42), 1, 0)

    for name, x in [("pad_view", 446), ("pad_menu", 554)]:
        y = 268
        if name == "pad_menu":
            mark = sum(sheet.box(x - 7, y - 6.2 + 5 * i, 14, 2.4, 1) for i in range(3))
        else:
            frame = sheet.box(x - 8, y - 7, 11, 9, 1) - sheet.box(x - 6, y - 5, 7, 5, 0)
            mark = np.maximum(frame, sheet.box(x - 3, y - 2, 11, 9, 1) - sheet.box(x - 1, y, 7, 5, 0))
        sheet.part(name, sheet.disc(x, y, 16), 4, np.clip(mark, 0, 1))
    return sheet.finish("gamepad.png")


def mouse(font):
    sheet = Sheet(MOUSE, font)
    shape = curve([(130, 12), (196, 12), (236, 62), (240, 150), (246, 262), (226, 388), (130, 388), (34, 388), (14, 262), (20, 150), (24, 62), (64, 12), (130, 12)])  # fmt: skip
    body = sheet.polygon(shape)
    sheet.paint(body, (0.165, 0.168, 0.178), 20, 1.0)
    # Los botones se separan del lomo con una curva y entre sí con la ranura de la rueda.
    split = sheet.polygon(curve([(0, 0), (87, 0), (174, 0), (260, 0), (260, 60), (260, 120), (260, 178), (200, 150), (60, 150), (0, 178)]))
    inner = np.minimum(body, sheet.polygon([(130 + (x - 130) * 0.965, 200 + (y - 200) * 0.975) for x, y in shape]))
    half = lambda left: sheet.mask(lambda d: d.rectangle([0 if left else 134 * SCALE, 0, 126 * SCALE if left else 260 * SCALE, 400 * SCALE], fill=255))
    well = 1 - sheet.box(110, 42, 40, 84, 20)
    sheet.part("mouse_left", inner * split * half(True) * well, 6)
    sheet.part("mouse_right", inner * split * half(False) * well, 6)
    ridges = sum(sheet.box(119, 56 + 9 * i, 22, 2.5, 1) for i in range(7))
    sheet.part("mouse_wheel", sheet.box(117, 49, 26, 70, 13), 5, np.clip(ridges, 0, 1), 0.35)
    # Flechas en el lomo: moverlo también hace algo.
    x, y = 130, 268
    arrows = np.zeros(body.shape)
    for a, b in [(1, 0), (-1, 0), (0, 1), (0, -1)]:
        arrows = np.maximum(arrows, sheet.polygon([(x + a * 46, y + b * 46), (x + a * 26 + b * 15, y + b * 26 + a * 15), (x + a * 26 - b * 15, y + b * 26 - a * 15)]))  # fmt: skip
        arrows = np.maximum(arrows, sheet.box(x + min(a, 0) * 28 - 4 * abs(b), y + min(b, 0) * 28 - 4 * abs(a), 28 * abs(a) + 8 * abs(b), 28 * abs(b) + 8 * abs(a), 0))  # fmt: skip
    sheet.part("mouse_move", arrows, 2)
    return sheet.finish("mouse.png")


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    font = str(Path(sys.argv[1]) / "GermaniaOne-Regular.ttf")
    lines = [f'    "{name}": {place},' for name, place in (gamepad(font) | mouse(font)).items()]
    (OUT / "parts.ron").write_text("// Generado por tools/textures/build_controls.py\n{\n" + "\n".join(lines) + "\n}\n")
