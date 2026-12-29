"""Prepara las texturas del campo y del pueblo (Poly Haven, CC0) en KTX2: suelo, calles, follaje, paredes, techos y carteles.

Las de las calles y las de las casas van apiladas, una capa por material, así todo un pueblo se dibuja con muy pocas órdenes. En el
color, la transparencia lleva la rugosidad; en el relieve, el azul lleva la oclusión.
Uso: python build_town.py TEXTURAS_POLY_HAVEN RAMAS CARPETA_TRABAJO TIPOGRAFÍA
(las ramas las saca `tools/blender/render_foliage.py`; la tipografía es Oswald, con licencia OFL, y no se incluye)
"""

import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

SOURCE, SPRAYS, WORK, FONT = map(Path, sys.argv[1:5])
OUT = Path(__file__).resolve().parents[2] / "assets" / "textures"

# Suelo del campo, en el lugar de la arena, el pedregullo y la roca: (textura, color medio en sRGB, cuánto se acerca, contraste)
GROUND = {
    "grass": ("forrest_ground_01", (0.40, 0.44, 0.255), 0.55, 1.05),
    "meadow": ("leafy_grass", (0.44, 0.46, 0.27), 0.75, 0.95),
    "crag": ("mossy_rock", (0.43, 0.43, 0.38), 0.5, 1.0),
}
# Calles, en el orden de `terrain.wesl`.
STREETS = [
    ("brown_mud_03", (0.40, 0.335, 0.265), 0.6, 1.0),
    ("asphalt_02", (0.375, 0.375, 0.385), 0.3, 1.0),
    ("cobblestone_floor_04", (0.53, 0.50, 0.45), 0.4, 0.9),
]
# Materiales de las casas, en el orden de `Stuff` (crates/game/src/town/mesh.rs). Los claros se pintan de cada color en el juego.
HOUSES = [
    ("white_plaster_02", (0.83, 0.82, 0.80), 0.5, 1.25),
    ("white_plaster_rough_01", (0.78, 0.76, 0.70), 0.45, 1.5),
    ("castle_wall_varriation", (0.60, 0.565, 0.50), 0.55, 0.9),
    ("white_sandstone_blocks_02", (0.77, 0.725, 0.64), 0.3, 0.9),
    ("red_brick_03", (0.52, 0.345, 0.29), 0.3, 1.0),
    ("clay_roof_tiles_03", (0.56, 0.33, 0.235), 0.4, 0.9),
    ("roof_07", (0.45, 0.385, 0.31), 0.25, 1.0),
    ("roof_slates_03", (0.385, 0.40, 0.435), 0.2, 1.1),
    ("weathered_planks", (0.43, 0.365, 0.31), 0.3, 1.1),
    ("wood_planks_grey", (0.72, 0.715, 0.70), 0.5, 1.5),
    ("corrugated_iron_02", (0.55, 0.53, 0.51), 0.4, 1.2),
    ("plastered_wall_04", (0.84, 0.84, 0.84), 0.6, 1.0),
]
# En el orden de `Trade` (crates/map/src/town/building.rs): texto, color del cartel y de las letras.
SIGNS = [
    ("CAFÉ DE LA PLACE", (112, 28, 26), (240, 222, 178)),
    ("BOULANGERIE", (196, 160, 92), (64, 30, 16)),
    ("ÉPICERIE", (34, 74, 52), (236, 224, 190)),
    ("BOUCHERIE", (148, 34, 30), (246, 238, 226)),
    ("TABAC", (150, 44, 28), (244, 214, 130)),
    ("PHARMACIE", (232, 228, 212), (22, 92, 62)),
    ("QUINCAILLERIE", (42, 56, 82), (228, 220, 200)),
    ("HÔTEL DU NORD", (226, 214, 184), (52, 44, 40)),
    ("TAILLEUR", (62, 52, 48), (222, 196, 140)),
    ("LIBRAIRIE", (38, 60, 66), (230, 214, 172)),
    ("GARAGE", (222, 212, 190), (150, 40, 28)),
    ("ENTREPÔT", (206, 198, 178), (40, 40, 44)),
]


def read(path, mode="RGB", size=None):
    image = Image.open(path).convert(mode)
    return np.asarray(image.resize((size, size), Image.LANCZOS) if size else image, np.float32) / 255


def grade(color, target, strength, contrast=1.0):
    """Lleva la textura a un color medio sin perder el detalle."""
    graded = np.asarray(target) + (color - color.mean((0, 1))) * contrast
    grey = graded.mean(-1, keepdims=True) * np.asarray(target) / np.mean(target)
    return np.clip(graded + (grey - graded) * strength, 0, 1)


def save(name, data):
    WORK.mkdir(parents=True, exist_ok=True)
    path = WORK / f"{name}.png"
    Image.fromarray((np.clip(data, 0, 1) * 255 + 0.5).astype(np.uint8)).save(path, compress_level=1)
    return path


def pack(folder, name, layers, srgb):
    """Comprime una imagen, o varias apiladas."""
    files = [save(f"{name}_{i}", layer) for i, layer in enumerate(layers)]
    (OUT / folder).mkdir(parents=True, exist_ok=True)
    stack = ["-tex_type", "2darray"] if len(files) > 1 else []
    subprocess.run(
        ["basisu", "-ktx2", "-uastc", "-uastc_level", "1", "-uastc_rdo_l", "0.6", "-ktx2_zstandard_level", "12", "-mipmap", *stack,
         "-srgb" if srgb else "-linear", *[part for file in files for part in ("-file", str(file))],
         "-output_file", str(OUT / folder / f"{name}.ktx2")],
        check=True, stdout=subprocess.DEVNULL,
    )
    print(name, len(files), flush=True)


def material(recipe, size, whole_slates=False):
    folder, target, strength, contrast = recipe
    color = read(SOURCE / folder / "Diffuse.jpg", size=size)
    normal = read(next((SOURCE / folder).glob("nor_gl.*")), size=size)
    arm = read(next((SOURCE / folder).glob("arm.*")), size=size)
    if folder == "roof_slates_03":
        # Arriba trae la hilera de la cumbrera: se tapa con otras dos, o se repetiría cada tres metros.
        strip = size // 16
        for image in (color, normal, arm):
            image[:strip] = image[strip : 2 * strip]
    return grade(color, target, strength, contrast), normal, arm


def ground():
    for name, recipe in GROUND.items():
        color, normal, arm = material(recipe, 2048)
        pack("terrain", f"{name}_color", [color], True)
        pack("terrain", f"{name}_normal", [np.dstack([normal[..., :2], arm[..., 0]])], False)


def stack(folder, name, recipes, size):
    made = [material(recipe, size) for recipe in recipes]
    pack(folder, f"{name}_color", [np.dstack([color, arm[..., 1]]) for color, _, arm in made], True)
    pack(folder, f"{name}_normal", [np.dstack([normal[..., :2], arm[..., 0]]) for _, normal, arm in made], False)


def bleed(color, alpha):
    """Completa lo transparente con el promedio de lo que tiene más cerca: cada vez más grueso, hasta un solo punto."""
    if color.shape[0] == 1:
        return color / np.maximum(alpha, 1e-6)
    halve = lambda data: (data[::2, ::2] + data[1::2, ::2] + data[::2, 1::2] + data[1::2, 1::2]) / 4
    coarse = bleed(halve(color), halve(alpha)).repeat(2, 0).repeat(2, 1)
    return color + coarse * (1 - np.minimum(alpha, 1))


def foliage():
    """Tres ramas y la corteza, en una imagen de 2 × 2. El color sigue más allá del borde de cada hoja: si no, de lejos quedan negras."""
    side = 512
    color, normal = np.zeros((2 * side, 2 * side, 4), np.float32), np.zeros((2 * side, 2 * side, 3), np.float32)
    normal[:] = (0.5, 0.5, 1.0)
    leaves = {1: (0.335, 0.415, 0.175), 4: (0.335, 0.415, 0.175), 3: (0.30, 0.365, 0.16)}
    for spray, (x, y) in zip((1, 4, 3), ((0, 0), (1, 0), (0, 1))):
        rgba = read(SPRAYS / f"spray_{spray}_color.png", "RGBA")
        bumps = read(SPRAYS / f"spray_{spray}_normal.png", "RGBA")
        alpha = rgba[..., 3:]
        filled = bleed(rgba[..., :3] * alpha, alpha)
        seen = filled[alpha[..., 0] > 0.5]
        filled = np.clip(np.asarray(leaves[spray]) * (0.35 + 0.65 * filled / seen.mean(0)), 0, 1)
        area = (slice(y * side, (y + 1) * side), slice(x * side, (x + 1) * side))
        # Las hojas se ven un poco más llenas: compensa lo que se pierde al alejarse.
        color[area] = np.dstack([filled, np.clip(alpha[..., 0] * 1.35, 0, 1)])
        lean = (bumps[..., :3] - 0.5) * alpha * 0.55 + (0.5, 0.5, 0.5)
        lean[..., 2] = 1.0
        normal[area] = lean
    bark, bumps, _ = material(("bark_willow", (0.36, 0.315, 0.265), 0.5, 1.0), side)
    color[side:, side:] = np.dstack([bark, np.ones((side, side))])
    normal[side:, side:] = bumps
    pack("terrain", "foliage_color", [color], True)
    pack("terrain", "foliage_normal", [normal], False)


def signs():
    """Una tira por negocio, pintada a mano y gastada."""
    wide, tall = 1024, 128
    sheet = Image.new("RGB", (wide, tall * len(SIGNS)))
    pen = ImageDraw.Draw(sheet)
    for i, (text, board, ink) in enumerate(SIGNS):
        top = i * tall
        pen.rectangle((0, top, wide, top + tall), fill=board)
        pen.rectangle((10, top + 9, wide - 11, top + tall - 10), outline=ink, width=3)
        font = ImageFont.truetype(str(FONT), 82)
        spacing, widths = 9, [pen.textlength(letter, font=font) for letter in text]
        whole = sum(widths) + spacing * (len(text) - 1)
        squeeze = min(1.0, (wide - 90) / whole)
        strip = Image.new("L", (int(whole) + 8, tall), 0)
        brush, x = ImageDraw.Draw(strip), 0
        for letter, width in zip(text, widths):
            brush.text((x, tall / 2 + 1), letter, font=font, fill=255, anchor="lm")
            x += width + spacing
        strip = strip.resize((int(strip.width * squeeze), tall), Image.LANCZOS)
        sheet.paste(ink, ((wide - strip.width) // 2, top), strip)
    color = np.asarray(sheet, np.float32) / 255
    worn = read(SOURCE / "white_plaster_rough_01" / "Diffuse.jpg", "L", 1024)
    worn = np.tile(worn, (2, 1))[: color.shape[0], :, None]
    faded = color * (0.80 + 0.45 * (worn - worn.mean())) + 0.035
    pack("town", "signs", [faded], True)


signs()
foliage()
ground()
stack("terrain", "street", STREETS, 1024)
stack("town", "house", HOUSES, 1024)
