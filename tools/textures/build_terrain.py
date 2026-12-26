"""Prepara las texturas de suelo, rocas y arbustos (Poly Haven, CC0) en KTX2.

En las normales del suelo, el canal azul lleva la oclusión: la Z se reconstruye en el shader.
Uso: python build_terrain.py CARPETA_DESCARGAS CARPETA_TRABAJO
"""

import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image

SOURCE, WORK = map(Path, sys.argv[1:3])
OUT = Path(__file__).resolve().parents[2] / "assets" / "textures" / "terrain"
# Capa: (textura, color medio deseado en sRGB, cuánto se acerca a ese color, contraste)
LAYERS = {
    "sand": ("dense_sand", (0.70, 0.61, 0.485), 0.95, 1.15),
    "gravel": ("dry_ground_rocks", (0.60, 0.515, 0.415), 0.90, 1.0),
    "rock": ("rock_boulder_dry", (0.575, 0.495, 0.41), 0.85, 1.15),
}
PROPS = {
    "boulder_a": ("namaqualand_boulder_03", (0.60, 0.49, 0.37), 0.6),
    "boulder_b": ("namaqualand_boulder_05", (0.61, 0.52, 0.41), 0.6),
    "rock": ("namaqualand_boulders_01", (0.58, 0.48, 0.37), 0.6),
    "stone": ("namaqualand_stones_01", (0.57, 0.48, 0.38), 0.6),
    "shrub": ("shrub_02", (0.40, 0.37, 0.24), 0.5),
}


def read(path, mode="RGB"):
    return np.asarray(Image.open(path).convert(mode), np.float32) / 255


def find(folder, *tags):
    return next(p for p in sorted((SOURCE / folder).rglob("*")) if p.is_file() and any(t in p.stem for t in tags))


def grade(color, target, strength, contrast=1.0, mask=None):
    mean = color[mask].mean(0) if mask is not None else color.mean((0, 1))
    graded = np.asarray(target) + (color - mean) * contrast
    # Se lleva la variación de tono hacia la del color buscado sin perder el detalle.
    grey = graded.mean(-1, keepdims=True) * np.asarray(target) / np.mean(target)
    return np.clip(graded + (grey - graded) * strength * 0.6, 0, 1) if strength else color


def write(name, data, srgb):
    WORK.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    png = WORK / f"{name}.png"
    Image.fromarray((np.clip(data, 0, 1) * 255 + 0.5).astype(np.uint8)).save(png, compress_level=1)
    subprocess.run(
        ["basisu", "-ktx2", "-uastc", "-uastc_level", "1", "-uastc_rdo_l", "0.6", "-ktx2_zstandard_level", "12", "-mipmap",
         "-srgb" if srgb else "-linear", str(png), "-output_file", str(OUT / f"{name}.ktx2")],
        check=True, stdout=subprocess.DEVNULL,
    )
    print(name, flush=True)


for name, (folder, target, strength, contrast) in LAYERS.items():
    write(f"{name}_color", grade(read(SOURCE / folder / next(p.name for p in (SOURCE / folder).glob("Diffuse.*"))), target, strength, contrast), True)
    normal = read(next((SOURCE / folder).glob("nor_gl.*")))
    ao = read(next((SOURCE / folder).glob("arm.*")))[..., 0]
    write(f"{name}_normal", np.dstack([normal[..., 0], normal[..., 1], ao]), False)

for name, (folder, target, strength) in PROPS.items():
    source = Image.open(find(folder, "_diff"))
    color = np.asarray(source.convert("RGBA"), np.float32) / 255
    alpha = color[..., 3]
    try:
        alpha = read(find(folder, "_alpha", "_opacity", "_mask"), "L")
    except StopIteration:
        pass
    graded = grade(color[..., :3], target, strength, mask=alpha > 0.5)
    write(f"scatter_{name}_color", np.dstack([graded, alpha]) if alpha.min() < 0.9 else graded, True)
    write(f"scatter_{name}_normal", read(find(folder, "_nor_gl")), False)
