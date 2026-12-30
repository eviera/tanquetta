"""Repinta los tanques para Túnez 1943 y genera texturas KTX2 comprimidas con mipmaps.

Trabaja en espacio de tanque gracias a los mapas que hornea `tools/blender/build_tanks.py`: para cada téxel
se conoce su posición en metros, su orientación y su oclusión. Con eso se distribuyen polvo, desgaste y marcas.

Requiere Python con numpy, scipy y pillow, y el comando `basisu` (brew install basis_universal).
Uso: python paint_tanks.py MODELO CARPETA_TEXTURAS_ORIGINALES CARPETA_HORNEADO CARPETA_TRABAJO
"""

import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage

MODEL, SOURCE, BAKED, WORK = sys.argv[1], *map(Path, sys.argv[2:5])
OUT = Path(__file__).resolve().parents[2] / "assets" / "textures" / "tanks"

# Colores en sRGB. Pintura del Afrika Korps de 1941-42 (Gelbbraun), aclarada por el sol, y verde oliva de EE. UU.
DAK_SAND = np.array([0.640, 0.525, 0.345])
PANZER_GREY = np.array([0.245, 0.250, 0.260])
OLIVE_DRAB = np.array([0.305, 0.290, 0.185])
DUST = np.array([0.735, 0.620, 0.450])
STEEL = np.array([0.33, 0.31, 0.29])


def smoothstep(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def mix(a, b, t):
    return a + (b - a) * (t[..., None] if np.ndim(a) == 3 or np.ndim(b) == 3 else t)


def value_noise(p, seed):
    """Ruido de valor 3D, continuo entre islas de UV porque depende de la posición real."""
    cell = np.floor(p).astype(np.int64)
    f = (p - cell).astype(np.float32)
    f = f * f * (3 - 2 * f)
    total = np.zeros(p.shape[:-1], np.float32)
    for corner in range(8):
        o = np.array([corner & 1, corner >> 1 & 1, corner >> 2 & 1])
        q = cell + o
        h = (q[..., 0] * 374761393 + q[..., 1] * 668265263 + q[..., 2] * 2147483647 + seed * 1274126177) & 0xFFFFFFFF
        h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
        value = ((h ^ (h >> 16)) & 0xFFFF).astype(np.float32) / 65535
        total += value * np.prod(np.where(o, f, 1 - f), axis=-1)
    return total


def fbm(p, scale, seed, octaves=4):
    out, amplitude = 0.0, 0.5
    for i in range(octaves):
        out = out + amplitude * value_noise(p * scale * 2**i, seed + i)
        amplitude /= 2
    return out / (1 - 0.5**octaves)


def star_mask(u, v, size=512):
    """Estrella blanca de cinco puntas; u y v van de −1 a 1."""
    im = Image.new("L", (size, size))
    a = np.pi / 2 + np.arange(10) * np.pi / 5
    r = np.where(np.arange(10) % 2 == 0, 0.98, 0.98 * 0.382)
    ImageDraw.Draw(im).polygon([(size / 2 * (1 + x), size / 2 * (1 - y)) for x, y in zip(r * np.cos(a), r * np.sin(a))], fill=255)
    return sample(im, u, v)


def palm_mask(u, v, size=512):
    """Palmera del Afrika Korps, sin la esvástica."""
    im = Image.new("L", (size, size))
    d = ImageDraw.Draw(im)

    def pt(x, y):
        return (size / 2 * (1 + x), size / 2 * (1 - y))

    d.polygon([pt(-0.09, -0.95), pt(0.11, -0.95), pt(0.045, 0.25), pt(-0.035, 0.25)], fill=255)
    d.polygon([pt(-0.42, -0.98), pt(0.42, -0.98), pt(0.2, -0.86), pt(-0.2, -0.86)], fill=255)
    for angle, length, droop in ((8, 0.88, 0.62), (38, 0.88, 0.45), (68, 0.75, 0.2), (112, 0.75, 0.2), (142, 0.88, 0.45), (172, 0.88, 0.62)):
        t = np.linspace(0, 1, 24)
        x = np.cos(np.radians(angle)) * length * t
        y = 0.25 + np.sin(np.radians(angle)) * length * 0.8 * t - droop * t**2.2
        w = 0.085 * np.sin(np.pi * np.clip(t * 0.93 + 0.07, 0, 1)) + 0.01
        d.polygon([pt(a, b + c) for a, b, c in zip(x, y, w)] + [pt(a, b - c * 1.5) for a, b, c in zip(x[::-1], y[::-1], w[::-1])], fill=255)
    return sample(im, u, v)


def cross_masks(u, v):
    """Balkenkreuz: cruz negra con contorno blanco abierto en las puntas."""
    au, av = np.abs(u), np.abs(v)
    inside = (au < 1) & (av < 1)
    black = inside & ((au < 0.17) | (av < 0.17))
    white = inside & ~black & ((au < 0.36) | (av < 0.36)) & (np.maximum(au, av) > 0.17)
    return black.astype(np.float32), white.astype(np.float32)


def sample(im, u, v):
    a = np.asarray(im, np.float32) / 255
    n = a.shape[0]
    inside = (np.abs(u) < 1) & (np.abs(v) < 1)
    out = ndimage.map_coordinates(a, [(1 - v) / 2 * (n - 1), (u + 1) / 2 * (n - 1)], order=1, mode="constant")
    return out * inside


class Surface:
    """Texturas y mapas horneados de un material, todos a la misma resolución."""

    def __init__(self, bake_name, color, normal, rough, metal, size):
        self.size = size
        self.color = self.read(color, "RGB")
        self.normal = self.read(normal, "RGB")
        self.rough = self.read(rough, "L")
        self.metal = self.read(metal, "L") if metal else np.zeros((size, size), np.float32)
        position = self.bake(bake_name, "position")
        self.covered = position[..., 3] > 0.5
        # Fuera de las islas se copia el téxel cubierto más cercano, para que los mipmaps no sangren.
        self.fill = ndimage.distance_transform_edt(~self.covered, return_distances=False, return_indices=True)
        self.p = self.expand(position[..., :3])
        self.n = self.expand(self.bake(bake_name, "normal")[..., :3])
        self.ao = np.clip(self.expand(self.bake(bake_name, "ao")[..., 0]), 0, 1)
        slope = np.hypot(self.normal[..., 0] - 0.5, self.normal[..., 1] - 0.5)
        self.edge = np.clip(ndimage.gaussian_filter(slope, 1.2 * size / 2048) * 5, 0, 1)

    def read(self, path, mode):
        # Los originales en glTF traen la rugosidad en el canal verde y el metal en el azul de una misma imagen.
        if isinstance(path, tuple):
            image = Image.open(path[0]).convert("RGB").getchannel(path[1])
            return np.asarray(image.resize((self.size, self.size), Image.LANCZOS), np.float32) / 255
        return np.asarray(Image.open(path).convert(mode).resize((self.size, self.size), Image.LANCZOS), np.float32) / 255

    def bake(self, name, kind):
        a = np.load(BAKED / f"{name}_{kind}.npy").astype(np.float32)
        step = self.size / a.shape[0]
        if step == 1:
            return a
        order = 0 if kind == "position" else 1
        if step > 1 and kind == "position":
            # Interpolar solo donde hay datos evita puntos fantasma entre islas.
            smooth = ndimage.zoom(a, (step, step, 1), order=1)
            valid = ndimage.zoom((a[..., 3] > 0.5).astype(np.float32), step, order=1) > 0.999
            nearest = np.repeat(np.repeat(a, int(step), 0), int(step), 1)
            return np.where(valid[..., None], smooth, nearest)
        return ndimage.zoom(a, (step, step, 1), order=order)

    def expand(self, a):
        return a[tuple(self.fill)]

    def dust(self, strength, floor=1.0):
        """Polvo: superficies horizontales, rincones y todo lo que está cerca del suelo."""
        big, fine = fbm(self.p, 2.2, 11), fbm(self.p, 26.0, 23)
        up = smoothstep(0.35, 0.95, self.n[..., 2])
        low = 1 - smoothstep(0.15 * floor, 1.15 * floor, self.p[..., 2])
        corners = 1 - smoothstep(0.35, 0.85, self.ao)
        amount = 0.10 + 0.42 * up + 0.50 * low + 0.22 * corners
        amount *= 0.45 + 0.95 * smoothstep(0.25, 0.75, big)
        amount *= 0.65 + 0.7 * smoothstep(0.3, 0.7, fine)
        amount = np.clip(amount * strength, 0, 0.88)
        self.color = mix(self.color, DUST * (0.86 + 0.28 * fine[..., None]), amount)
        self.rough = mix(self.rough, 0.96, amount)
        self.metal = self.metal * (1 - amount)

    def decal(self, mask, color, wear_seed):
        """Marca pintada: gastada con ruido y siguiendo el relieve."""
        worn = smoothstep(0.30, 0.48, fbm(self.p, 14, wear_seed)) * (1 - 0.7 * self.edge)
        self.color = mix(self.color, np.asarray(color), mask * worn * 0.92)
        self.rough = mix(self.rough, 0.8, mask * worn)

    def soften_normal(self, sigma, min_area):
        """Suaviza el relieve solo dentro de las islas grandes, sin mezclar islas vecinas del atlas."""
        jump = np.zeros(self.covered.shape, bool)
        for axis in (0, 1):
            step = np.linalg.norm(np.diff(self.p, axis=axis), axis=-1) > 0.03
            jump |= np.pad(step, [(0, 1) if a == axis else (0, 0) for a in (0, 1)])
        labels, count = ndimage.label(self.covered & ~jump)
        area = np.bincount(labels.ravel(), minlength=count + 1)
        area[0] = 0
        for index in np.flatnonzero(area > min_area):
            box = ndimage.find_objects((labels == index).astype(np.uint8))[0]
            inside = (labels[box] == index).astype(np.float32)
            weight = np.maximum(ndimage.gaussian_filter(inside, sigma), 1e-4)
            for channel in range(3):
                layer = self.normal[box][..., channel]
                smooth = ndimage.gaussian_filter(layer * inside, sigma) / weight
                layer[inside > 0] = smooth[inside > 0]

    def save(self, name, normal_size=None, orm_size=None):
        WORK.mkdir(parents=True, exist_ok=True)
        for kind, data, size in (
            ("color", self.expand(self.color), self.size),
            ("normal", self.normal, normal_size or self.size),
            ("orm", np.dstack([self.ao, self.expand(self.rough), self.expand(self.metal)]), orm_size or self.size),
        ):
            im = Image.fromarray((np.clip(data, 0, 1) * 255 + 0.5).astype(np.uint8))
            if size != self.size:
                im = im.resize((size, size), Image.LANCZOS)
            im.save(WORK / f"{name}_{kind}.png", compress_level=1)


def paint_panzer(s, structural, streaked=False):
    lum = s.color.mean(-1)
    chroma = s.color.max(-1) - s.color.min(-1)
    warm = s.color[..., 0] - s.color[..., 2]
    # Se conserva lo que no es chapa pintada: madera, óxido vivo, cruces y números.
    keep = smoothstep(0.09, 0.16, chroma)
    if not structural:
        keep = np.maximum(keep, smoothstep(0.43, 0.52, lum))
    grime = smoothstep(0.012, 0.040, warm) * (1 - keep)

    big, mid, fine = fbm(s.p, 1.3, 1), fbm(s.p, 7.0, 2), fbm(s.p, 45.0, 3)
    detail = np.clip(lum / 0.30, 0.45, 1.35) ** 0.45
    sand = DAK_SAND * (detail * (0.88 + 0.24 * big) * (0.94 + 0.12 * fine))[..., None]
    sand = mix(sand, DAK_SAND * np.array([0.72, 0.68, 0.64]), grime * 0.55)
    painted = mix(sand, s.color, keep)

    # El amarillo se aplicaba encima del gris de fábrica: se salta en bordes y zonas de roce.
    traffic = smoothstep(0.62, 0.88, mid + 0.55 * s.edge + 0.08 * s.n[..., 2])
    chips = traffic * smoothstep(0.50, 0.58, fine + 0.22 * s.edge) * (1 - keep)
    painted = mix(painted, PANZER_GREY * (0.8 + 0.5 * fine[..., None]), chips * 0.9)
    bare = smoothstep(0.78, 0.9, s.edge * 0.9 + fine * 0.45) * chips
    painted = mix(painted, STEEL, bare)
    s.color = painted
    s.rough = np.clip(mix(np.maximum(s.rough, 0.62), 0.45, bare), 0, 1)
    s.metal = np.maximum(s.metal * 0.4, bare * 0.8)
    if streaked:
        # Chorreaduras verticales de óxido y mugre en las chapas laterales.
        streak_p = s.p * np.array([22.0, 22.0, 1.1])
        streaks = smoothstep(0.62, 0.95, value_noise(streak_p * 2.2, 71)) * smoothstep(0.4, 0.7, mid) * (1 - np.abs(s.n[..., 2])) * (1 - keep)
        s.color = mix(s.color, s.color * np.array([0.70, 0.60, 0.50]), streaks * 0.40)


def paint_sherman(s):
    lum = s.color.mean(-1)
    r, g, b = s.color[..., 0], s.color[..., 1], s.color[..., 2]
    # Insignias posteriores (azules y naranjas): se tapan con la pintura de alrededor.
    foreign = (b - r > 0.10) | (r - b > 0.25)
    foreign = ndimage.binary_dilation(foreign, iterations=max(1, s.size // 170))
    emblem = ndimage.binary_dilation(foreign, iterations=s.size // 200)
    lum = np.where(emblem, 0.33, lum)
    white = smoothstep(0.50, 0.62, lum) * (s.metal < 0.5)
    paint = smoothstep(0.10, 0.20, lum) * (1 - white)

    big, mid, fine = fbm(s.p, 1.1, 5), fbm(s.p, 8.0, 6), fbm(s.p, 42.0, 7)
    detail = np.clip(lum / 0.32, 0.3, 1.35)
    olive = OLIVE_DRAB * (detail**0.7 * (0.86 + 0.28 * big) * (0.93 + 0.14 * fine))[..., None]
    # El sol aclara y amarillea la pintura en las superficies expuestas.
    olive = mix(olive, olive * np.array([1.20, 1.14, 1.05]), smoothstep(0.2, 0.9, s.n[..., 2]) * 0.8)
    s.color = mix(s.color, olive, paint)
    chips = smoothstep(0.78, 1.0, mid + 0.6 * s.edge) * smoothstep(0.55, 0.63, fine + 0.2 * s.edge) * paint
    s.color = mix(s.color, np.array([0.17, 0.155, 0.12]), chips * 0.65)
    s.rough = np.maximum(s.rough, 0.58)
    s.metal = s.metal * (1 - paint * 0.8)


def paint_tracks(s, rubber):
    """Acero bruñido por la arena en las caras de contacto; goma en las del Sherman."""
    lum = s.color.mean(-1, keepdims=True)
    fine = fbm(s.p, 40, 9)
    base = np.array([0.20, 0.185, 0.17]) if rubber else np.array([0.36, 0.30, 0.24])
    s.color = base * (0.55 + 1.6 * lum) * (0.85 + 0.3 * fine[..., None])
    s.rough = np.clip(np.maximum(s.rough, 0.55), 0, 1)
    s.metal = s.metal * (0.2 if rubber else 0.6)


def panzer_ii():
    def surface(name, size, metal=True):
        f = str(SOURCE / f"Panzer_II_{name}_")
        return Surface(name, f + "BaseColor.png", f + "Normal.png", f + "Roughness.png", f + "Metallic.png" if metal else None, size)

    def body():
        s = surface("Body", 4096)
        paint_panzer(s, True, streaked=True)
        # Palmera en la chapa lateral de la superestructura, delante de la cruz.
        x, y, z = s.p[..., 0], s.p[..., 1], s.p[..., 2]
        side = (np.abs(s.n[..., 0]) > 0.7) & (np.abs(x) > 0.5)
        black, white = cross_masks((y - 0.62) / 0.125, (z - 1.21) / 0.125)
        s.decal(white * side, [0.84, 0.82, 0.76], 33)
        s.decal(black * side, [0.07, 0.07, 0.07], 33)
        s.decal(palm_mask((y + 0.02) * -np.sign(x) / 0.12, (z - 1.21) / 0.12) * side, [0.86, 0.83, 0.74], 31)
        s.dust(0.62)
        s.save("panzer_ii_body", orm_size=2048)

    def turret():
        s = surface("Turret_n_Tools", 4096)
        paint_panzer(s, False, streaked=True)
        # Acero pavonado: caño del cañón de 2 cm y MG 34 (piezas delante del mantelete).
        x, y, z = s.p[..., 0], s.p[..., 1], s.p[..., 2]
        barrel = (np.hypot(x + 0.40, z - 1.61) < 0.075) & (y > 0.99)
        mg = (np.hypot(x - 0.17, z - 1.60) < 0.05) & (y > 0.97)
        steel = (barrel | mg).astype(np.float32) * (0.80 + 0.2 * smoothstep(0.3, 0.6, fbm(s.p, 18, 61)))
        s.color = mix(s.color, np.array([0.135, 0.135, 0.14]), steel)
        s.rough = mix(s.rough, 0.42, steel)
        s.metal = mix(s.metal, 0.75, steel)
        s.dust(0.45)
        s.save("panzer_ii_turret_n_tools", orm_size=2048)

    def wheels():
        s = surface("Wheels", 2048)
        paint_panzer(s, False)
        # Llantas de goma.
        radius = np.full(s.p.shape[:2], 9.0, np.float32)
        for y, z in ((1.22, 0.345), (0.60, 0.345), (-0.01, 0.345), (-0.62, 0.345), (-1.27, 0.345)):
            radius = np.minimum(radius, np.hypot(s.p[..., 1] - y, s.p[..., 2] - z))
        rubber = smoothstep(0.243, 0.252, radius) * (radius < 0.36) * (np.abs(s.p[..., 0]) > 0.70) * (s.p[..., 2] < 0.70)
        s.color = mix(s.color, np.array([0.13, 0.125, 0.12]), rubber * 0.95)
        s.dust(0.50)
        s.save("panzer_ii_wheels")

    def tracks():
        s = surface("Tracks", 2048)
        paint_tracks(s, rubber=False)
        s.dust(0.42)
        s.save("panzer_ii_tracks")

    def misc():
        s = surface("Misc", 2048)
        paint_panzer(s, False)
        s.dust(0.6)
        s.save("panzer_ii_misc")

    def sandbags():
        s = surface("Sandbags", 1024, metal=False)
        s.color = np.clip(s.color * np.array([1.18, 1.12, 1.0]), 0, 1)
        s.dust(0.5)
        s.save("panzer_ii_sandbags")

    return [body, turret, wheels, tracks, misc, sandbags]


def tiger():
    files = {"body": "body_02_-_Default", "turret": "turret_PT_Test_Checker", "chassis": "chassis_default"}

    def surface(name, size):
        f = str(SOURCE / f"{files[name]}_")
        return Surface(name, f + "BaseColor.png", f + "Normal.png", f + "Roughness.png", f + "Metallic.png", size)

    def paint(s, wear=1.0):
        """El original es gris con mugre marrón. Va el arena de los demás; quedan la madera, los vidrios y lo que es oscuro."""
        r, g, b = s.color[..., 0], s.color[..., 1], s.color[..., 2]
        lum = s.color.mean(-1)
        keep = np.maximum(smoothstep(0.17, 0.12, lum), smoothstep(0.07, 0.12, b - r))
        wood = smoothstep(0.125, 0.165, r - b) * smoothstep(0.30, 0.36, lum)
        keep = np.maximum(keep, wood)
        grime = smoothstep(0.035, 0.115, r - b) * (1 - keep)
        big, mid, fine = fbm(s.p, 1.2, 1), fbm(s.p, 7.0, 2), fbm(s.p, 45.0, 3)
        sand = DAK_SAND * ((0.86 + 0.26 * big) * (0.94 + 0.12 * fine) * np.clip(lum / 0.46, 0.75, 1.12) ** 0.5)[..., None]
        sand = mix(sand, DAK_SAND * np.array([0.66, 0.60, 0.54]), grime * 0.62)
        painted = mix(sand, s.color, keep)
        # Debajo del arena asoma el rojo del antióxido de fábrica, y en los filos el acero.
        # Solo los filos: en las chapas con relieve parejo, todo contaría como borde.
        edge = np.clip(s.edge - 0.9 * ndimage.gaussian_filter(s.edge, 14 * s.size / 2048), 0, 1)
        chips = smoothstep(0.66, 0.92, mid + 0.55 * edge) * smoothstep(0.52, 0.60, fine + 0.22 * edge) * (1 - keep) * wear
        painted = mix(painted, np.array([0.27, 0.165, 0.125]) * (0.8 + 0.5 * fine[..., None]), chips * 0.75)
        bare = smoothstep(0.80, 0.92, edge * 0.9 + fine * 0.45) * chips * 0.6
        s.color = mix(painted, STEEL, bare)
        s.rough = np.clip(mix(np.maximum(s.rough, 0.62), 0.45, bare), 0, 1)
        s.metal = np.maximum(s.metal * 0.3, bare * 0.8)
        streaks = smoothstep(0.62, 0.95, value_noise(s.p * np.array([48.0, 48.0, 2.4]), 71)) * smoothstep(0.4, 0.7, mid)
        streaks = streaks * (1 - np.abs(s.n[..., 2])) * (1 - keep)
        s.color = mix(s.color, s.color * np.array([0.70, 0.60, 0.50]), streaks * 0.35)

    def crosses(s, where, y0, z0, half):
        black, white = cross_masks((s.p[..., 1] - y0) / half, (s.p[..., 2] - z0) / half)
        s.decal(white * where, [0.84, 0.82, 0.76], 33)
        s.decal(black * where, [0.07, 0.07, 0.07], 33)

    def body():
        s = surface("body", 4096)
        x, y, z = s.p[..., 0], s.p[..., 1], s.p[..., 2]
        # El original trae una cruz en el medio del costado: del lado derecho la tapa el tubo de las baquetas. Se borra y va una adelante.
        old = (np.abs(x) > 1.45) & (np.abs(y - 0.10) < 0.30) & (z > 1.44) & (z < 1.82)
        s.color[old] = np.where((np.abs(s.color[old].mean(-1) - 0.46) > 0.16)[:, None], np.array([0.50, 0.49, 0.45]), s.color[old])
        paint(s)
        # Cruz en el costado, delante del tubo de las baquetas y de las herramientas, y la palmera adelante, junto al visor del conductor.
        crosses(s, (np.abs(s.n[..., 0]) > 0.7) & (np.abs(x) > 1.45), 1.75, 1.645, 0.13)
        s.decal(palm_mask((x + 1.18) / 0.13, (z - 1.60) / 0.13) * (s.n[..., 1] > 0.7) * (y > 2.0), [0.86, 0.83, 0.74], 31)
        s.dust(0.50)
        s.save("tiger_body", orm_size=2048)

    def turret():
        s = surface("turret", 4096)
        paint(s)
        s.dust(0.40)
        s.save("tiger_turret", orm_size=2048)

    def chassis():
        s = surface("chassis", 4096)
        # Ruedas y eslabones comparten la imagen: los eslabones quedan en acero, salvo donde el original es del color del casco.
        r, b = s.color[..., 0], s.color[..., 2]
        steel = smoothstep(0.035, 0.012, r - b) * smoothstep(0.55, 0.45, s.color.mean(-1))
        rolled = Surface.__new__(Surface)
        rolled.__dict__ = {**s.__dict__, "color": s.color.copy(), "rough": s.rough.copy(), "metal": s.metal.copy()}
        paint(s, wear=1.3)
        paint_tracks(rolled, rubber=False)
        s.color, s.rough, s.metal = (mix(getattr(s, k), getattr(rolled, k), steel) for k in ("color", "rough", "metal"))
        s.dust(0.50)
        s.save("tiger_chassis", orm_size=2048)

    return [body, turret, chassis]


def sherman():
    def surface(name):
        if name == "Turret":
            f = str(SOURCE / "Turret_")
            return Surface(name, f + "Base_color.png", f + "Normal_OpenGL.png", f + "Roughness.png", f + "Metallic.png", 2048)
        f = str(SOURCE / f"M4A1E9_Sherman_{name}_")
        return Surface(name, f + "BaseColor.png", f + "Normal.png", f + "Roughness.png", f + "Metallic.png", 2048)

    white = [0.80, 0.78, 0.70]

    def frame():
        s = surface("Frame")
        paint_sherman(s)
        y, z = s.p[..., 1], s.p[..., 2]
        side = np.abs(s.n[..., 0]) > 0.55
        s.decal(star_mask((y + 1.05) / 0.27, (z - 1.50) / 0.27) * side, white, 41)
        s.dust(0.62)
        s.save("sherman_frame")

    def turret():
        s = surface("Turret")
        paint_sherman(s)
        x, y, z = s.p[..., 0], s.p[..., 1], s.p[..., 2]
        # Cada estrella esquiva los eslabones de repuesto de su lado.
        right, left = s.n[..., 0] > 0.45, s.n[..., 0] < -0.45
        s.decal(star_mask((y - 0.06) / 0.25, (z - 2.36) / 0.25) * right * (x > 0.3), white, 43)
        s.decal(star_mask((y + 0.66) / 0.25, (z - 2.38) / 0.25) * left * (x < -0.3), white, 43)
        s.dust(0.45)
        s.save("sherman_turret")

    def wheels():
        s = surface("Wheels")
        paint_sherman(s)
        s.dust(0.85)
        s.save("sherman_wheels")

    def tracks():
        s = surface("Tracks")
        paint_tracks(s, rubber=True)
        s.dust(0.55)
        s.save("sherman_tracks")

    return [frame, turret, wheels, tracks]


def sherman_wreck():
    def wreck():
        f = str(SOURCE / "DefaultMaterial_")
        s = Surface("LOD_01_Vernietigd", f + "Base_color.png", f + "Normal_OpenGL.png", f + "Roughness.png", f + "Metallic.png", 2048)
        # Carcasa quemada: óxido nuevo y ceniza clara sobre el hollín.
        mid, fine = fbm(s.p, 3.0, 51), fbm(s.p, 30.0, 52)
        rust = smoothstep(0.46, 0.66, mid) * (0.5 + 0.5 * fine)
        s.color = mix(s.color, np.array([0.36, 0.20, 0.12]), rust * 0.62)
        ash = smoothstep(0.5, 0.95, s.n[..., 2]) * smoothstep(0.45, 0.62, fine)
        s.color = mix(s.color, np.array([0.46, 0.43, 0.40]), ash * 0.35)
        s.rough = np.maximum(s.rough, 0.7)
        s.metal *= 0.3
        # El original trae las chapas derretidas como un relieve escalonado que de cerca se ve en bloques.
        s.soften_normal(3.0, 6000)
        s.dust(0.35)
        s.save("sherman_wreck_lod_01_vernietigd")

    return [wreck]


def m1a2():
    # El original ya viene en el arena de la Tormenta del Desierto, con desgaste y marcas. Solo se le suma el polvo de los demás tanques.
    def surface(name, size, dust, orm_size=None):
        def job():
            packed = SOURCE / f"{name}_Metallic-{name}_Roughness.png"
            s = Surface(name, SOURCE / f"{name}_Base_color.png", SOURCE / f"{name}_Normal_OpenGL.png", (packed, "G"), (packed, "B"), size)
            s.dust(dust)
            s.save(f"m1a2_{name}", orm_size=orm_size)

        return job

    return [surface("abram", 4096, 0.32, 2048), surface("track", 1024, 0.50), surface("transmin", 1024, 0.45)]


def compress(png):
    out = OUT / (png.stem + ".ktx2")
    flags = ["-srgb"] if png.stem.endswith("_color") else ["-linear"]
    subprocess.run(
        ["basisu", "-ktx2", "-uastc", "-uastc_level", "1", "-uastc_rdo_l", "0.6", "-ktx2_zstandard_level", "12", "-mipmap", *flags, str(png), "-output_file", str(out)],
        check=True, stdout=subprocess.DEVNULL,
    )
    return out


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    jobs = {"panzer_ii": panzer_ii, "tiger": tiger, "sherman": sherman, "sherman_wreck": sherman_wreck, "m1a2": m1a2}[MODEL]()
    with ThreadPoolExecutor(3) as pool:
        list(pool.map(lambda job: job(), jobs))
    if "--sin-comprimir" not in sys.argv:
        for png in sorted(WORK.glob("*.png")):
            print(compress(png).name, flush=True)
