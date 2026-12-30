"""Prepara el control de Xbox y el mouse que se ven en la ayuda: solo el contorno, sin relleno.

    python tools/textures/build_controls.py DIAGRAMA

DIAGRAMA es `Others/Xbox One/XboxOne_Diagram.png`, del paquete CC0 de Xelu (https://thoseawesomeguys.com/prompts/). Se le borra el
logo de Xbox, que es una marca registrada. También sirve el `gamepad.png` ya hecho, que es ese diagrama sin el logo. El mouse es un dibujo propio, con el mismo trazo. Genera en `assets/textures/menu/`:

- `gamepad.png` y `mouse.png`: los aparatos enteros, en blanco. El juego los pone grises.
- `pad_*.png` y `mouse_*.png`: el contorno de cada botón que se usa, para darle color.
- `pad_*_fill.png` y `mouse_*_fill.png`: el interior, que aparece al apretarlo.
- `parts.ron`: dónde va cada pieza, en píxeles de cada dibujo: (izquierda, arriba, ancho, alto).
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import binary_dilation, binary_fill_holes, label

OUT = Path(__file__).resolve().parents[2] / "assets" / "textures" / "menu"
# Un punto adentro de cada zona cerrada que forma el botón.
PAD = {
    "pad_lt": [(348, 92)],
    "pad_rt": [(1104, 92)],
    "pad_lb": [(403, 122), (403, 171)],
    "pad_rb": [(1049, 122), (1049, 171)],
    "pad_left_stick": [(376, 346), (376, 440)],
    "pad_right_stick": [(914, 546), (914, 640)],
    "pad_cross": [(550, 616)],
    "pad_view": [(610, 397)],
    "pad_menu": [(812, 397)],
    "pad_x": [(964, 410)],
    "pad_a": [(1057, 493)],
    "pad_y": [(1057, 326)],
}
LOGO = (731.5, 274.5, 49)
# El mouse se dibuja al cuádruple y se achica, para que el trazo quede suave.
MOUSE, FINE = (260, 400), 4
MOUSE_PARTS = {
    "mouse_left": [(60, 90)],
    "mouse_right": [(200, 90)],
    "mouse_wheel": [(130, 92)],
    "mouse_move": [(130, 270)],
}


def save(name, light, alpha):
    pixels = np.dstack([light, light, light, alpha])
    Image.fromarray((np.clip(pixels, 0, 1) * 255 + 0.5).astype(np.uint8), "RGBA").save(OUT / name, optimize=True)


def cut(name, line, seeds, reach):
    """Separa un botón: su contorno y su interior. Lo que tiene dibujado adentro queda oscuro sobre el relleno."""
    zones, _ = label(line < 0.5)
    inside = np.isin(zones, [zones[y, x] for x, y in seeds])
    # Las zonas vecinas se unen por encima del trazo que las separa.
    solid = binary_fill_holes(binary_dilation(inside, iterations=3))
    # Solo trazos que toquen la pieza, no los de una vecina.
    strokes, _ = label(line > 0.05)
    own = np.isin(strokes, np.unique(strokes[binary_dilation(solid, iterations=3)]))
    whole = binary_dilation(solid, iterations=reach) & (own | solid)
    rows, cols = np.where(whole.any(1))[0], np.where(whole.any(0))[0]
    box = np.s_[rows[0] : rows[-1] + 1, cols[0] : cols[-1] + 1]
    edge = line * whole
    save(f"{name}.png", np.ones_like(edge)[box], edge[box])
    inner = line * binary_dilation(binary_fill_holes(inside) & ~inside)
    save(f"{name}_fill.png", (1 - 0.9 * inner)[box], np.maximum(solid, edge)[box])
    return int(cols[0]), int(rows[0]), int(cols[-1] + 1 - cols[0]), int(rows[-1] + 1 - rows[0])


def gamepad(diagram):
    line = np.asarray(Image.open(diagram).convert("RGBA"), float)[..., 3] / 255
    y, x = np.mgrid[0 : line.shape[0], 0 : line.shape[1]]
    line = line * (np.hypot(x - LOGO[0], y - LOGO[1]) > LOGO[2])
    save("gamepad.png", np.ones_like(line), line)
    return {name: cut(name, line, seeds, 16 if "stick" in name else 4) for name, seeds in PAD.items()}


def mouse():
    image = Image.new("L", (MOUSE[0] * FINE, MOUSE[1] * FINE))
    draw = ImageDraw.Draw(image)
    wide = 5 * FINE

    def shape(points):
        draw.line([(x * FINE, y * FINE) for x, y in points], fill=255, width=wide, joint="curve")

    # Contorno: una elipse alargada, más llena que una común.
    turn = np.linspace(0, 2 * np.pi, 400)
    c, s = np.cos(turn), np.sin(turn)
    x = 130 + 112 * np.sign(c) * np.abs(c) ** 0.72 * (1 + 0.035 * s)
    shape(list(zip(x, 200 + 188 * np.sign(s) * np.abs(s) ** 0.80)))
    # Separación de los botones con el lomo, y entre sí.
    across = np.linspace(-1, 1, 60)
    edge = [(130 + 111 * a, 172 - 14 * (1 - a * a)) for a in across]
    shape(edge)
    shape([(130, 14), (130, 52)])
    shape([(130, 128), (130, 158)])
    draw.rounded_rectangle([113 * FINE, 50 * FINE, 147 * FINE, 130 * FINE], 17 * FINE, outline=255, width=wide)
    for y in (76, 90, 104):
        draw.line([(123 * FINE, y * FINE), (137 * FINE, y * FINE)], fill=255, width=3 * FINE)
    # Cruz de flechas: moverlo también hace algo.
    arrow = [(0, -50), (18, -30), (7, -30), (7, -7)]
    cross = [(x * a - y * b, x * b + y * a) for a, b in [(1, 0), (0, 1), (-1, 0), (0, -1)] for x, y in [(-7, -30), (-18, -30), *arrow]]
    cross = [(130 + x, 270 + y) for x, y in cross]
    shape([*cross, cross[0], cross[1]])
    line = np.asarray(image.resize(MOUSE, Image.Resampling.LANCZOS), float) / 255
    save("mouse.png", np.ones_like(line), line)
    return {name: cut(name, line, seeds, 6 if name == "mouse_move" else 3) for name, seeds in MOUSE_PARTS.items()}


if __name__ == "__main__":
    for old in [*OUT.glob("pad_*.png"), *OUT.glob("mouse*.png")]:
        old.unlink()
    lines = [f'    "{name}": {place},' for name, place in (gamepad(sys.argv[1]) | mouse()).items()]
    (OUT / "parts.ron").write_text("// Generado por tools/textures/build_controls.py\n{\n" + "\n".join(lines) + "\n}\n")
