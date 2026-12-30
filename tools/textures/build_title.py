"""Arma la presentación del juego: el fondo, el nombre y las opciones del menú.

    python tools/textures/build_title.py FOTO TIPOGRAFÍAS

FOTO sale del propio juego:

    cargo run -p game --release -- --map tools/textures/title_map.ron --graphics ultra --warmup 300 \\
        --sun 270,4.5,11.3 --view 0,78,1,9.5 --screenshot FOTO

TIPOGRAFÍAS es una carpeta con `UnifrakturCook-Bold.ttf` y `GermaniaOne-Regular.ttf`, de Google Fonts. Su licencia (OFL) permite usar
libremente lo que se dibuja con ellas; los archivos no se incluyen en el juego.

Sin FOTO (con un guion en su lugar) rehace solo las letras. Genera `assets/textures/menu/{background,title,check,label_*}.png`.
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import gaussian_filter

OUT = Path(__file__).resolve().parents[2] / "assets" / "textures" / "menu"
WIDTH, HEIGHT = 1920, 1200
# Parte de la foto que se usa. Sobra a la derecha, así el tanque queda corrido y el menú tiene lugar a la izquierda.
CROP = (0.0, 0.045, 0.82, 0.891)
# Nombre de archivo y texto de cada opción, en inglés y en español.
LABELS = {
    "new_game": ("New game", "Nuevo juego"),
    "load_map": ("Load map", "Cargar mapa"),
    "settings": ("Settings", "Configuración"),
    "language": ("Language", "Idioma"),
    "english": ("English", "English"),
    "spanish": ("Español", "Español"),
    "commander": ("Commander", "Comandante"),
    "talk_always": ("Calls out targets", "Canta lo que ve"),
    "talk_asked": ("Only when asked", "Solo si lo llamo"),
    "talk_never": ("Silent", "Callado"),
    "back": ("Back", "Volver"),
    "help": ("Help", "Ayuda"),
    "quit": ("Quit", "Salir"),
    "resume": ("Resume", "Seguir jugando"),
    "restart": ("Restart", "Empezar de nuevo"),
    "main_menu": ("Main menu", "Menú principal"),
    "yes": ("Yes", "Sí"),
    "no": ("No", "No"),
    "ask_quit": ("Quit the game?", "¿Salir del juego?"),
    "ask_leave": ("Leave this battle?", "¿Dejar esta partida?"),
    "pause": ("Paused", "Pausa"),
    "loading": ("Loading…", "Cargando…"),
}


def blur(image, sigma):
    return gaussian_filter(image, (sigma, sigma, 0))


def smooth(low, high, x):
    t = np.clip((x - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def background(photo):
    image = Image.open(photo).convert("RGB")
    w, h = image.size
    left, top, right, bottom = CROP
    image = image.crop((int(left * w), int(top * h), int(right * w), int(bottom * h))).resize((WIDTH, HEIGHT), Image.Resampling.LANCZOS)
    pixels = (np.asarray(image, np.float32) / 255) ** 2.2
    y, x = np.mgrid[0:HEIGHT, 0:WIDTH].astype(np.float32)

    # El sol es el punto más brillante del cielo.
    light = gaussian_filter(pixels.sum(2)[: HEIGHT // 2], 5)
    sun_y, sun_x = np.unravel_index(light.argmax(), light.shape)
    far = np.hypot(x - sun_x, y - sun_y) / HEIGHT

    # Cielo: lo que es claro y no tira a rojo. El polvo en el aire lo pone naranja abajo y violáceo arriba.
    red, blue = pixels[..., 0], pixels[..., 2]
    sky = smooth(0.16, 0.32, pixels.mean(2)) * smooth(0.55, 0.85, blue / (red + 1e-4)) * (y < sun_y + 0.16 * HEIGHT)
    sky = gaussian_filter(sky, 1.2)[..., None]
    rise = np.clip((sun_y + 60 - y) / (sun_y + 60), 0, 1)[..., None]
    low, middle, high = (np.array(c, np.float32) for c in [(0.98, 0.40, 0.11), (0.62, 0.27, 0.16), (0.13, 0.10, 0.16)])
    dusk = np.where(rise < 0.45, low + (middle - low) * rise / 0.45, middle + (high - middle) * (rise - 0.45) / 0.55)
    dusk = dusk * (0.55 + 0.75 * np.exp(-((far / 0.55) ** 2)))[..., None]
    pixels = pixels * (1 - 0.88 * sky) + dusk * 0.88 * sky

    # Todo lo demás recibe la misma luz cálida.
    pixels = pixels * (1 - sky) * np.array([1.12, 0.90, 0.68], np.float32) + pixels * sky

    # El Panzer queda más nítido que lo que lo rodea.
    focus = np.exp(-((((x / WIDTH - 0.60) / 0.31) ** 2 + ((y / HEIGHT - 0.60) / 0.23) ** 2) ** 2))[..., None]
    pixels = blur(pixels, 5.0) * (1 - focus) + blur(pixels, 1.1) * focus

    # Resplandor del sol, por delante de todo, y bruma sobre el horizonte.
    for reach, strength, color in [(0.018, 2.6, (1.0, 0.86, 0.60)), (0.07, 0.75, (1.0, 0.55, 0.20)), (0.30, 0.30, (1.0, 0.36, 0.10))]:
        pixels += strength * np.exp(-((far / reach) ** 2))[..., None] * np.array(color, np.float32)
    haze = np.exp(-(((y - sun_y - 0.07 * HEIGHT) / (0.07 * HEIGHT)) ** 2)) * np.exp(-((far / 0.7) ** 2))
    pixels += 0.10 * haze[..., None] * np.array([1.0, 0.45, 0.16], np.float32)

    # Más oscuro en los bordes y detrás del menú.
    edge = np.hypot((x / WIDTH - 0.56) / 0.80, (y / HEIGHT - 0.46) / 0.80)
    pixels *= (1 - 0.72 * smooth(0.45, 1.10, edge))[..., None]
    pixels *= (1 - 0.45 * (1 - smooth(0.06, 0.42, x / WIDTH)))[..., None]

    # Curva suave en las luces, y grano para que el cielo no haga escalones.
    pixels = 1 - np.exp(-1.30 * pixels)
    pixels = pixels**1.18
    grain = np.random.default_rng(1).normal(0, 0.006, (HEIGHT, WIDTH, 1))
    final = np.clip(np.clip(pixels, 0, 1) ** (1 / 2.2) + grain, 0, 1)
    Image.fromarray((final * 255 + 0.5).astype(np.uint8)).save(OUT / "background.png", optimize=True)


def shape_of(text, font, margin):
    left, top, right, bottom = font.getbbox(text)
    mask = Image.new("L", (int(right - left) + 2 * margin, int(bottom - top) + 2 * margin))
    ImageDraw.Draw(mask).text((margin - left, margin - top), text, font=font, fill=255)
    return mask


def title(fonts):
    """El nombre del juego, como chapa pintada: más claro arriba, con el canto iluminado, gastado y con sombra."""
    margin = 60
    big = shape_of("Tanquetta", ImageFont.truetype(str(fonts / "UnifrakturCook-Bold.ttf"), 720), margin * 2)
    mask = np.asarray(big, np.float32) / 255
    h, w = mask.shape
    noise = np.random.default_rng(4)

    def cloud(size):
        field = gaussian_filter(noise.normal(size=(h, w)), size)
        return field / field.std()

    body = gaussian_filter(mask, 9)
    # Luz desde arriba a la izquierda sobre un canto redondeado.
    slope = -(np.gradient(body, axis=0) + 0.55 * np.gradient(body, axis=1)) * -1
    ramp = np.linspace(0, 1, h)[:, None, None]
    ink = np.array([1.0, 0.90, 0.70]) * (1 - ramp) + np.array([0.86, 0.55, 0.27]) * ramp
    ink = ink * (1 + np.clip(slope * 16, -0.55, 0.45))[..., None]
    # Pintura saltada, sobre todo en los bordes.
    worn = cloud(2.2) + 0.7 * cloud(9) + 1.5 * (1 - smooth(0.5, 1.0, body))
    chips = smooth(2.5, 2.9, worn)[..., None]
    ink = ink * (1 - 0.62 * chips) * (1 + 0.035 * cloud(5))[..., None]
    shade = np.clip(gaussian_filter(mask, 26) * 0.85 + np.roll(gaussian_filter(mask, 7), (12, 8), (0, 1)) * 0.6, 0, 0.92)
    alpha = mask + shade * (1 - mask)
    color = (np.clip(ink, 0, 1) * mask[..., None] + np.array([0.05, 0.025, 0.015]) * (shade * (1 - mask))[..., None]) / np.maximum(
        alpha, 1e-4
    )[..., None]
    image = Image.fromarray((np.dstack([color, alpha]) * 255 + 0.5).clip(0, 255).astype(np.uint8), "RGBA")
    image = image.convert("RGBa").resize((w // 2, h // 2), Image.Resampling.LANCZOS).convert("RGBA")
    image.save(OUT / "title.png", optimize=True)
    return image.size


def labels(fonts):
    """Las opciones, en blanco: el juego les pone el color. Todas con la misma altura, para que se alineen."""
    font = ImageFont.truetype(str(fonts / "GermaniaOne-Regular.ttf"), 200)
    top, bottom = font.getbbox("¿ÍÚ")[1], font.getbbox("gjp¿")[3]
    sizes = {}
    for old in OUT.glob("label_*.png"):
        old.unlink()
    texts = {f"{name}_{lang}": text for name, pair in LABELS.items() for lang, text in zip(("en", "es"), pair)}
    for name, text in texts.items():
        left, _, right, _ = font.getbbox(text)
        big = Image.new("LA", (int(right - left) + 16, bottom - top + 16), (255, 0))
        mask = Image.new("L", big.size)
        ImageDraw.Draw(mask).text((8 - left, 8 - top), text, font=font, fill=255)
        big.putalpha(mask)
        small = big.resize((big.width // 2, big.height // 2), Image.Resampling.LANCZOS)
        small.putalpha(mask.resize(small.size, Image.Resampling.LANCZOS))
        Image.merge("RGBA", [Image.new("L", small.size, 255)] * 3 + [small.getchannel("A")]).save(OUT / f"label_{name}.png", optimize=True)
        sizes[name] = small.size
    return sizes


def check():
    """La tilde que marca el idioma en uso."""
    image = Image.new("L", (400, 400))
    ImageDraw.Draw(image).polygon([(40, 215), (95, 160), (160, 225), (300, 60), (360, 110), (165, 340)], fill=255)
    alpha = image.resize((80, 80), Image.Resampling.LANCZOS)
    Image.merge("RGBA", [Image.new("L", alpha.size, 255)] * 3 + [alpha]).save(OUT / "check.png", optimize=True)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    if sys.argv[1] != "-":
        background(sys.argv[1])
    print("título", title(Path(sys.argv[2])))
    check()
    print("opciones", labels(Path(sys.argv[2])))
