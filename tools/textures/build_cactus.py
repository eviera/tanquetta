"""Dibuja la textura de las chumberas en KTX2, sin material externo.

Cuatro cuadros de paleta: dos adultas, una joven y una leñosa para el tronco.
Uso: python build_cactus.py CARPETA_TRABAJO
"""

import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter

WORK = Path(sys.argv[1])
OUT = Path(__file__).resolve().parents[2] / "assets" / "textures" / "terrain"
SIZE = 512
rng = np.random.default_rng(1943)


def noise(sigma):
    field = gaussian_filter(rng.standard_normal((SIZE, SIZE)), sigma, mode="wrap")
    return (field - field.mean()) / field.std()


def pad(green, dust, cork):
    """Devuelve color sRGB y altura de una paleta. `cork` es cuánto está cubierta de corteza."""
    y, x = np.mgrid[0:SIZE, 0:SIZE] / SIZE
    broad, fine = noise(38), noise(2.2)
    color = np.asarray(green)[None, None] * (1 + 0.10 * broad + 0.045 * fine)[..., None]
    height = 0.9 * noise(20) + 0.10 * fine
    # Areolas en rombo, con su manojo de espinas.
    step = 1 / 9
    jitter = 0.16 * noise(26)
    row = np.floor(y / step * 1.15 + jitter)
    u = (x / step + 0.5 * (row % 2) + jitter) % 1 - 0.5
    v = (y / step * 1.15 + jitter) % 1 - 0.5
    away = np.hypot(u, v)
    swell, dot = np.exp(-((away / 0.26) ** 2)), np.exp(-((away / 0.075) ** 2))
    angle = np.arctan2(v, u)
    spines = np.exp(-((away / 0.24) ** 2)) * np.clip(np.cos(angle * 5 + broad) * 6 - 5.1, 0, 1)
    height += 2.2 * swell - 1.0 * dot
    color = color * (1 - 0.30 * dot[..., None]) + np.array([0.86, 0.80, 0.62]) * (0.55 * dot + 0.55 * spines)[..., None]
    # Cicatrices, corteza que sube desde la base (abajo en la imagen) y polvo.
    scar = np.clip(noise(7) - 1.75, 0, 1)
    bark = np.clip(cork * 1.6 - 0.55 + 0.35 * broad + 0.9 * np.clip(y - 0.80, 0, 1) * 4, 0, 1)
    bark = np.maximum(bark, 0.8 * scar)[..., None]
    wood = np.array([0.47, 0.39, 0.29]) * (1 + 0.16 * noise(3) + 0.12 * broad)[..., None]
    color = color * (1 - bark) + wood * bark
    height += 1.6 * bark[..., 0] * noise(4)
    veil = np.clip(dust + 0.13 * noise(24), 0, 0.8)[..., None]
    return color * (1 - veil) + np.array([0.71, 0.61, 0.47]) * veil, height


def write(name, data, srgb):
    WORK.mkdir(parents=True, exist_ok=True)
    png = WORK / f"{name}.png"
    Image.fromarray((np.clip(data, 0, 1) * 255 + 0.5).astype(np.uint8)).save(png, compress_level=1)
    subprocess.run(
        ["basisu", "-ktx2", "-uastc", "-uastc_level", "1", "-uastc_rdo_l", "0.6", "-ktx2_zstandard_level", "12", "-mipmap",
         "-srgb" if srgb else "-linear", str(png), "-output_file", str(OUT / f"{name}.ktx2")],
        check=True, stdout=subprocess.DEVNULL,
    )
    print(name, flush=True)


# En el orden de los cuadros del modelo: abajo a la izquierda, abajo a la derecha, arriba a la izquierda, arriba a la derecha.
tiles = [
    pad((0.38, 0.43, 0.29), 0.24, 0.14),
    pad((0.42, 0.45, 0.32), 0.32, 0.24),
    pad((0.46, 0.51, 0.32), 0.16, 0.0),
    pad((0.39, 0.40, 0.29), 0.34, 0.85),
]
rows = lambda k: np.concatenate([np.concatenate([tiles[2][k], tiles[3][k]], 1), np.concatenate([tiles[0][k], tiles[1][k]], 1)], 0)
write("scatter_cactus_color", rows(0), True)
height = gaussian_filter(rows(1), 1.0)
dy, dx = np.gradient(height)
normal = np.dstack([-dx * 2.2, dy * 2.2, np.ones_like(dx)])
normal /= np.linalg.norm(normal, axis=-1, keepdims=True)
write("scatter_cactus_normal", normal * 0.5 + 0.5, False)
