"""Prepara las estrellas y la luna.

    python -I tools/textures/build_sky.py bsc5.dat.gz lroc_color_poles_1k.jpg

- `bsc5.dat.gz`: Yale Bright Star Catalogue, 5.ª edición (Hoffleit y Warren, 1991), de http://tdc-www.harvard.edu/catalogs/bsc5.html
- `lroc_color_poles_1k.jpg`: mapa de la Luna de la NASA, de https://svs.gsfc.nasa.gov/4720/

Genera `assets/data/stars.csv` y `assets/textures/sky/moon.png`.
"""

import gzip
import sys
from pathlib import Path

import numpy as np
from PIL import Image

ASSETS = Path(__file__).resolve().parents[2] / "assets"
# 14 de febrero de 1943.
YEAR = 1943.12
SIZE = 128


def direction(line, at):
    """Dirección en coordenadas ecuatoriales. Los dos juegos del catálogo tienen los mismos campos, corridos."""
    field = line[at : at + 15]
    hours = int(field[0:2]) + int(field[2:4]) / 60 + float(field[4:8]) / 3600
    degrees = int(field[9:11]) + int(field[11:13]) / 60 + int(field[13:15]) / 3600
    a, d = np.radians(hours * 15), np.radians(-degrees if field[8] == "-" else degrees)
    return np.array([np.cos(d) * np.cos(a), np.cos(d) * np.sin(a), np.sin(d)])


def stars(catalogue):
    rows = []
    for line in gzip.open(catalogue, "rt", encoding="latin-1"):
        line = line.ljust(200)
        # Catorce números corresponden a novas y otros objetos que no son estrellas: no tienen posición.
        if not line[75:77].strip():
            continue
        # El catálogo da cada posición en 1900 y en 2000: entre las dos salen la precesión y el movimiento propio.
        share = (YEAR - 1900) / 100
        place = direction(line, 60) * (1 - share) + direction(line, 75) * share
        place /= np.linalg.norm(place)
        color = float(line[109:114]) if line[109:114].strip() else 0.6
        rows.append((float(line[102:107]), color, place))
    rows.sort(key=lambda row: row[0])
    text = "# Estrellas a simple vista, en las posiciones de 1943. Yale Bright Star Catalogue. Lo genera tools/textures/build_sky.py\n"
    text += "# x (hacia el punto vernal), y, z (hacia el polo norte), magnitud, color B-V\n"
    text += "".join(f"{p[0]:.5f},{p[1]:.5f},{p[2]:.5f},{m:.2f},{c:.2f}\n" for m, c, p in rows)
    (ASSETS / "data/stars.csv").write_text(text, encoding="utf-8")
    print(len(rows), "estrellas; las más brillantes:", [row[0] for row in rows[:5]])


def moon(photo):
    """La cara visible, con el norte arriba."""
    image = np.asarray(Image.open(photo).convert("RGB"), dtype=np.float64) / 255
    height, width = image.shape[:2]
    # De a cuatro muestras por lado, para que no quede dentada.
    axis = (np.arange(SIZE * 4) + 0.5) / (SIZE * 2) - 1
    x, y = np.meshgrid(axis, -axis)
    # Un poco más allá del borde se repite el borde: así no asoma negro al suavizar.
    r = np.hypot(x, y)
    x, y = np.where(r > 0.995, x / r * 0.995, x), np.where(r > 0.995, y / r * 0.995, y)
    z = np.sqrt(1 - x * x - y * y)
    u = ((np.arctan2(x, z) / (2 * np.pi) + 0.5) * width).astype(int) % width
    v = np.clip((0.5 - np.arcsin(y) / np.pi) * height, 0, height - 1).astype(int)
    disc = image[v, u].reshape(SIZE, 4, SIZE, 4, 3).mean(axis=(1, 3))
    out = ASSETS / "textures/sky"
    out.mkdir(parents=True, exist_ok=True)
    Image.fromarray((disc * 255).round().astype(np.uint8)).save(out / "moon.png", optimize=True)


stars(sys.argv[1])
moon(sys.argv[2])
